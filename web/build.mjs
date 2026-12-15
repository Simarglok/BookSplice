import "./licenses.mjs";
import { build } from "esbuild";
import fs from "node:fs";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
const out = "../docs/app/";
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
  "files.html",
  "picker.js",
  "app.js",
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
// Alternate entry for clients whose previous worker cached index.html.
fs.copyFileSync(out + "index.html", out + "files.html");
const hash = createHash("sha256");
for (let p of assets) hash.update(fs.readFileSync(out + p));
const sw = fs.readFileSync("sw.js", "utf8");
fs.writeFileSync(
  out + "sw.js",
  sw
    .replace("__VERSION__", hash.update(sw).digest("hex").slice(0, 16))
    .replace("__FILES__", JSON.stringify(assets)),
);
