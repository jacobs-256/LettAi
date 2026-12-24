import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite'
import { fileURLToPath } from "node:url";
import { dirname, resolve } from "node:path";
import tailwindcss from "@tailwindcss/vite";
import { readFileSync } from "node:fs";

const configDirectory = dirname(fileURLToPath(import.meta.url));
// `scripts/tauri.mjs` picks this port and passes the same value to Tauri's devUrl.
const devPort = Number(process.env.LETTAI_DEV_PORT);
const devServerPort = Number.isInteger(devPort) && devPort >= 1 && devPort <= 65535 ? devPort : 5173;
// The root package.json is the workspace version source.
const appVersion = JSON.parse(readFileSync(resolve(configDirectory, "../package.json"), "utf8")).version;

// https://vite.dev/config/
export default defineConfig({
  plugins: [react(), tailwindcss()],
  define: { __APP_VERSION__: JSON.stringify(appVersion) },
  server: {
    // Bind the exact address the desktop shell opens. strictPort stops Vite
    // from sliding to another port on its own.
    host: "127.0.0.1",
    port: devServerPort,
    strictPort: true,
    // Prepare this lazy module on dev-server startup, before the first composer
    // asks for it. Production keeps the editor in its own dynamically loaded chunk.
    warmup: { clientFiles: ['./src/features/composer/mail-body-editor.tsx'] },
  },
  resolve: {
    alias: {
      "@": resolve(configDirectory, "./src"),
    },
  },
});
