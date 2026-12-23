// Builds the `latest.json` the in-app updater reads (docs/architecture/updater.md §4).
//
// One entry per installer this release ships. Every one is required: a
// manifest missing a shipped platform would silently strand those users on an
// old version, so a missing bundle fails the release instead.
//
// Usage (the release workflow calls it):
//   bun scripts/updater-manifest.mjs --version 0.2.0 --dir dist \
//     --notes release-notes.md --base-url https://…/releases/download/v0.2.0 \
//     --pub-date 2026-11-01T08:00:00Z --out latest.json
import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { sectionBody } from "./lib/changelog.mjs";
import { releaseAssetName } from "./release-assets.mjs";

/** The Tauri manifest key and the published bundle it selects. */
export const PLATFORMS = [
  { key: "darwin-aarch64", platform: "macos-arm64", extension: ".app.tar.gz" },
  { key: "darwin-x86_64", platform: "macos-x64", extension: ".app.tar.gz" },
  { key: "windows-x86_64", platform: "windows-x64", extension: "-setup.exe" },
];

export class MissingPlatforms extends Error {
  constructor(keys) {
    super(`更新清单缺少平台：${keys.join("、")}`);
    this.keys = keys;
  }
}

/**
 * Notes shown by the updater. The GitHub Release body wins, unchanged.
 * A changelog extract is only the fallback when that body is empty.
 */
export function updaterNotes({ releaseBody, changelog, version }) {
  const body = typeof releaseBody === "string" ? releaseBody.trim() : "";
  if (body) return body;
  return changelog ? notesForUpdater(changelog, version) : null;
}

/**
 * The CHANGELOG section as updater notes: no "预发布版本" banner and no install
 * footer, since the app shows them beside its own buttons.
 */
export function notesForUpdater(changelog, version) {
  const name = /-(alpha|beta|rc)\./.test(version) ? "Unreleased" : version;
  const body = sectionBody(changelog, name);
  if (body === null) return null;
  const lines = body.split("\n");
  const kept = [];
  for (const line of lines) {
    if (/^> \*\*预发布版本\*\*/.test(line.trim())) continue;
    // The install footer starts at a horizontal rule; nothing after it is a note.
    if (/^---\s*$/.test(line.trim())) break;
    kept.push(line);
  }
  const text = kept.join("\n").trim();
  return text.length > 0 ? text : null;
}

/**
 * `files` are asset names that will sit next to `latest.json`. `readSignature`
 * returns a `.sig` file's text. Throws `MissingPlatforms` when a shipped
 * platform is absent. `allowPartial` omits a platform that has neither file yet,
 * so one finished installer can be published while another is still building.
 * A bundle without its signature is still an error.
 */
export function buildManifest({ version, notes, pubDate, baseUrl, files, readSignature, allowPartial = false }) {
  const present = new Set(files);
  const platforms = {};
  const missing = [];
  for (const { key, platform, extension } of PLATFORMS) {
    const asset = releaseAssetName(version, platform, extension);
    const signatureFile = `${asset}.sig`;
    const hasAsset = present.has(asset);
    const hasSignature = present.has(signatureFile);
    if (!hasAsset && !hasSignature && allowPartial) continue;
    if (!hasAsset || !hasSignature) {
      missing.push(key);
      continue;
    }
    const signature = readSignature(signatureFile).trim();
    if (!signature) {
      missing.push(key);
      continue;
    }
    platforms[key] = {
      signature,
      url: `${baseUrl}/${encodeURIComponent(asset)}`,
    };
  }
  if (missing.length > 0) throw new MissingPlatforms(missing);
  if (Object.keys(platforms).length === 0) throw new MissingPlatforms(PLATFORMS.map((platform) => platform.key));
  return { version, notes: notes ?? "", pub_date: pubDate, platforms };
}

function argument(name) {
  const index = process.argv.indexOf(`--${name}`);
  return index < 0 ? undefined : process.argv[index + 1];
}

if (import.meta.main) {
  try {
    const version = argument("version");
    const directory = resolve(argument("dir") ?? "dist");
    const baseUrl = argument("base-url");
    const pubDate = argument("pub-date") ?? new Date().toISOString();
    const notesFile = argument("notes");
    const releaseNotesFile = argument("release-notes");
    if (!version || !baseUrl || !argument("dir")) {
      throw new Error("用法：--version <版本> --dir <目录> --base-url <下载地址前缀> [--allow-partial] [--pub-date <ISO 时间>] [--release-notes <GitHub Release 正文>] [--notes <更新日志>] [--out <输出文件>]");
    }
    const noteText = updaterNotes({
      releaseBody: releaseNotesFile ? readFileSync(resolve(releaseNotesFile), "utf8") : "",
      changelog: notesFile ? readFileSync(resolve(notesFile), "utf8") : "",
      version,
    });
    const manifest = buildManifest({
      version,
      notes: noteText,
      pubDate,
      baseUrl,
      files: readdirSync(directory),
      readSignature: (name) => readFileSync(resolve(directory, name), "utf8"),
      allowPartial: process.argv.includes("--allow-partial"),
    });
    writeFileSync(resolve(argument("out") ?? resolve(directory, "latest.json")), `${JSON.stringify(manifest, null, 2)}\n`);
    console.log(`latest.json: ${version}, ${Object.keys(manifest.platforms).length} platforms`);
  } catch (error) {
    console.error(error.message);
    process.exit(1);
  }
}
