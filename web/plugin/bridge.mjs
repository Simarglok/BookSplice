// Single-user desktop experiment. No remote transport, storage or user accounts.
import { createHash, randomBytes } from "node:crypto";
import { readFileSync } from "node:fs";
import {
  parse,
  prompt,
  safeTag,
  notices,
  coverage,
  size,
  ReplyError,
} from "../metadata.js";
const key = () => randomBytes(32).toString("hex");
// Keep a resource URI immutable even if an older panel is still cached by Desktop.
const panel = readFileSync(new URL("panel.html", import.meta.url), "utf8");
const uri =
  "ui://booksplice/draft-" +
  createHash("sha256").update(panel).digest("hex").slice(0, 16);
const schema = (properties) => ({
  type: "object",
  properties,
  additionalProperties: false,
  required: Object.keys(properties),
});
const text = { type: "string" };
const tools = [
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
    _meta: { ui: { visibility: ["model", "app"] } },
  },
  {
    name: "booksplice.submit",
    description:
      "Send one metadata suggestion JSON string for user review in BookSplice. Does not apply edits.",
    inputSchema: schema({ ticket: text, reply: text }),
    annotations: {
      readOnlyHint: false,
      destructiveHint: false,
      openWorldHint: false,
    },
  },
];
function requireThat(ok) {
  if (!ok) throw Error("Unavailable");
}
function fields(obj, allowed) {
  requireThat(
    obj &&
      typeof obj === "object" &&
      !Array.isArray(obj) &&
      Object.keys(obj).every((k) => allowed.includes(k)),
  );
}
function validate(q) {
  fields(q, ["v", "request", "revision", "batch", "book", "chapters", "count"]);
  requireThat(
    q.v === 1 &&
      [q.request, q.revision].every(
        (x) => typeof x === "string" && /^[a-f0-9-]{36}$/.test(x),
      ) &&
      Number.isInteger(q.batch) &&
      q.batch > 0 &&
      Number.isInteger(q.count) &&
      q.count > 0 &&
      q.count <= 10000,
  );
  fields(q.book, [
    "title",
    "author",
    "narrator",
    "language",
    "year",
    "publisher",
    "series",
    "seriesNumber",
    "edition",
    "seconds",
  ]);
  const duration = (x) =>
    x === undefined || (Number.isSafeInteger(x) && x >= 0);
  requireThat(
    duration(q.book.seconds) &&
      Object.entries(q.book).every(([k, v]) => k === "seconds" || safeTag(v)),
  );
  requireThat(
    Array.isArray(q.chapters) &&
      q.chapters.length > 0 &&
      q.chapters.length <= size,
  );
  // Follow-up and split parts may skip positions but never reorder them.
  const seen = new Set();
  let previous = 0;
  q.chapters.forEach((c) => {
    fields(c, ["id", "position", "name", "seconds"]);
    requireThat(
      /^c\d+-\d+$/.test(c.id) &&
        typeof c.id === "string" &&
        !seen.has(c.id) &&
        Number.isInteger(c.position) &&
        c.position > previous &&
        c.position <= q.count &&
        duration(c.seconds) &&
        (c.name === undefined || safeTag(c.name)),
    );
    seen.add(c.id);
    previous = c.position;
  });
}
export function bridge(now = Date.now) {
  const jobs = new Map();
  function prune() {
    for (const [k, j] of jobs) if (j.expires <= now()) jobs.delete(k);
  }
  function get(field, value) {
    prune();
    requireThat(typeof value === "string" && /^[a-f0-9]{64}$/.test(value));
    const job = [...jobs.values()].find((x) => x[field] === value);
    requireThat(job);
    return job;
  }
  function client(action, { request, owner, ru }) {
    prune();
    if (action === "start") {
      validate(request);
      requireThat(jobs.size < 16);
      const owner = key(),
        pair = key();
      jobs.set(owner, {
        request,
        ru: ru === true,
        pair,
        expires: now() + 1800000,
      });
      return { owner, pair };
    }
    const j = jobs.get(owner);
    requireThat(j);
    if (action === "cancel") {
      jobs.delete(owner);
      return {};
    }
    requireThat(action === "result");
    return { reply: j.reply ?? null, notice: j.notice, coverage: j.coverage };
  }
  function call(name, args) {
    const tool = tools.find((t) => t.name === name);
    requireThat(tool);
    fields(args, tool.inputSchema.required);
    if (name === "booksplice.draft") return "BookSplice";
    if (name === "booksplice.claim") {
      const j = get("pair", args.pair);
      delete j.pair;
      j.ticket = key();
      return prompt(j.request, j.ru, j.ticket);
    }
    const j = get("ticket", args.ticket);
    const { issues, repaired, changes, ...header } = parse(
      args.reply,
      j.request,
    );
    // The native reader revalidates a strict envelope without UI-only flags.
    const canonical = JSON.stringify({
      ...header,
      changes: changes.map(({ mismatch, ...c }) => c),
    });
    if (Buffer.byteLength(canonical) > 1048576)
      throw new ReplyError(
        "Reply too large. Shorten the explanations.",
        "Сократите объяснения.",
      );
    j.notice = notices({ issues, repaired }, j.ru);
    j.coverage = coverage(changes, j.request, j.ru);
    j.reply = canonical;
    delete j.ticket;
    return "Ready for review. Return to BookSplice.";
  }
  function rpc({ method, params = {}, id }) {
    if (id == null) return;
    const out = { jsonrpc: "2.0", id };
    try {
      switch (method) {
        case "initialize":
          out.result = {
            protocolVersion: "2025-11-25",
            capabilities: { tools: {}, resources: {} },
            serverInfo: { name: "booksplice-local", version: "0.1.11" },
          };
          break;
        case "ping":
          out.result = {};
          break;
        case "tools/list":
          out.result = { tools };
          break;
        case "resources/list":
          out.result = {
            resources: [
              {
                uri,
                name: "BookSplice",
                mimeType: "text/html;profile=mcp-app",
              },
            ],
          };
          break;
        case "resources/read":
          requireThat(params.uri === uri);
          out.result = {
            contents: [
              {
                uri,
                mimeType: "text/html;profile=mcp-app",
                text: panel,
              },
            ],
          };
          break;
        case "tools/call":
          out.result = {
            content: [
              { type: "text", text: call(params.name, params.arguments ?? {}) },
            ],
          };
          break;
        default:
          out.error = { code: -32601, message: "Unknown method" };
      }
    } catch (error) {
      out.result = {
        isError: true,
        content: [
          {
            type: "text",
            text:
              error instanceof ReplyError
                ? error.message +
                  " Correct the JSON and retry with the same ticket."
                : "Invalid, expired or already used",
          },
        ],
      };
    }
    return out;
  }
  return { rpc, client, prune };
}
