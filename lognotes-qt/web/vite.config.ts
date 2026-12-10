import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// Excalidraw appends `<CDN>/dist/prod/` as a font fallback in every build.
// The fallback must stay a valid absolute URL or font registration throws, but
// it must never point at a remote host. Point it at an empty local file path.
const stripCdnFontFallback = {
  name: "strip-cdn-font-fallback",
  renderChunk(code: string) {
    return code
      .split("https://esm.sh/")
      .join("file:///lognotes-excalidraw-spike-offline/");
  },
};

// Chromium refuses external ES module scripts on file:// without
// --allow-file-access-from-files. Emit one classic script instead, which also
// lets Qt WebEngine load the bundle from file:// with default settings.
const classicScriptForFileUrls = {
  name: "classic-script-for-file-urls",
  apply: "build" as const,
  transformIndexHtml: {
    order: "post" as const,
    handler(html: string) {
      return html.replace(
        /<script type="module" crossorigin src="([^"]+)"><\/script>/,
        '<script defer src="$1"></script>',
      );
    },
  },
};

export default defineConfig({
  base: "./",
  plugins: [react(), stripCdnFontFallback, classicScriptForFileUrls],
  build: {
    target: "es2020",
    modulePreload: false,
    chunkSizeWarningLimit: 8000,
    rollupOptions: {
      output: {
        format: "iife",
        inlineDynamicImports: true,
      },
    },
  },
});
