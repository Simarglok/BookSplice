// Check only the BookSplice plugin launched by the desktop host. A helper
// started by BookSplice itself can own the same IPC socket.
const { execFileSync } = require("node:child_process");
const fs = require("node:fs"),
  path = require("node:path"),
  os = require("node:os");
const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const windows = process.platform === "win32";
const home = process.env.CODEX_HOME || path.join(os.homedir(), ".codex");
const run = (file, args) =>
  execFileSync(file, args, {
    timeout: 3000,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "ignore"],
    windowsHide: true,
    maxBuffer: 4194304,
  });
function macRows() {
  const rows = run("/bin/ps", ["-ax", "-o", "pid=,ppid=,comm="])
    .trim()
    .split("\n")
    .map((s) => s.trim().match(/^(\d+)\s+(\d+)\s+(.+)$/))
    .filter(Boolean);
  const family = new Set(
    rows
      .filter((r) => r[3].endsWith("/ChatGPT.app/Contents/MacOS/ChatGPT"))
      .map((r) => r[1]),
  );
  for (let pass = 0; pass < 4; pass++)
    for (const r of rows) if (family.has(r[2])) family.add(r[1]);
  const info = [];
  for (const [, pid, parent, exe] of rows) {
    if (!family.has(pid) || !exe.endsWith("/codex")) continue;
    const args = run("/bin/ps", ["-ww", "-p", pid, "-o", "args="]).trim();
    if (!/\sapp-server(?:\s|$)/.test(args)) continue;
    const workers = rows
      .filter(
        (r) => r[2] === pid && (r[3] === "node" || r[3].endsWith("/node")),
      )
      .map((r) => r[1]);
    const commands = workers.length
      ? run("/bin/ps", ["-ww", "-p", workers.join(","), "-o", "args="]).split(
          "\n",
        )
      : [];
    info.push({
      args,
      commands: commands.filter((c) =>
        c.includes("booksplice@booksplice-local"),
      ),
    });
  }
  return info;
}
function winRows() {
  const cmd =
    "$ErrorActionPreference='Stop'; $rows=Get-CimInstance Win32_Process -Filter \"Name='node.exe' OR Name='codex.exe' OR Name='ChatGPT.exe' OR Name='CodexCLI.exe'\"; $roots=@($rows | Where-Object Name -eq 'ChatGPT.exe' | ForEach-Object ProcessId); $hosts=@($rows | Where-Object { $_.ParentProcessId -in $roots -and $_.Name -in @('codex.exe','CodexCLI.exe') -and $_.CommandLine -match ' app-server' } | ForEach-Object ProcessId); $rows | Where-Object { $_.ParentProcessId -in $hosts -and $_.Name -eq 'node.exe' -and $_.CommandLine -like '*booksplice@booksplice-local*' } | ForEach-Object CommandLine";
  return [
    {
      args: "",
      commands: run(
        path.join(
          process.env.SystemRoot,
          "System32",
          "WindowsPowerShell",
          "v1.0",
          "powershell.exe",
        ),
        ["-NoProfile", "-NonInteractive", "-Command", cmd],
      ).split(/\r?\n/),
    },
  ];
}
function endpoint(args) {
  // Do not refresh an unrelated CLI daemon even when its default socket exists.
  const match = args.match(/(?:^|\s)--listen(?:=|\s+)unix:\/\/([^\s]*)/);
  if (!match) return;
  const socket =
    match[1] ||
    path.join(home, "app-server-control", "app-server-control.sock");
  if (!path.isAbsolute(socket) || socket.includes(":")) return;
  const stat = fs.statSync(socket);
  if (stat.isSocket() && stat.uid === process.getuid()) return socket;
}
function reload(socket) {
  const WS = require("./node_modules/ws");
  return new Promise((resolve) => {
    const ws = new WS("ws+unix://" + socket + ":/", {
      handshakeTimeout: 1500,
      maxPayload: 1048576,
      perMessageDeflate: false,
    });
    const timer = setTimeout(() => finish(false), 3000);
    function finish(ok) {
      clearTimeout(timer);
      resolve(ok);
      ws.terminate();
    }
    const send = (obj) => ws.send(JSON.stringify(obj));
    ws.on("open", () =>
      send({
        id: 1,
        method: "initialize",
        params: {
          clientInfo: {
            name: "booksplice",
            title: "BookSplice",
            version: "0.4.0",
          },
        },
      }),
    );
    ws.on("message", (raw) => {
      try {
        const m = JSON.parse(raw);
        if (m.error) return finish(false);
        if (m.id === 1 && m.result) {
          send({ method: "initialized", params: {} });
          send({ id: 2, method: "config/mcpServer/reload", params: {} });
        } else if (m.id === 2) finish(!!m.result);
      } catch {
        finish(false);
      }
    });
    ws.on("error", () => finish(false));
    ws.on("close", () => {
      clearTimeout(timer);
      resolve(false);
    });
  });
}
// Plugin 0.2 and later is a stateless relay. Its version comes from the
// cache path of the process ChatGPT launched. Only the protocol must match.
const protocol = (v) => v.split(".").slice(0, 2).join(".");
async function status(rows, expected) {
  const versions = new Set();
  for (const cmd of rows.flatMap((r) => r.commands)) {
    const v = cmd
      .replaceAll("\\", "/")
      .match(
        /\/plugins\/cache\/booksplice-local\/booksplice\/(\d+\.\d+\.\d+|local)\/web\/plugin\/(?:server|relay)\.mjs/,
      );
    if (v) versions.add(v[1]);
  }
  // Each new ChatGPT chat starts the installed relay. Plugin 0.1 processes of
  // older chats use another port and cannot take over a search.
  const current = [...versions].find(
    (v) => v === "local" || protocol(v) === protocol(expected),
  );
  if (current)
    return { state: "active", version: current === "local" ? expected : current };
  const old = [...versions][0];
  if (old) return { state: "stale", version: old };
  return { state: "unknown" };
}
async function check(expected, refresh) {
  const inspect = windows ? winRows : macRows;
  let rows = inspect();
  let result = await status(rows, expected);
  if (!refresh) return result;
  const host =
    rows.find((r) => r.commands.length) || (rows.length === 1 ? rows[0] : null);
  let socket;
  try {
    socket = host && endpoint(host.args);
  } catch {
    return { ...result, reloaded: false };
  }
  if (!socket || !(await reload(socket).catch(() => false)))
    return { ...result, reloaded: false };
  for (let i = 0; i < 4; i++) {
    await wait(400);
    const next = await status(inspect(), expected);
    if (next.state !== "unknown") result = next;
    if (result.state === "active") break;
  }
  return { ...result, reloaded: true };
}
module.exports = { check, status, reload, endpoint };
if (require.main === module) {
  const deadline = setTimeout(() => process.exit(1), 13000);
  check(process.argv[2], process.argv[3] === "reload")
    .then((result) => console.log(JSON.stringify(result)))
    .catch(() => console.log('{"state":"unknown"}'))
    .finally(() => clearTimeout(deadline));
}
