import fs from "node:fs";
const lock = JSON.parse(fs.readFileSync("package-lock.json"));
const docs = [
  "BookSplice 0.4.0 web dependencies",
  "Build instructions and editable sources: https://github.com/Simarglok/BookSplice/tree/main/web",
  "Audio decoding uses mpg123 (LGPL 2.1). See https://www.mpg123.de/ and the decoder build sources at https://github.com/eshaz/wasm-audio-decoders/tree/main/src/mpg123-decoder.",
  "Replace the decoder by installing a local build of mpg123-decoder and rebuilding the web worker.",];
docs.push(fs.readFileSync("../notices/jxrlib.txt", "utf8").trim());
const seen = new Set();
function add(name) {
  if (seen.has(name)) return;
  seen.add(name);
  const p = "node_modules/" + name;
  const meta = JSON.parse(fs.readFileSync(p + "/package.json"));
  docs.push(
    name +
      " " +
      meta.version +
      " (" +
      meta.license +
      ")\n" +
      lock.packages[p].resolved,
  );
  const license = fs
    .readdirSync(p)
    .find((x) => /^licen[sc]e(\.\w+)?$/i.test(x));
  if (license) docs.push(fs.readFileSync(p + "/" + license, "utf8"));
  else if (meta.license === "MIT")
    docs.push(
      "Copyright " +
        (meta.author?.name || meta.author || name + " contributors") +
        "\n" +
        fs
          .readFileSync("node_modules/debug/LICENSE", "utf8")
          .split("Permission is hereby")
          .map((v, i) => (i ? "Permission is hereby" + v : ""))
          .join(""),
    );
  for (let child of Object.keys(meta.dependencies || {})) add(child);
}
for (let name of ["mediabunny", "mpg123-decoder", "music-metadata"]) add(name);
docs.push(fs.readFileSync("LGPL-2.1.txt", "utf8"));
fs.writeFileSync(
  "../docs/notices.txt",
  docs
    .join("\n\n")
    .replace(/[ \t\r]+$/gm, "")
    .trimEnd() + "\n",
);
