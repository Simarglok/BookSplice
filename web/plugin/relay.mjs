// Thin ChatGPT-side process. It stores no book data and has no search logic.
// Tool calls are forwarded to the BookSplice app that started the search, so
// app updates do not require a plugin update or a ChatGPT restart.
import { createConnection } from "node:net";
import { createInterface } from "node:readline";
import { homedir } from "node:os";
import { pathToFileURL } from "node:url";
import { tools, uri, panel, info, socketPath, PORT } from "./tools.mjs";

const offline = {
  isError: true,
  content: [
    {
      type: "text",
      text: "BookSplice is not running this search. Ask the user to start the search again in BookSplice.",
    },
  ],
};
export function forward(line, path, timeout = 60000) {
  return new Promise((resolve) => {
    const peer = createConnection(path);
    // Decode across chunk boundaries. Replies carry Cyrillic and other UTF-8.
    peer.setEncoding("utf8");
    let buf = "",
      done = false;
    const finish = (value) => {
      if (done) return;
      done = true;
      clearTimeout(timer);
      peer.destroy();
      resolve(value);
    };
    const timer = setTimeout(() => finish(null), timeout);
    peer.on("connect", () => peer.write(line + "\n"));
    peer.on("data", (d) => {
      buf += d;
      if (buf.length > 4194304) return finish(null);
      const end = buf.indexOf("\n");
      if (end >= 0) finish(buf.slice(0, end));
    });
    peer.on("error", () => finish(null));
    peer.on("close", () => finish(null));
  });
}
export async function handle(message, path) {
  if (!message || typeof message !== "object") return null;
  const { id, method } = message;
  const params = message.params ?? {};
  if (id == null) return null;
  const out = { jsonrpc: "2.0", id };
  switch (method) {
    case "initialize":
      out.result = {
        protocolVersion: "2025-11-25",
        capabilities: { tools: {}, resources: {} },
        serverInfo: info,
      };
      return out;
    case "ping":
      out.result = {};
      return out;
    case "tools/list":
      out.result = { tools };
      return out;
    case "resources/list":
      out.result = {
        resources: [
          { uri, name: "BookSplice", mimeType: "text/html;profile=mcp-app" },
        ],
      };
      return out;
    case "resources/read":
      if (params.uri !== uri) break;
      out.result = {
        contents: [{ uri, mimeType: "text/html;profile=mcp-app", text: panel }],
      };
      return out;
    case "tools/call": {
      if (!tools.some((t) => t.name === params.name)) break;
      const reply = await forward(JSON.stringify(message), path);
      try {
        const parsed = JSON.parse(reply);
        if (parsed?.id === id && (parsed.result || parsed.error)) return parsed;
      } catch {}
      out.result = offline;
      return out;
    }
  }
  out.error = { code: -32601, message: "Unknown method" };
  return out;
}
if (
  process.argv[1] &&
  import.meta.url === pathToFileURL(process.argv[1]).href
) {
  const path = socketPath(
    Number(process.argv[3] ?? PORT),
    process.platform,
    homedir(),
  );
  createInterface({ input: process.stdin }).on("line", async (line) => {
    let message;
    try {
      message = JSON.parse(line);
    } catch {
      process.stdout.write(
        '{"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}\n',
      );
      return;
    }
    const response = await handle(message, path).catch(() => null);
    if (response) process.stdout.write(JSON.stringify(response) + "\n");
  });
}
