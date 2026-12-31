import { hero } from "./hero.mjs";
import { writeFileSync } from "node:fs";
import { mark } from "./mark.mjs";

const output = new URL("../../web/public/", import.meta.url);
writeFileSync(new URL("favicon.svg", output), mark(false));
writeFileSync(new URL("mark.svg", output), mark(true));
writeFileSync(new URL("hero.svg", output), hero());
