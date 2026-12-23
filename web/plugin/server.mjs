import { createServer as ipcServer, createConnection } from "node:net";
import { homedir } from "node:os";
import { join } from "node:path";
import { mkdirSync, lstatSync, unlinkSync } from "node:fs";
import { createServer } from "node:http";
import { readFileSync } from "node:fs";
import { createInterface } from "node:readline";
import { pathToFileURL } from "node:url";
import { bridge } from "./bridge.mjs";
import { PORT } from "./tools.mjs";
export function local(plugin, port = 0) {
  if (!/^[a-zA-Z0-9_-]{1,100}(?:@[a-zA-Z0-9_-]{1,100})?$/.test(plugin))
    throw Error("Pass the installed plugin ID, optionally @marketplace");
  const state = bridge();
  const cleanup = setInterval(state.prune, 30000);
  cleanup.unref();
  const server = createServer(async (req, res) => {
    const host = "127.0.0.1:" + server.address().port;
    res.setHeader("Cache-Control", "no-store");
    res.setHeader("X-Frame-Options", "DENY");
    res.setHeader("Referrer-Policy", "no-referrer");
    try {
      if (req.headers.host !== host) throw Error();
      if (req.method === "POST") {
        if (
          req.headers.origin !== "http://" + host ||
          req.headers["content-type"] !== "application/json" ||
          !/^\/(start|result|cancel)$/.test(req.url)
        )
          throw Error();
        let size = 0;
        const chunks = [];
        for await (const chunk of req) {
          size += chunk.length;
          if (size > 524288) throw Error();
          chunks.push(chunk);
        }
        const data = state.client(
          req.url.slice(1),
          JSON.parse(Buffer.concat(chunks).toString()),
        );
        res.setHeader("Content-Type", "application/json");
        res.end(JSON.stringify(data));
        return;
      }
      if (req.method !== "GET") throw Error();
      const file = req.url === "/" ? "index.html" : req.url.slice(1);
      if (
        !/^(index\.html|(?:app|text|covers|updates|exchange|metadata|sources|picker|worker|client|epub|ebook|catalog|batch)\.js|app\.css|(?:credits|epub)\.wasm|manifest\.webmanifest|icon(?:-192)?\.png)$/.test(
          file,
        )
      )
        throw Error();
      let body = readFileSync(
        new URL(
          file === "client.js" ? file : "../../docs/" + file,
          import.meta.url,
        ),
      );
      if (file === "index.html")
        body = body
          .toString()
          .replace(
            "</body>",
            '<script type="module" src="client.js" data-plugin="' +
              plugin +
              '"></script></body>',
          );
      res.setHeader(
        "Content-Type",
        {
          html: "text/html; charset=utf-8",
          js: "text/javascript",
          css: "text/css",
          wasm: "application/wasm",
          png: "image/png",
          webmanifest: "application/manifest+json",
        }[file.split(".").pop()],
      );
      res.end(body);
    } catch {
      res.writeHead(400).end();
    }
  });
  server.on("close", () => clearInterval(cleanup));
  server.listen(port, "127.0.0.1");
  return { server, rpc: state.rpc };
}
if (
  process.argv[1] &&
  import.meta.url === pathToFileURL(process.argv[1]).href
) {
  // Each Desktop thread can spawn a different stdio process. Keep the
  // session map in the one process that owns the loopback port.
  const plugin = process.argv[2],
    port = Number(process.argv[3] ?? PORT);
  const lines = createInterface({ input: process.stdin });
  let stopped = false,
    handle,
    waiting = [],
    close = () => {};
  lines.on("line", (line) => {
    if (handle) handle(line);
    else if (waiting.length < 100) waiting.push(line);
  });
  lines.on("close", () => {
    stopped = true;
    close();
  });
  function ready(fn) {
    handle = fn;
    for (const line of waiting) fn(line);
    waiting = [];
  }
  function start() {
    if (stopped) return;
    handle = null;
    const { server, rpc } = local(plugin, port);
    const dir = join(homedir(), ".booksplice-local");
    const windows = process.platform === "win32";
    const socket = windows
      ? String.raw`\\.\pipe\booksplice-mcp-` + port
      : join(dir, "mcp-" + port + ".sock");
    if (port && !windows) {
      mkdirSync(dir, { mode: 0o700, recursive: true });
      const stat = lstatSync(dir);
      if (
        !stat.isDirectory() ||
        stat.uid !== process.getuid() ||
        stat.mode & 0o077
      )
        throw Error("Private IPC directory required");
    }
    function dispatch(line, out) {
      try {
        const response = rpc(JSON.parse(line));
        if (response) out.write(JSON.stringify(response) + "\n");
      } catch {
        out.write(
          '{"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}\n',
        );
      }
    }
    server.once("listening", () => {
      if (stopped) {
        server.close();
        return;
      }
      ready((line) => dispatch(line, process.stdout));
      if (!port) {
        close = () => server.close();
        return;
      }
      // The TCP bind serializes socket ownership, including stale socket recovery.
      try {
        if (!windows && lstatSync(socket).isSocket()) unlinkSync(socket);
      } catch (e) {
        if (e.code !== "ENOENT") throw e;
      }
      const peers = new Set();
      const hub = ipcServer((conn) => {
        peers.add(conn);
        conn.on("close", () => peers.delete(conn));
        conn.on("error", () => conn.destroy());
        const input = createInterface({ input: conn });
        input.on("error", () => conn.destroy());
        input.on("line", (line) => dispatch(line, conn));
      });
      hub.listen(socket);
      close = () => {
        hub.close();
        server.close();
        for (const c of peers) c.destroy();
      };
    });
    server.once("error", (e) => {
      if (e.code !== "EADDRINUSE" || !port) throw e;
      server.close();
      function connect(attempt) {
        if (stopped) return;
        const peer = createConnection(socket);
        let joined = false;
        close = () => peer.destroy();
        peer.once("connect", () => {
          joined = true;
          peer.pipe(process.stdout, { end: false });
          ready((line) => peer.write(line + "\n"));
        });
        peer.on("error", () => peer.destroy());
        peer.once("close", () => {
          if (stopped) return;
          if (joined) {
            start();
            return;
          }
          if (attempt >= 10) throw Error("BookSplice port unavailable");
          setTimeout(() => connect(attempt + 1), 100);
        });
      }
      connect(0);
    });
  }
  start();
}
