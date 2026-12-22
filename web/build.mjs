import "./licenses.mjs";
import { build } from "esbuild";
import fs from "node:fs";
import { execFileSync } from "node:child_process";
import { channel } from "./channel.mjs";
const out = "../docs/";
fs.mkdirSync(out, { recursive: true });
execFileSync("rustc", [
  "--edition=2021",
  "--crate-type=cdylib",
  "--target=wasm32-unknown-unknown",
  "-C",
  "opt-level=s",
  "-C",
  "strip=symbols",
  "credits.rs",
  "-o",
  out + "credits.wasm",
]);
fs.chmodSync(out + "credits.wasm", 0o644);
// EPUB editing: src/epub.rs through web/epub.rs.
execFileSync("rustc", [
  "--edition=2021",
  "--crate-type=cdylib",
  "--target=wasm32-unknown-unknown",
  "-C",
  "opt-level=s",
  "-C",
  "strip=symbols",
  "epub.rs",
  "-o",
  out + "epub.wasm",
]);
fs.chmodSync(out + "epub.wasm", 0o644);
await build({
  entryPoints: ["worker.js"],
  bundle: true,
  minify: true,
  target: "es2022",
  outfile: out + "worker.js",
  legalComments: "inline",
});
fs.copyFileSync("../icon.png", out + "icon.png");
const assets = [
  "index.html",
  "text.js",
  "picker.js",
  "app.js",
  "covers.js",
  "updates.js",
  "metadata.js",
  "sources.js",
  "exchange.js",
  "app.css",
  "manifest.webmanifest",
  "icon.png",
  "icon-192.png",
  "credits.wasm",
  "epub.wasm",
  "epub.js",
  "ebook.js",
  "catalog.js",
  "batch.js",
  "worker.js",
  "notices.txt",
];
for (let p of assets)
  if (!["worker.js", "notices.txt"].includes(p) && fs.existsSync(p))
    fs.copyFileSync(p, out + p);
// Old bookmarks and installed apps should converge on the same start URL.
const legacy = out + "app/";
fs.mkdirSync(legacy, { recursive: true });
for (const file of ["index.html", "files.html"])
  fs.copyFileSync("redirect.html", legacy + file);
fs.copyFileSync("legacy-sw.js", legacy + "sw.js");
const manifest = JSON.parse(fs.readFileSync("manifest.webmanifest", "utf8"));
manifest.start_url = manifest.scope = "../";
for (const icon of manifest.icons) icon.src = "../" + icon.src;
fs.writeFileSync(
  legacy + "manifest.webmanifest",
  JSON.stringify(manifest, null, 2) + "\n",
);
channel(false, assets);
