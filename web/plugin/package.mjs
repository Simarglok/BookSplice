// Build an isolated, unregistered marketplace for a Desktop smoke test.
import fs from "node:fs";
import { fileURLToPath } from "node:url";
import path from "node:path";
const root = fileURLToPath(new URL("../../", import.meta.url));
const target = path.join(root, "target");
fs.mkdirSync(target, { recursive: true });
const dir = fs.mkdtempSync(path.join(target, "booksplice-desktop-"));
const plugin = path.join(dir, "plugins/booksplice");
function write(file, data) {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, JSON.stringify(data, null, 2) + "\n");
}
write(path.join(dir, ".agents/plugins/marketplace.json"), {
  name: "booksplice-local",
  plugins: [
    {
      name: "booksplice",
      source: { source: "local", path: "./plugins/booksplice" },
      policy: { installation: "AVAILABLE", authentication: "ON_INSTALL" },
      category: "Productivity",
    },
  ],
});
write(path.join(plugin, "plugin.json"), {
  $schema: "https://agent-plugins.org/schemas/1.0.0/plugin.schema.json",
  name: "booksplice",
  version: "0.1.10",
  description: "Find audiobook metadata for review in local BookSplice.",
  extensions: { "com.openai": { requires_local_executor: true } },
});
write(path.join(plugin, "mcp.json"), {
  $schema: "https://agent-plugins.org/schemas/1.0.0/mcp.schema.json",
  mcpServers: {
    booksplice: {
      type: "stdio",
      command: "node",
      args: [
        "${PLUGIN_ROOT}/web/plugin/server.mjs",
        "booksplice@booksplice-local",
      ],
      cwd: "${PLUGIN_ROOT}",
    },
  },
});
write(path.join(plugin, "web/package.json"), { private: true, type: "module" });
for (const file of [
  "web/metadata.js",
  ...["server.mjs", "client.js", "panel.html", "bridge.mjs"].map(
    (x) => "web/plugin/" + x,
  ),
  ...[
    "index.html",
    "app.css",
    "app.js",
    "covers.js",
    "updates.js",
    "exchange.js",
    "picker.js",
    "metadata.js",
    "worker.js",
    "credits.wasm",
    "manifest.webmanifest",
    "icon.png",
    "icon-192.png",
    "notices.txt",
  ].map((x) => "docs/" + x),
]) {
  fs.mkdirSync(path.dirname(path.join(plugin, file)), { recursive: true });
  fs.copyFileSync(path.join(root, file), path.join(plugin, file));
}
console.log(dir);
