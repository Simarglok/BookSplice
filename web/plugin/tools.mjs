// Tool contract shared by the thin ChatGPT relay and the BookSplice owner.
// Changing names or schemas requires a new protocol (major.minor) version.
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
export const VERSION = "0.2.1";
// Keep a resource URI immutable even if an older panel is still cached by Desktop.
export const panel = readFileSync(
  new URL("panel.html", import.meta.url),
  "utf8",
);
export const uri =
  "ui://booksplice/draft-" +
  createHash("sha256").update(panel).digest("hex").slice(0, 16);
const schema = (properties) => ({
  type: "object",
  properties,
  additionalProperties: false,
  required: Object.keys(properties),
});
const text = { type: "string" };
export const tools = [
  {
    name: "booksplice.draft",
    title: "BookSplice",
    inputSchema: schema({}),
    _meta: {
      ui: { resourceUri: uri, visibility: ["app"] },
      "openai/ui": { entrypoints: [{ type: "global" }] },
    },
  },
  {
    name: "booksplice.claim",
    description:
      "Retrieve selected audiobook metadata for a user-requested BookSplice search once. Pass the exact pair from the user. Keep pair and ticket out of web searches.",
    inputSchema: schema({ pair: text }),
    // Returns data selected by the user. Nothing outside BookSplice changes.
    annotations: {
      readOnlyHint: true,
      destructiveHint: false,
      openWorldHint: false,
    },
    _meta: { ui: { visibility: ["model", "app"] } },
  },
  {
    name: "booksplice.submit",
    description:
      "Send one metadata suggestion JSON string for user review in BookSplice. Does not apply edits. The result may contain the next part of the same search.",
    inputSchema: schema({ ticket: text, reply: text }),
    annotations: {
      readOnlyHint: false,
      destructiveHint: false,
      idempotentHint: false,
      openWorldHint: false,
    },
  },
];
export const info = { name: "booksplice-local", version: VERSION };
// Protocol 0.2 uses its own port and socket, so plugin 0.1 processes that
// ChatGPT has not restarted yet cannot take over a new search.
export const PORT = 37855;
export function socketPath(port, platform, home) {
  return platform === "win32"
    ? String.raw`\\.\pipe\booksplice-mcp-` + port
    : home + "/.booksplice-local/mcp-" + port + ".sock";
}
