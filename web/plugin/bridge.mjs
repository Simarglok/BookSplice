// Single-user desktop experiment. No remote transport, storage or user accounts.
import { randomBytes } from "node:crypto";
import {
  parse,
  prompt,
  safeTag,
  notices,
  coverage,
  ranges,
  size,
  ReplyError,
} from "../metadata.js";
import { tools, uri, panel, info } from "./tools.mjs";
const key = () => randomBytes(32).toString("hex");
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
  // One job covers the whole book: every part, then up to `rounds` follow-ups
  // for tracks without a title. A single legacy request keeps one part.
  function client(action, { request, requests, owner, ru, rounds, from }) {
    prune();
    if (action === "start") {
      const list = requests ?? [request];
      requireThat(Array.isArray(list) && list.length > 0 && list.length <= 40);
      list.forEach(validate);
      const positions = new Set(),
        numbers = new Set();
      for (const q of list) {
        requireThat(
          q.request === list[0].request &&
            q.revision === list[0].revision &&
            q.count === list[0].count &&
            !numbers.has(q.batch),
        );
        numbers.add(q.batch);
        for (const c of q.chapters) {
          requireThat(!positions.has(c.position));
          positions.add(c.position);
        }
      }
      requireThat(
        rounds === undefined ||
          (Number.isInteger(rounds) && rounds >= 0 && rounds <= 3),
      );
      requireThat(jobs.size < 16);
      const owner = key(),
        pair = key();
      jobs.set(owner, {
        original: list,
        parts: [...list],
        index: 0,
        results: [],
        rounds: rounds ?? (requests ? 2 : 0),
        state: "waiting",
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
    if (from === undefined) {
      const first = j.results[0];
      return {
        state: j.state,
        total: j.results.length,
        reply: first?.reply ?? null,
        notice: first?.notice,
        coverage: first?.coverage,
      };
    }
    requireThat(Number.isInteger(from) && from >= 0);
    return {
      state: j.state,
      total: j.results.length,
      part: j.results[from] ?? null,
    };
  }
  const chained = (j) => j.original.length > 1 || j.rounds > 0;
  function advance(j) {
    const total = j.parts.length;
    if (j.index + 1 < total) {
      j.index++;
      j.ticket = key();
      return (
        "Part " +
        j.index +
        " of " +
        total +
        " accepted. Continue with the next part in this chat.\n" +
        prompt(j.parts[j.index], j.ru, j.ticket)
      );
    }
    if (j.rounds > 0) {
      const answered = new Set(
        j.results.flatMap((r) => JSON.parse(r.reply).changes.map((c) => c.id)),
      );
      const missing = j.original
        .flatMap((q) => q.chapters)
        .filter((c) => !answered.has(c.id));
      // Stop when a follow-up made no progress.
      if (missing.length && missing.length !== j.missing) {
        j.missing = missing.length;
        j.rounds--;
        const { chapters, ...header } = j.original[0];
        let batch = Math.max(...j.parts.map((q) => q.batch));
        for (let i = 0; i < missing.length; i += size)
          j.parts.push({
            ...header,
            batch: ++batch,
            chapters: missing.slice(i, i + size),
          });
        j.index++;
        j.ticket = key();
        return (
          "Accepted. " +
          missing.length +
          (missing.length === 1
            ? " track still has no verified title: "
            : " tracks still have no verified title: ") +
          ranges(missing.map((c) => c.position)) +
          ". Search for them specifically, for example in track lists or chapter indexes of the same edition. Skip any you cannot verify.\n" +
          prompt(j.parts[j.index], j.ru, j.ticket)
        );
      }
    }
    j.state = "done";
    return chained(j)
      ? "All parts done. The user reviews the suggestions in BookSplice."
      : "Ready for review. Return to BookSplice.";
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
      j.state = "working";
      // A long book can take longer than 30 minutes. Expire only when idle.
      j.expires = now() + 1800000;
      return (
        (chained(j)
          ? "This BookSplice search can have several parts. After each successful booksplice.submit the tool result contains the next part with a new ticket. Continue in this chat until it says all parts are done. Reuse verified sources where they match.\n"
          : "") + prompt(j.parts[0], j.ru, j.ticket)
      );
    }
    const j = get("ticket", args.ticket);
    j.expires = now() + 1800000;
    const q = j.parts[j.index];
    const { issues, repaired, changes, contents, ...header } = parse(
      args.reply,
      q,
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
    j.results.push({
      request: q,
      reply: canonical,
      notice: notices({ issues, repaired, contents }, j.ru),
      coverage: coverage(changes, q, j.ru),
    });
    delete j.ticket;
    return advance(j);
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
            serverInfo: info,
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
