import { createHash } from "node:crypto";
import fs from "node:fs";
import { fileURLToPath } from "node:url";
import path from "node:path";
const base = path.dirname(fileURLToPath(import.meta.url));
const digest = (bytes) => createHash("sha256").update(bytes).digest("hex");
export function channel(beta, files) {
  const dir = path.resolve(base, beta ? "../docs/beta" : "../docs");
  const read = (f) => fs.readFileSync(path.join(dir, f));
  const write = (f, data) => fs.writeFileSync(path.join(dir, f), data);
  write("updates.js", fs.readFileSync(path.join(base, "updates.js")));
  const sw = fs
    .readFileSync(path.join(base, "sw.js"), "utf8")
    .replaceAll('"booksplice-', beta ? '"beta-booksplice-' : '"booksplice-');
  const html = read("index.html")
    .toString()
    .replace(/ data-build="[0-9a-f]+"/, "");
  const sums = Object.fromEntries(
    files.map((f) => [f, digest(f === "index.html" ? html : read(f))]),
  );
  const id = digest(sw + JSON.stringify(sums)).slice(0, 16);
  write("index.html", html.replace("<html ", '<html data-build="' + id + '" '));
  sums["index.html"] = digest(read("index.html"));
  write(
    "sw.js",
    sw
      .replaceAll("__VERSION__", id)
      .replace("__FILES__", JSON.stringify(files))
      .replace("__HASHES__", JSON.stringify(sums)),
  );
}
if (process.argv.includes("--beta")) {
  const files = JSON.parse(
    fs
      .readFileSync(path.join(base, "../docs/beta/sw.js"), "utf8")
      .match(/const files = (\[.*?\]);/)[1],
  );
  channel(true, [...new Set([...files, "updates.js", "covers.js"])]);
}
