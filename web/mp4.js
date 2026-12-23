// ISO BMFF. All offsets into the file are Numbers, never 32-bit bitwise operands.
const utf = new TextEncoder(),
  enc = (s) => utf.encode(s);
const zero = (n) => new Uint8Array(n);
const u16 = (n) => Uint8Array.of(n >>> 8, n);
const u32 = (n) => Uint8Array.of(n >>> 24, n >>> 16, n >>> 8, n);
const u64 = (n) => join(u32(Math.floor(n / 4294967296)), u32(n));
const four = (s) => Uint8Array.from(s, (c) => c.charCodeAt(0));
function join(...parts) {
  const x = zero(parts.reduce((a, p) => a + p.length, 0));
  let i = 0;
  for (const p of parts) {
    x.set(p, i);
    i += p.length;
  }
  return x;
}
const box = (s, ...args) =>
  join(u32(8 + args.reduce((n, x) => n + x.length, 0)), four(s), ...args);
const full = (s, ...args) => box(s, u32(0), ...args);
const matrix = join(u32(65536), zero(12), u32(65536), zero(12), u32(1 << 30));
const one = u32(1);
const reader = (b) => new DataView(b.buffer, b.byteOffset, b.byteLength);
function check(ok) {
  if (!ok) throw Error("MP4");
}
const bytes = async (file, off, len) =>
  new Uint8Array(await file.slice(off, off + len).arrayBuffer());
