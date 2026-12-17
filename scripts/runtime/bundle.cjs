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
