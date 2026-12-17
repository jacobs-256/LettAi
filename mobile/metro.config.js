const path = require("node:path");
const { getDefaultConfig } = require("expo/metro-config");

const projectRoot = __dirname;
const repoRoot = path.resolve(projectRoot, "..");

const config = getDefaultConfig(projectRoot);

// Watch shared root assets (i18n catalogs, ts-rs generated DTOs, official provider logos, branding)
// without pulling desktop/website node_modules into Metro.
config.watchFolders = [
  path.resolve(repoRoot, "locales"),
  path.resolve(repoRoot, "frontend/src/generated"),
  path.resolve(repoRoot, "frontend/src/lib"),
  path.resolve(repoRoot, "frontend/src/assets/providers"),
  path.resolve(repoRoot, "branding/mobile"),
];

config.resolver.nodeModulesPaths = [path.resolve(projectRoot, "node_modules")];

config.resolver.extraNodeModules = {
  "@": path.resolve(projectRoot, "src"),
  "@lettai/generated": path.resolve(repoRoot, "frontend/src/generated"),
  "@lettai/frontend-lib": path.resolve(repoRoot, "frontend/src/lib"),
  "@lettai/locales": path.resolve(repoRoot, "locales"),
  "@lettai/provider-assets": path.resolve(repoRoot, "frontend/src/assets/providers"),
};

module.exports = config;
