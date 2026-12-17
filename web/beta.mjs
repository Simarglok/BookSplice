// Run after build.mjs. Only docs/beta/ is copied to the Pages branch.
import fs from "node:fs";
import { createHash } from "node:crypto";
const out = "../docs/beta/";
const version = JSON.parse(fs.readFileSync("package.json")).version;
if (!/^\d+\.\d+\.\d+-beta\.\d+$/.test(version))
  throw Error("Expected beta version");
fs.mkdirSync(out, { recursive: true });
const files = JSON.parse(
  fs.readFileSync("../docs/sw.js", "utf8").match(/const files = (\[.*?\]);/)[1],
);
for (const name of files) fs.copyFileSync("../docs/" + name, out + name);
function change(file, from, to) {
  const s = fs.readFileSync(out + file, "utf8");
  if (!s.includes(from)) throw Error("Missing beta substitution in " + file);
  fs.writeFileSync(out + file, s.replaceAll(from, to));
}
const manifest = JSON.parse(fs.readFileSync(out + "manifest.webmanifest"));
manifest.name = manifest.short_name = "BookSplice Beta";
manifest.id = manifest.start_url = manifest.scope = "./";
fs.writeFileSync(
  out + "manifest.webmanifest",
  JSON.stringify(manifest, null, 2) + "\n",
);
change(
  "index.html",
  "<title>BookSplice</title>",
  '<title>BookSplice Beta</title>\n    <meta name="apple-mobile-web-app-title" content="BookSplice Beta" />',
);
change(
  "index.html",
  ">BookSplice</strong",
  '>BookSplice <small class="beta-mark">Beta</small></strong',
);
change("index.html", "BookSplice 0.3.0 · Web 4", "BookSplice " + version);
change("index.html", "releases/tag/v0.3.0", "releases/tag/v" + version);
fs.appendFileSync(
  out + "app.css",
  "\n.beta-mark{display:inline-block;vertical-align:middle;font:600 11px/1.5 system-ui;letter-spacing:0;color:#006b60;background:#daeee5;padding:1px 6px;border-radius:6px}\n@media(max-width:480px){.bar strong{font-size:16px;white-space:nowrap}.bar img{display:none}.lang select{max-width:100px}}\n",
);
change("notices.txt", "BookSplice 0.3.0 web", "BookSplice " + version + " web");
change("notices.txt", "/tree/main/web", "/tree/v" + version + "/web");
change("app.js", "booksplice-language", "beta-booksplice-language");
change("exchange.js", "booksplice-request-v1", "beta-booksplice-request-v1");
change("worker.js", "booksplice-", "beta-booksplice-");
const sw = fs
  .readFileSync("sw.js", "utf8")
  .replaceAll('"booksplice-', '"beta-booksplice-');
const hash = createHash("sha256");
for (const file of files) hash.update(fs.readFileSync(out + file));
fs.writeFileSync(
  out + "sw.js",
  sw
    .replace("__VERSION__", hash.update(sw).digest("hex").slice(0, 16))
    .replace("__FILES__", JSON.stringify(files)),
);
fs.writeFileSync(out + ".gitattributes", "worker.js -whitespace\n");
