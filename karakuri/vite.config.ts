/// <reference types="vitest/config" />
import { defineConfig, type PluginOption } from "vite";
import react from "@vitejs/plugin-react";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

async function loadLocalFuzenKit(): Promise<PluginOption | null> {
  const appRoot = path.dirname(fileURLToPath(import.meta.url));
  const localPluginPath = path.resolve(appRoot, "../../Fuzen-Kit/scripts/vite-local-kit.mjs");
  if (!fs.existsSync(localPluginPath)) return null;
  const mod = (await import(/* @vite-ignore */ pathToFileURL(localPluginPath).href)) as {
    fuzenLocalKit?: (options?: { appRoot?: string }) => PluginOption;
  };
  return mod.fuzenLocalKit ? mod.fuzenLocalKit({ appRoot }) : null;
}

export default defineConfig(async () => {
  const localKit = await loadLocalFuzenKit();
  return {
    plugins: [...(localKit ? [localKit] : []), react()],
    clearScreen: false,
    server: { port: 1436, strictPort: true, watch: { ignored: ["**/src-tauri/**"] } },
    test: { environment: "jsdom", include: ["src/**/*.test.{ts,tsx}"], setupFiles: ["src/testSetup.ts"] },
  };
});
