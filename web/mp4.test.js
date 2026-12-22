import { test } from "node:test";
import assert from "node:assert/strict";
import { entry, payload, finish, inspect, protectedAudio } from "./mp4.js";
function book(count, size, edits, chapters) {
  const sizes = new DataView(new ArrayBuffer(count * 4));
  for (let i = 0; i < count; i++) sizes.setUint32(i * 4, size);
  return finish({
    count,
    offset: payload + count * size,
    rate: 44100,
    frames: edits.reduce((v, e) => v + e[1], 0),
    edits,
    chapters,
    entry: entry(44100, 2, Uint8Array.of(18, 16), 192000),
    sizes: [new Uint8Array(sizes.buffer)],
    info: { title: "Demo", author: "Author", narrator: "Reader" },
  });
}
test("preserves multiple edits, Unicode chapters and a short last chunk", async () => {
  const edits = [
    [2112, 200000],
    [203776, 58000],
  ];
  const { head, body, moov } = book(257, 21, edits, [
    { name: "Глава 1", start: 0 },
    { name: "Chapter 2", start: 200000 },
  ]);
  const result = await inspect(
    new Blob([head, new Uint8Array(257 * 21), body, moov]),
  );
  assert.deepEqual(result.edits, edits);
  assert.deepEqual(result.ranges, [[payload, 257 * 21]]);
  assert.equal(result.frames, 258000);
  // Each chapter sample: length, UTF-8 text, then the 12-byte encd atom marking UTF-8.
  const name = new TextEncoder().encode("Глава 1");
  const sample = Uint8Array.of(0, name.length, ...name, 0, 0, 0, 12, 0x65, 0x6e, 0x63, 0x64, 0, 0, 1, 0);
  assert.deepEqual(body.slice(0, sample.length), sample);
});
test("64-bit offsets and durations in a sparse book larger than 4 GiB", async () => {
  const count = 4200000,
    size = 1100,
    frames = count * 1024 - 2112;
  const { head, body, moov } = book(
    count,
    size,
    [[2112, frames]],
    [
      { name: "I", start: 0 },
      { name: "II", start: 3000000000 },
    ],
  );
  const end = payload + count * size + body.length;
  const file = {
    size: end + moov.length,
    slice(start, stop) {
      if (start < payload) return new Blob([head.slice(start, stop)]);
      assert.equal(start, end);
      return new Blob([moov.subarray(0, stop - start)]);
    },
  };
  const result = await inspect(file);
  assert.equal(result.frames, frames);
  assert.deepEqual(result.ranges, [[payload, count * size]]);
});
test("reject missing or duplicate chapter boundaries", () => {
  assert.throws(() => book(16, 8, [[0, 14000]], []));
  assert.throws(() =>
    book(
      16,
      8,
      [[0, 14000]],
      [
        { name: "A", start: 0 },
        { name: "B", start: 0 },
      ],
    ),
  );
});

test("recognises FairPlay and Audible sample entries", async () => {
  const { head, body, moov } = book(257, 21, [[2112, 200000]], [{ name: "I", start: 0 }]);
  const file = (m) => new Blob([head, new Uint8Array(257 * 21), body, m]);
  assert.equal(await protectedAudio(file(moov)), false);
  for (const tag of ["drms", "aavd"]) {
    const m = moov.slice(),
      at = Buffer.from(m).indexOf("mp4a");
    m.set(Buffer.from(tag), at);
    assert.equal(await protectedAudio(file(m)), true);
  }
});
