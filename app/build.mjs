// Bundle the TypeScript app into the single index.js Spicetify loads.
// The token declaration must stay byte-identical: the server's installer
// substitutes the placeholder in exactly this line (see Setup.rs).
import { build } from "esbuild";
import { readFileSync, statSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = dirname(fileURLToPath(import.meta.url));
const outfile = join(root, "index.js");
const MAX_BUNDLE_BYTES = 72 * 1024;

await build({
  entryPoints: [join(root, "src", "main.ts")],
  bundle: true,
  minify: true,
  format: "iife",
  globalName: "MSSBundle",
  target: "es2022",
  outfile,
  banner: { js: "const MSS_TOKEN = '__MSS_TOKEN__';" },
  footer: { js: "function render() { return MSSBundle.render(); }" },
  logLevel: "info",
});

const source = readFileSync(outfile, "utf8");
const placeholders = source.split("__MSS_TOKEN__").length - 1;
if (placeholders !== 1 || !source.includes("const MSS_TOKEN = '__MSS_TOKEN__';")) {
  throw new Error(`Token placeholder gate failed: found ${placeholders} placeholder(s).`);
}
if (!source.includes("function render()")) {
  throw new Error("Bundle gate failed: top-level render() is missing.");
}
const bytes = statSync(outfile).size;
if (bytes > MAX_BUNDLE_BYTES) {
  throw new Error(`Bundle gate failed: ${bytes} bytes exceeds ${MAX_BUNDLE_BYTES}.`);
}
console.log(`index.js: ${bytes} bytes (limit ${MAX_BUNDLE_BYTES})`);
