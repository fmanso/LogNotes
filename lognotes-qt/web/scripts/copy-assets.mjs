import { copyFileSync, cpSync, existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = dirname(dirname(fileURLToPath(import.meta.url)));
const publicDir = join(root, "public");
const qwebchannelSource = "/usr/share/qt6/webchannel/qwebchannel.js";

cpSync(
  join(root, "node_modules/@excalidraw/excalidraw/dist/prod/fonts"),
  join(publicDir, "fonts"),
  { recursive: true },
);

if (existsSync(qwebchannelSource)) {
  copyFileSync(qwebchannelSource, join(publicDir, "qwebchannel.js"));
} else if (!existsSync(join(publicDir, "qwebchannel.js"))) {
  throw new Error(`qwebchannel.js not found at ${qwebchannelSource}`);
}

console.log("copied Excalidraw fonts and qwebchannel.js into public/");
