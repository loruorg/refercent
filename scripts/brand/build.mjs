import { mkdirSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { flat, hero, single } from "./hero.mjs";
import { mark } from "./mark.mjs";

const sharp = createRequire(new URL("../../web/package.json", import.meta.url))("sharp");
const output = new URL("../../web/public/", import.meta.url);
mkdirSync(new URL("coins/", output), { recursive: true });

// The home page moves these coins. A bitmap costs much less to move than this much vector detail.
const bitmap = (art, width) =>
  sharp(Buffer.from(art), { density: 288 }).resize(width).webp({ quality: 86 }).toBuffer();
const files = {
  "favicon.svg": mark(false),
  "mark.svg": mark(true),
  "hero.svg": hero(),
  "coins/gold.webp": await bitmap(single("gold"), 380),
  "coins/silver.webp": await bitmap(single("silver"), 380),
  "coins/face-emerald.webp": await bitmap(flat("emerald"), 560),
  "coins/face-gold.webp": await bitmap(flat("gold"), 560),
};
for (const [name, content] of Object.entries(files))
  writeFileSync(new URL(name, output), content);
