// Writes prompt-fixtures.json. The desktop prompt (src/prompt.rs) must match.
import fs from "node:fs";
import { prompt, paginate } from "./metadata.js";
const base = {
  v: 1,
  request: "11111111-2222-4333-8444-555555555555",
  revision: "66666666-7777-4888-9999-000000000000",
  batch: 1,
  book: { title: "Example", author: "A. Author", seconds: 7200 },
};
const book = (count, name) => ({
  ...base,
  count,
  chapters: Array.from({ length: count }, (_, i) => ({
    id: "c" + i + "-0",
    position: i + 1,
    seconds: 600 + i,
    ...(name ? { name: name(i) } : {}),
  })),
});
const requests = [
  book(3, (i) => ["Prologue", "Track 2", "Credits"][i]),
  book(40, (i) => String(i + 1).padStart(3, "0") + ".Example"),
  book(40, () => "Same"),
  book(40, (i) => "Chapter title " + ((i * 7) % 13)),
  book(40),
  paginate(
    book(106, (i) => "Part " + (i + 1)),
    [[3, 7, 8, 9, 50]],
    true,
  )[0],
  { ...book(40), book: { ...base.book, language: "ru" } },
  { ...book(3), book: { ...base.book, language: "en" } },
];
export const cases = requests.flatMap((request) =>
  [false, true].map((ru) => ({ request, ru, prompt: prompt(request, ru) })),
);
if (process.argv[1]?.endsWith("prompt-fixtures.mjs"))
  fs.writeFileSync(
    new URL("prompt-fixtures.json", import.meta.url),
    JSON.stringify(cases, null, 1) + "\n",
  );
