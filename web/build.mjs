import "./licenses.mjs";
import { build } from "esbuild";
import fs from "node:fs";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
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
  "picker.js",
  "app.js",
  "metadata.js",
  "exchange.js",
  "app.css",
  "manifest.webmanifest",
  "icon.png",
  "icon-192.png",
  "credits.wasm",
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
const hash = createHash("sha256");
for (let p of assets) hash.update(fs.readFileSync(out + p));
const sw = fs.readFileSync("sw.js", "utf8");
fs.writeFileSync(
  out + "sw.js",
  sw
    .replace("__VERSION__", hash.update(sw).digest("hex").slice(0, 16))
    .replace("__FILES__", JSON.stringify(assets)),
);