function child(b, type, skip = 8) {
  const v = reader(b);
  for (let i = skip; i + 8 <= b.length;) {
    const n = v.getUint32(i);
    check(n >= 8 && i + n <= b.length);
    if (v.getUint32(i + 4) === reader(four(type)).getUint32(0))
      return b.subarray(i, i + n);
    i += n;
  }
  return null;
}
async function movie(file) {
  for (let i = 0; i + 8 <= file.size;) {
    let h = reader(await bytes(file, i, 16)),
      n = h.getUint32(0);
    if (n === 1) n = Number(h.getBigUint64(8));
    check(n >= 8 && i + n <= file.size);
    if (h.getUint32(4) === 0x6d6f6f76) {
      check(n <= 128 * 1024 ** 2);
      return bytes(file, i, n);
    }
    i += n;
  }
  throw Error("MP4");
}
// Sample entry types of encrypted audio: Apple FairPlay, Audible AAX and
// Common Encryption. Decoders read them as plain AAC.
const PROTECTED = ["drms", "aavd", "enca"];
export async function protectedAudio(file) {
  const m = await movie(file),
    stsd = four("stsd");
  for (let i = 4; i + 24 <= m.length; i++)
    if (stsd.every((c, k) => m[i + k] === c)) {
      const t = String.fromCharCode(...m.subarray(i + 16, i + 20));
      if (PROTECTED.includes(t)) return true;
    }
  return false;
}
const get = (a, i) => reader(a).getUint32(i);
const scale = (a) => get(a, a[8] ? 28 : 20);
export async function inspect(file) {
  const m = await movie(file),
    t = child(m, "trak"),
    md = child(t, "mdia");
  check(get(child(md, "hdlr"), 16) === 0x736f756e);
  const rate = scale(child(md, "mdhd")),
    clock = scale(child(m, "mvhd"));
  const st = child(child(md, "minf"), "stbl"),
    sd = child(st, "stsd");
  const mp = child(sd, "mp4a", 16),
    es = child(mp, "esds", 36);
  check(get(sd, 12) === 1 && rate > 0 && clock > 0);
  // Compare AudioSpecificConfig, ignoring per-file bitrate statistics.
  let asc;
  for (let i = 12; i < es.length; i++)
    if (es[i] === 5) {
      let j = i + 1;
      while (es[j] === 128) j++;
      if (
        es[j] >= 2 &&
        es[j] <= 32 &&
        es[j + 1] >> 3 === 2 &&
        j + 1 + es[j] <= es.length
      ) {
        asc = es.slice(j + 1, j + 1 + es[j]);
        break;
      }
    }
  check(asc);
  const channels = (asc[1] >> 3) & 15;
  check([1, 2].includes(channels));
  const sz = child(st, "stsz"),
    count = get(sz, 16),
    ts = child(st, "stts");
  check(get(sz, 12) === 0 && count > 0 && sz.length === 20 + count * 4);
  let ticks = 0,
    samples = 0;
  for (let i = 16; i < ts.length; i += 8) {
    const num = get(ts, i),
      len = get(ts, i + 4);
    check(
      len === 1024 ||
        (i + 8 === ts.length && num === 1 && len > 0 && len <= 1024),
    );
    ticks += num * len;
    samples += num;
  }
  check(samples === count);
  const ed = child(t, "edts"),
    el = ed && child(ed, "elst"),
    edits = [];
  let frames = 0,
    end = 0;
  if (el) {
    const w = el[8] ? 8 : 4,
      v = reader(el);
    const num = (i) => (w === 8 ? Number(v.getBigUint64(i)) : v.getUint32(i));
    for (let i = 16; i < el.length; i += 2 * w + 4) {
      const len = Math.round((num(i) * rate) / clock),
        start = num(i + w);
      check(
        (num(i) * rate) / clock > 0 &&
          len > 0 &&
          start >= end &&
          start + len <= count * 1024 &&
          get(el, i + 2 * w) === 65536,
      );
      edits.push([start, len]);
      end = start + len;
      frames += len;
    }
  } else {
    edits.push([0, ticks]);
    frames = ticks;
  }
  check(frames > 0);
  const stsc = child(st, "stsc"),
    off = child(st, "stco") || child(st, "co64"),
    wide = off[4] === 99;
  const chunks = get(off, 12),
    o = reader(off),
    s = reader(sz),
    ranges = [];
  let k = 16,
    index = 0;
  for (let i = 1; i <= chunks; i++) {
    if (k + 12 < stsc.length && get(stsc, k + 12) === i) k += 12;
    let pos = wide
        ? Number(o.getBigUint64(16 + 8 * (i - 1)))
        : o.getUint32(16 + 4 * (i - 1)),
      len = 0;
    check(get(stsc, k + 8) === 1);
    for (let j = get(stsc, k + 4); j > 0; j--)
      len += s.getUint32(20 + 4 * index++);
    check(len > 0 && pos + len <= file.size);
    const last = ranges.at(-1);
    if (last && last[0] + last[1] === pos) last[1] += len;
    else ranges.push([pos, len]);
  }
  check(index === count);
  return {
    rate,
    channels,
    frames,
    edits,
    ranges,
    count,
    asc,
    entry: mp.slice(),
    sizes: sz.slice(20),
  };
}
export function entry(rate, ch, asc, bitrate) {
  const descriptor = (n, ...v) =>
    join(
      Uint8Array.of(
        n,
        v.reduce((s, b) => s + b.length, 0),
      ),
      ...v,
    );
  const es = descriptor(
    3,
    u16(1),
    zero(1),
    descriptor(
      4,
      Uint8Array.of(64, 21, 0, 24, 0),
      u32(bitrate),
      u32(bitrate),
      descriptor(5, asc),
    ),
    descriptor(6, Uint8Array.of(2)),
  );
  return box(
    "mp4a",
    zero(6),
    u16(1),
    zero(8),
    u16(ch),
    u16(16),
    zero(4),
    u32(rate * 65536),
    full("esds", es),
  );
}
const header = box("ftyp", four("M4B "), u32(512), four("isomiso2mp41M4B "));
export const payload = header.length + 16;
export const prefix = (n) => join(header, one, four("mdat"), u64(n + 16));
function times(pairs) {
  return full(
    "stts",
    u32(pairs.length),
    ...pairs.map(([num, len]) => join(u32(num), u32(len))),
  );
}
// Limit the number of sample sizes a player must sum when seeking.
function chunks(count, sizes, offset, audio) {
  const block = audio ? Math.min(count, 256) : count,
    n = Math.ceil(count / block);
  const tail = count % block,
    offsets = new DataView(new ArrayBuffer(8 * n));
  let i = 0;
  for (const part of sizes) {
    const view = reader(part);
    for (let j = 0; j < part.length; j += 4) {
      if (i % block === 0)
        offsets.setBigUint64(8 * (i / block), BigInt(offset));
      offset += view.getUint32(j);
      i++;
    }
  }
  check(i === count);
  const sc = full(
    "stsc",
    u32(tail ? 2 : 1),
    one,
    u32(block),
    one,
    tail ? join(u32(n), u32(tail), one) : zero(0),
  );
  return join(sc, full("co64", u32(n), new Uint8Array(offsets.buffer)));
}
function track({
  id,
  rate,
  frames,
  media,
  edits,
  entry,
  stts,
  sizes,
  count,
  offset,
}) {
  const audio = id === 1;
  const tk = box(
    "tkhd",
    u32(0x1000000 + (audio ? 3 : 2)),
    zero(16),
    u32(id),
    zero(4),
    u64(frames),
    zero(12),
    u16(audio ? 256 : 0),
    zero(2),
    matrix,
    zero(8),
  );
  const hd = box(
    "mdhd",
    u32(0x1000000),
    zero(16),
    u32(rate),
    u64(media),
    u16(0x55c4),
    zero(2),
  );
  const handler = full(
    "hdlr",
    zero(4),
    four(audio ? "soun" : "text"),
    zero(12),
    enc(audio ? "SoundHandler\0" : "ChapterHandler\0"),
  );
  const meta = audio
    ? full("smhd", zero(4))
    : box(
        "gmhd",
        full("gmin", u16(64), u16(32768), u16(32768), u16(32768), zero(4)),
        box("text", matrix),
      );
  const di = box("dinf", full("dref", one, box("url ", one)));
  const table = box(
    "stbl",
    full("stsd", one, entry),
    stts,
    chunks(count, sizes, offset, audio),
    full("stsz", zero(4), u32(count), ...sizes),
    // Signal a one-packet AAC recovery distance so readers apply the
    // explicit edit list without a second implicit priming adjustment.
    audio
      ? box("sgpd", u32(0x1000000), four("roll"), u32(2), one, u16(0xffff))
      : zero(0),
    audio ? full("sbgp", four("roll"), one, u32(count), one) : zero(0),
  );
  const link = audio ? box("tref", box("chap", u32(2))) : zero(0);
  const el = box(
    "edts",
    box(
      "elst",
      u32(0x1000000),
      u32(edits.length),
      ...edits.map(([s, l]) => join(u64(l), u64(s), u32(65536))),
    ),
  );
  return box(
    "trak",
    tk,
    el,
    link,
    box("mdia", hd, handler, box("minf", meta, di, table)),
  );
}
function tags({ title, author, narrator, cover }) {
  const data = (type, v) => box("data", u32(type), zero(4), v);
  const tag = (key, val) => (val ? box(key, data(1, enc(val))) : zero(0));
  const list = box(
    "ilst",
    tag("©nam", title),
    tag("©alb", title),
    tag("©ART", author),
    tag("aART", author),
    tag("©wrt", narrator),
    tag("©nrt", narrator),
    narrator
      ? box(
          "----",
          full("mean", enc("com.apple.iTunes")),
          full("name", enc("NARRATOR")),
          data(1, enc(narrator)),
        )
      : zero(0),
    tag("©gen", "Audiobook"),
    box("stik", data(21, Uint8Array.of(2))),
    cover ? box("covr", data(cover[0] === 137 ? 14 : 13, cover)) : zero(0),
  );
  return box(
    "udta",
    full("meta", full("hdlr", zero(4), four("mdirappl"), zero(9)), list),
  );
}
export function finish({
  rate,
  frames,
  count,
  sizes,
  entry,
  edits,
  chapters,
  offset,
  info,
}) {
  check(
    frames > 0 &&
      chapters.length > 0 &&
      chapters.length <= 10000 &&
      count <= 4294967295,
  );
  const mv = box(
    "mvhd",
    u32(0x1000000),
    zero(16),
    u32(rate),
    u64(frames),
    u32(65536),
    u16(256),
    zero(10),
    matrix,
    zero(24),
    u32(3),
  );
  const audio = track({
    id: 1,
    rate,
    frames,
    media: count * 1024,
    edits,
    entry,
    stts: times([[count, 1024]]),
    sizes,
    count,
    offset: payload,
  });
  const text = [],
    dur = [];
  for (const [i, { name, start }] of chapters.entries()) {
    let v = enc(name);
    check(v.length <= 65535);
    // QuickTime text encoding atom: 12 bytes, 0x100 = UTF-8. Players read
    // anything else as Mac Roman.
    text.push(join(u16(v.length), v, box("encd", u32(256))));
    const d = (chapters[i + 1]?.start ?? frames) - start;
    check(d > 0 && d < 4294967296);
    dur.push([1, d]);
  }
  const chapter = track({
    id: 2,
    rate,
    frames,
    media: frames,
    edits: [[0, frames]],
    entry: box("text", zero(6), u16(1), one, one, zero(35)),
    stts: times(dur),
    sizes: text.map((t) => u32(t.length)),
    count: text.length,
    offset,
  });
  const body = join(...text);
  return {
    body,
    moov: box("moov", mv, audio, chapter, tags(info)),
    head: prefix(offset - payload + body.length),
  };
}
