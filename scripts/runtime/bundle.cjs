const fs = require("node:fs");
const path = require("node:path");
const dest = path.join(process.argv[2], "BookSplice-Runtime");
fs.mkdirSync(dest, { recursive: true });
fs.copyFileSync(
  path.join(__dirname, "status.cjs"),
  path.join(dest, "status.cjs"),
);
fs.cpSync(
  path.join(__dirname, "node_modules", "ws"),
  path.join(dest, "node_modules", "ws"),
  { recursive: true },
);
// The app owns search sessions. The ChatGPT plugin only relays tool calls.
const web = path.join(__dirname, "..", "..", "web");
const owner = path.join(dest, "owner", "web");
for (const file of [
  "metadata.js",
  "plugin/server.mjs",
  "plugin/bridge.mjs",
  "plugin/tools.mjs",
  "plugin/panel.html",
]) {
  fs.mkdirSync(path.dirname(path.join(owner, file)), { recursive: true });
  fs.copyFileSync(path.join(web, file), path.join(owner, file));
}
fs.writeFileSync(
  path.join(owner, "package.json"),
  JSON.stringify({ private: true, type: "module" }) + "\n",
);
