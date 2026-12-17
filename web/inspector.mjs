// Local, synthetic, stateless protocol probe only. No file or network tools.
import { createInterface } from "node:readline";
import { parse } from "./metadata.js";
import example from "./example.json" with { type: "json" };
const tools = [
  {
    name: "sample",
    description: "Read fictional test case",
    inputSchema: {
      type: "object",
      properties: {},
      additionalProperties: false,
    },
  },
  {
    name: "validate",
    description: "Validate an example response without storing it",
    inputSchema: {
      type: "object",
      properties: { reply: { type: "string" } },
      required: ["reply"],
      additionalProperties: false,
    },
  },
];
for await (const line of createInterface({ input: process.stdin })) {
  const { id, method, params } = JSON.parse(line);
  if (id == null) continue;
  const out = { id, jsonrpc: "2.0" };
  if (method === "initialize")
    out.result = {
      protocolVersion: params.protocolVersion,
      capabilities: { tools: {} },
      serverInfo: { name: "booksplice-example", version: "1" },
    };
  else if (method === "tools/list") out.result = { tools };
  else if (method === "tools/call") {
    try {
      const { name, arguments: args = {} } = params;
      if (
        !tools.some((t) => t.name === name) ||
        Object.keys(args).some((k) => name !== "validate" || k !== "reply")
      )
        throw Error();
      out.result = {
        content: [
          {
            type: "text",
            text:
              name === "sample"
                ? JSON.stringify(example)
                : JSON.stringify({
                    accepted: parse(args.reply, example).changes.length,
                  }),
          },
        ],
      };
    } catch {
      out.result = {
        isError: true,
        content: [{ type: "text", text: "Invalid example" }],
      };
    }
  } else out.error = { code: -32601, message: "Unknown method" };
  console.log(JSON.stringify(out));
}
