// A persistent, machine-local signing identity keeps macOS Keychain ACLs valid
// when a development executable is rebuilt. No mailbox credentials live here.
import { execFileSync } from "node:child_process";
import { randomBytes, X509Certificate } from "node:crypto";
import { chmodSync, closeSync, copyFileSync, existsSync, lstatSync, mkdirSync, mkdtempSync, openSync, readFileSync, realpathSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const developmentIdentifier = "app.lettai.desktop.dev";

export function signingDirectory() {
  return path.join(homedir(), "Library", "Application Support", "LettAi", "development-signing");
}

function command(executable, args, options = {}) {
  try {
    return execFileSync(executable, args, {
      encoding: "utf8",
      stdio: ["ignore", "pipe", "pipe"],
      timeout: 30_000,
      ...options,
    });
  } catch (error) {
    // security receives the generated signing-keychain password in argv. Never
    // forward the child error, arguments, stdout or stderr into logs.
    throw new Error(`Development signing: ${path.basename(executable)} ${args[0]} failed (${error.status ?? error.code ?? "unknown"}).`);
  }
}

function privatePath(file, directory = false) {
  const metadata = lstatSync(file);
  if (metadata.isSymbolicLink() || (directory ? !metadata.isDirectory() : !metadata.isFile()) || metadata.uid !== process.getuid()) {
    throw new Error(`Development signing refuses an unsafe path: ${file}`);
  }
  chmodSync(file, directory ? 0o700 : 0o600);
}

function keychainSearchList() {
  const output = command("/usr/bin/security", ["list-keychains", "-d", "user"]);
  return [...output.matchAll(/"([^"\n]+)"/g)].map((match) => match[1]);
}

function canonicalKeychain(keychain) {
  return existsSync(keychain) ? realpathSync.native(keychain) : keychain;
}

function includeKeychain(keychain) {
  const canonical = canonicalKeychain(keychain);
  const keychains = keychainSearchList();
  // Preserve the user's keychain order and default keychain. Only append our
  // signing keychain when absent, or collapse aliases of that same keychain.
  let included = false;
  const updated = keychains.filter((entry) => {
    if (canonicalKeychain(entry) !== canonical) return true;
    if (included) return false;
    included = true;
    return true;
  });
  if (!included) updated.push(canonical);
  if (JSON.stringify(updated) !== JSON.stringify(keychains)) {
    command("/usr/bin/security", ["list-keychains", "-d", "user", "-s", ...updated]);
  }
}

// Used by synthetic integration tests and failed first-time setup only. Do not
// call this automatically to repair an existing identity: that changes its ACL.
export function removeSigningKeychain(keychain) {
  const canonical = canonicalKeychain(keychain);
  const keychains = keychainSearchList();
  const updated = keychains.filter((entry) => canonicalKeychain(entry) !== canonical);
  if (updated.length !== keychains.length) {
    command("/usr/bin/security", ["list-keychains", "-d", "user", "-s", ...updated]);
  }
  command("/usr/bin/security", ["delete-keychain", canonical]);
}

export function designatedRequirement(fingerprint) {
  if (!/^[A-F0-9]{40}$/.test(fingerprint)) {
    throw new Error("Invalid development certificate fingerprint.");
  }
  return `identifier "${developmentIdentifier}" and certificate leaf = H"${fingerprint}"`;
}

export function loadSigningIdentity(directory = signingDirectory()) {
  privatePath(directory, true);
  directory = realpathSync.native(directory);
  const configPath = path.join(directory, "identity.json");
  const certificatePath = path.join(directory, "certificate.pem");
  const keychain = path.join(directory, "development.keychain-db");
  for (const file of [configPath, certificatePath, keychain]) privatePath(file);
  let identity;
  try {
    identity = JSON.parse(readFileSync(configPath, "utf8"));
  } catch {
    throw new Error("Invalid development signing configuration; the existing identity was preserved.");
  }
  if (identity?.version !== 1 || !/^[a-f0-9]{64}$/.test(identity.password)) {
    throw new Error("Invalid development signing configuration; do not delete or regenerate an existing identity automatically.");
  }
  designatedRequirement(identity.fingerprint);
  let certificate;
  try {
    certificate = new X509Certificate(readFileSync(certificatePath));
  } catch {
    throw new Error("Invalid development signing certificate; the existing identity was preserved.");
  }
  if (certificate.fingerprint.replaceAll(":", "") !== identity.fingerprint || Date.parse(certificate.validTo) <= Date.now() || Date.parse(certificate.validFrom) > Date.now()) {
    throw new Error("The development certificate is mismatched or expired, or not yet valid; replace it explicitly and authorize the new identity once.");
  }
  return { version: identity.version, fingerprint: identity.fingerprint, password: identity.password, keychain };
}

export function ensureSigningIdentity(directory = signingDirectory()) {
  mkdirSync(directory, { recursive: true, mode: 0o700 });
  privatePath(directory, true);
  directory = realpathSync.native(directory);
  const configPath = path.join(directory, "identity.json");
  if (existsSync(configPath)) return loadSigningIdentity(directory);
  const lockPath = path.join(directory, "setup.lock");
  let lock;
  try {
    lock = openSync(lockPath, "wx", 0o600);
  } catch {
    throw new Error(`Development signing setup is already running or was interrupted. Check ${lockPath} before retrying.`);
  }
  const keychain = path.join(directory, "development.keychain-db");
  let temporary;
  let createdKeychain = false;
  try {
    if (existsSync(configPath)) return loadSigningIdentity(directory);
    if (existsSync(keychain) || existsSync(path.join(directory, "certificate.pem"))) {
      throw new Error(`Incomplete development signing setup in ${directory}; refusing to replace an existing identity.`);
    }
    temporary = mkdtempSync(path.join(directory, "setup-"));
    const password = randomBytes(32).toString("hex");
    const config = path.join(temporary, "openssl.cnf");
    const privateKey = path.join(temporary, "private.pem");
    const certificatePath = path.join(temporary, "certificate.pem");
    const bundle = path.join(temporary, "identity.p12");
    writeFileSync(config, ["[req]", "prompt=no", "distinguished_name=subject", "x509_extensions=extensions", "[subject]", "CN=LettAi Local Development", "[extensions]", "basicConstraints=critical,CA:FALSE", "keyUsage=critical,digitalSignature", "extendedKeyUsage=critical,codeSigning", ""].join("\n"), {
      mode: 0o600,
      flag: "wx",
    });
    command("/usr/bin/openssl", ["req", "-x509", "-newkey", "rsa:3072", "-nodes", "-sha256", "-days", "3650", "-config", config, "-keyout", privateKey, "-out", certificatePath]);
    command("/usr/bin/openssl", ["pkcs12", "-export", "-inkey", privateKey, "-in", certificatePath, "-out", bundle, "-passout", "env:LETTAI_DEV_SIGNING_PASSWORD"], {
      env: { ...process.env, LETTAI_DEV_SIGNING_PASSWORD: password },
    });
    command("/usr/bin/security", ["create-keychain", "-p", password, keychain]);
    createdKeychain = true;
    command("/usr/bin/security", ["set-keychain-settings", "-lut", "21600", keychain]);
    command("/usr/bin/security", ["unlock-keychain", "-p", password, keychain]);
    command("/usr/bin/security", ["import", bundle, "-k", keychain, "-P", password, "-T", "/usr/bin/codesign"]);
    command("/usr/bin/security", ["set-key-partition-list", "-S", "apple-tool:,apple:", "-s", "-k", password, keychain]);
    includeKeychain(keychain);
    const certificate = readFileSync(certificatePath);
    const fingerprint = new X509Certificate(certificate).fingerprint.replaceAll(":", "");
    writeFileSync(path.join(directory, "certificate.pem"), certificate, { mode: 0o600, flag: "wx" });
    // Publish a complete config atomically. A concurrent reader must not mistake
    // a partially written JSON file for a broken, established signing identity.
    const stagedConfig = path.join(temporary, "identity.json");
    writeFileSync(stagedConfig, JSON.stringify({ version: 1, fingerprint, password }) + "\n", { mode: 0o600, flag: "wx" });
    renameSync(stagedConfig, configPath);
    console.error("Created a local LettAi development signing identity.");
    return loadSigningIdentity(directory);
  } catch (error) {
    if (createdKeychain && !existsSync(configPath)) {
      // Cleanup failure should not hide the setup error. Any remaining files are
      // deliberately detected as an incomplete setup on the next attempt.
      try {
        removeSigningKeychain(keychain);
        rmSync(path.join(directory, "certificate.pem"), { force: true });
      } catch {
        console.error(`Development signing setup left incomplete files in ${directory}; inspect them before retrying.`);
      }
    }
    throw error;
  } finally {
    if (temporary) rmSync(temporary, { recursive: true, force: true });
    closeSync(lock);
    rmSync(lockPath);
  }
}

export function signDevelopmentBinary(binary, directory = signingDirectory()) {
  const identity = loadSigningIdentity(directory);
  const requirement = designatedRequirement(identity.fingerprint);
  command("/usr/bin/security", ["unlock-keychain", "-p", identity.password, identity.keychain]);
  includeKeychain(identity.keychain);
  command("/usr/bin/codesign", ["--force", "--sign", identity.fingerprint, "--keychain", identity.keychain, "--identifier", developmentIdentifier, "--requirements", `=designated => ${requirement}`, "--preserve-metadata=entitlements", "--timestamp=none", binary]);
  command("/usr/bin/codesign", ["--verify", "--strict", "-R", `=${requirement}`, binary]);
}

const usagePlistPath = path.join(path.dirname(fileURLToPath(import.meta.url)), "../desktop/macos/privacy-usage.plist");

/** Bundle Info.plist: the dev identifier plus the calendar and reminder usage strings. */
export function developmentAppPlist(usagePlist) {
  if (!usagePlist.includes("NSCalendarsFullAccessUsageDescription") || usagePlist.includes("LSUIElement")) {
    throw new Error("Development app Info.plist is missing the calendar usage description.");
  }
  const keys = [
    ["CFBundlePackageType", "APPL"],
    ["CFBundleIdentifier", developmentIdentifier],
    ["CFBundleName", "LettAi"],
    ["CFBundleDisplayName", "LettAi"],
    ["CFBundleExecutable", "lettai-desktop"],
    ["CFBundleInfoDictionaryVersion", "6.0"],
    ["CFBundleVersion", "1"],
    ["CFBundleShortVersionString", "1"],
    ["CFBundleIconFile", "icon.icns"],
  ].map(([key, value]) => `  <key>${key}</key>\n  <string>${value}</string>`).join("\n");
  const plist = usagePlist.replace("<dict>", `<dict>\n${keys}`);
  if (plist === usagePlist) throw new Error("Development app Info.plist could not be assembled.");
  return plist;
}

function refuseUnsafe(file) {
  if (existsSync(file) && lstatSync(file).isSymbolicLink()) {
    throw new Error("Development signing refuses an unsafe app bundle path.");
  }
}

/**
 * A bundle that has been launched carries `com.apple.macl`. macOS then refuses
 * in-place edits (EPERM), including a new Info.plist. Remove that directory and
 * let the caller build a new one. A symlink is never followed.
 */
export function replaceDevelopmentBundle(app) {
  refuseUnsafe(app);
  if (!existsSync(app)) return;
  if (!lstatSync(app).isDirectory()) {
    throw new Error("Development signing refuses an unsafe app bundle path.");
  }
  rmSync(app, { recursive: true });
}

/**
 * macOS only records Calendar privacy for an app bundle. Copy the signed debug
 * binary into one and return the executable path inside it.
 */
export function installDevelopmentApp(binary, directory = signingDirectory()) {
  const parent = path.dirname(binary);
  const app = path.join(parent, "LettAi Dev.app");
  replaceDevelopmentBundle(app);
  const macos = path.join(app, "Contents", "MacOS");
  mkdirSync(macos, { recursive: true, mode: 0o755 });
  const executable = path.join(macos, "lettai-desktop");
  refuseUnsafe(executable);
  writeFileSync(path.join(app, "Contents", "Info.plist"), developmentAppPlist(readFileSync(usagePlistPath, "utf8")), { mode: 0o644 });
  installDevelopmentIcon(app);
  copyFileSync(binary, executable);
  chmodSync(executable, 0o755);
  const bridge = path.join(parent, "lettai-mcp");
  if (existsSync(bridge) && lstatSync(bridge).isFile() && !lstatSync(bridge).isSymbolicLink()) {
    const bundledBridge = path.join(macos, "lettai-mcp");
    refuseUnsafe(bundledBridge);
    copyFileSync(bridge, bundledBridge);
    chmodSync(bundledBridge, 0o755);
  }
  signDevelopmentBinary(executable, directory);
  signDevelopmentBinary(app, directory);
  return executable;
}

const developmentIconPath = path.join(path.dirname(fileURLToPath(import.meta.url)), "../desktop/icons/icon.icns");

/** The Dock and notification banners take the icon from the bundle, not the binary. */
export function installDevelopmentIcon(app, iconSource = developmentIconPath) {
  const resources = path.join(app, "Contents", "Resources");
  mkdirSync(resources, { recursive: true, mode: 0o755 });
  const icon = path.join(resources, "icon.icns");
  refuseUnsafe(icon);
  copyFileSync(iconSource, icon);
  chmodSync(icon, 0o644);
}
