import { marks, overlay } from "./metadata.js";
import { MPEGDecoder } from "mpg123-decoder";
import { Input, BlobSource, ALL_FORMATS, AudioSampleSink } from "mediabunny";
import { parseBlob } from "music-metadata";
import { inspect, finish, payload, entry, protectedAudio } from "./mp4.js";
let ru = false,
  wasm,
  stop = false;
const say = (en, r) => (ru ? r : en);
function assert(ok, en, r) {
  if (!ok) throw Error(say(en, r));
}
function checkStop() {
  if (stop) throw Error("cancel");
}
const source = (file) =>
  new Input({
    source: new BlobSource(file, { maxCacheSize: 4 * 1024 ** 2 }),
    formats: ALL_FORMATS,
  });
async function roles(tags, isMP4) {
  if (!wasm)
    wasm = (
      await WebAssembly.instantiate(
        await (await fetch("./credits.wasm")).arrayBuffer(),
      )
    ).instance.exports;
  const data = new TextEncoder().encode(
    Object.entries(tags)
      .flat()
      .map((x) => String(x ?? "").replaceAll("\0", ""))
      .join("\0"),
  );
  if (data.length > 65536) return ["", ""];
  const ptr = wasm.buffer();
  new Uint8Array(wasm.memory.buffer, ptr, data.length).set(data);
  const len = wasm.resolve(data.length, !!isMP4);
  return new TextDecoder()
    .decode(new Uint8Array(wasm.memory.buffer, ptr, len))
    .split("\0");
}
const drm = () =>
  Error(
    say(
      "Protected by DRM (Audible or Apple). BookSplice does not remove protection",
      "Защищено DRM (Audible или Apple). BookSplice не снимает защиту",
    ),
  );
async function probe(file, needCover) {
  if (/\.aaxc?$/i.test(file.name)) throw drm();
  const head = String.fromCharCode(
    ...new Uint8Array(await file.slice(4, 8).arrayBuffer()),
  );
  if (head === "ftyp" && (await protectedAudio(file).catch(() => false)))
    throw drm();
  const input = source(file);
  try {
    const track = await input.getPrimaryAudioTrack();
    if (!track) throw Error("audio");
    const codec = await track.getCodec(),
      rate = await track.getSampleRate(),
      channels = await track.getNumberOfChannels();
    assert(
      codec && rate && channels && channels <= 2,
      "Only mono and stereo inputs are supported",
      "Поддерживаются моно и стерео",
    );
    const mp4 =
      String.fromCharCode(
        ...new Uint8Array(await file.slice(4, 8).arrayBuffer()),
      ) === "ftyp";
    const part =
      mp4 && codec === "aac" ? await inspect(file).catch(() => null) : null;
    const meta = await parseBlob(file, {
      includeChapters: true,
      skipCovers: !needCover,
    });
    const c = meta.common,
      tags = {
        artist: c.artist,
        album_artist: c.albumArtist,
        composer: c.composer?.join(", "),
      };
    for (const { id, value } of Object.values(meta.native).flat()) {
      const k = id
        .replace(/^(TXXX:|----:com.apple.iTunes:)/i, "")
        .toLowerCase();
      if (
        typeof value === "string" &&
        [
          "author",
          "narrator",
          "narrators",
          "reader",
          "read by",
          "narrated by",
          "series",
          "чтец",
          "автор",
          "исполнитель",
          "book_author",
          "tope",
          "original_artist",
          "asin",
          "audible_asin",
          "cdek",
        ].includes(k)
      )
        tags[k] = value;
    }
    // Audible ASIN written by download tools; used only for Audible lookups.
    const asin = [tags.asin, tags.audible_asin, tags.cdek]
      .map((v) => String(v || "").trim().toUpperCase())
      .find((v) => /^[A-Z0-9]{10}$/.test(v));
    delete tags.asin;
    delete tags.audible_asin;
    delete tags.cdek;
    const [author, narrator] = await roles(tags, mp4);
    const seconds = part
      ? part.frames / part.rate
      : meta.format.duration || (await track.computeDuration());
    assert(
      seconds > 0 && Number.isFinite(seconds),
      "Unknown duration",
      "Не удалось определить длительность",
    );
    const cover = c.picture?.find((p) =>
      ["image/png", "image/jpeg", "image/jpg"].includes(p.format),
    )?.data;
    const chapters = (c.chapters || [])
      .map((x) => ({ name: x.title, start: x.start / (x.timeScale || 1) }))
      .filter((x) => x.start >= 0 && x.start < seconds);
    const stem = file.name.replace(/\.[^.]+$/, "");
    return {
      file,
      stem,
      title: c.title || stem,
      hints: {
        language: c.language,
        year: c.year,
        publisher: c.label?.[0],
        series: c.series,
        seriesNumber: c.seriesNumber,
        edition: c.edition,
      },
      asin,
      album: c.album,
      artist: author || "",
      narrator: narrator || "",
      number: c.track?.no,
      disc: c.disk?.no,
      rate,
      channels,
      codec,
      seconds,
      copy: part ? [part.rate, part.channels, ...part.asc].join() : null,
      chapters,
      cover,
    };
  } finally {
    input.dispose();
  }
}
let last = 0;
function progress(p, label, force = false) {
  if (force || performance.now() - last > 160) {
    postMessage({ type: "progress", p, label });
    last = performance.now();
  }
}
async function scan(files) {
  let tracks = [],
    skipped = [],
    cover;
  for (const [i, file] of files.entries()) {
    checkStop();
    progress(i / files.length, file.name);
    if (file.name.startsWith(".")) continue;
    if (/\.(png|jpe?g)$/i.test(file.name)) {
      if (!cover && file.size <= 12 * 1024 ** 2)
        cover = new Uint8Array(await file.arrayBuffer());
      continue;
    }
    try {
      const t = await probe(file, !cover);
      cover ??= t.cover;
      delete t.cover;
      tracks.push(t);
    } catch (e) {
      skipped.push(file.name + " — " + e.message);
    }
  }
  if (tracks.every((t) => t.number))
    tracks.sort((a, b) => (a.disc || 1) - (b.disc || 1) || a.number - b.number);
  else
    tracks.sort((a, b) =>
      (a.file.webkitRelativePath || a.file.name).localeCompare(
        b.file.webkitRelativePath || b.file.name,
        undefined,
        { numeric: true },
      ),
    );
  postMessage({ type: "scan", tracks, skipped, cover });
}

async function copy(tracks, write) {
  const state = { count: 0, frames: 0, chapters: [], sizes: [], edits: [] };
  let done = 0,
    total = tracks.reduce((n, t) => n + t.file.size, 0);
  for (const [partIndex, t] of tracks.entries()) {
    const x = await inspect(t.file);
    state.entry ??= x.entry;
    state.rate ??= x.rate;
    marks(state.chapters, t, state.frames, x.frames, state.rate, partIndex);
    for (const [s, n] of x.edits) state.edits.push([s + state.count * 1024, n]);
    state.count += x.count;
    state.frames += x.frames;
    state.sizes.push(x.sizes);
    for (const [pos, size] of x.ranges) {
      for (let j = 0; j < size; j += 4 * 1024 ** 2) {
        checkStop();
        const b = new Uint8Array(
          await t.file
            .slice(pos + j, pos + Math.min(j + 4 * 1024 ** 2, size))
            .arrayBuffer(),
        );
        assert(
          b.length === Math.min(size - j, 4 * 1024 ** 2),
          "Read error",
          "Ошибка чтения",
        );
        await write(b);
        done += b.length;
        progress(done / total, t.file.name);
      }
    }
  }
  return state;
}
// Measure this platform encoder's delay with an isolated impulse before writing a book.
async function priming(config) {
  const { sampleRate, numberOfChannels: ch } = config;
  const pcm = new Float32Array(8192 * ch);
  pcm[2048 * ch] = 0.95;
  const packets = [];
  let fail, decoderConfig;
  const e = new AudioEncoder({
    error: (x) => (fail = x),
    output: (p, m) => {
      packets.push(p);
      decoderConfig ??= m?.decoderConfig;
    },
  });
  try {
    e.configure(config);
    const data = new AudioData({
      format: "f32",
      sampleRate,
      numberOfChannels: ch,
      numberOfFrames: 8192,
      timestamp: 0,
      data: pcm,
    });
    e.encode(data);
    data.close();
    await e.flush();
    if (fail) throw fail;
  } finally {
    if (e.state !== "closed") e.close();
  }
  let offset = 0,
    peak = 0,
    index = -1;
  const d = new AudioDecoder({
    error: (x) => (fail = x),
    output: (a) => {
      const v = new Float32Array(a.numberOfFrames);
      a.copyTo(v, { format: "f32-planar", planeIndex: 0 });
      for (let i = 0; i < v.length; i++)
        if (Math.abs(v[i]) > peak) {
          peak = Math.abs(v[i]);
          index = offset + i;
        }
      offset += v.length;
      a.close();
    },
  });
  try {
    d.configure(decoderConfig);
    for (const p of packets) d.decode(p);
    await d.flush();
    if (fail) throw fail;
  } finally {
    if (d.state !== "closed") d.close();
  }
  assert(
    index >= 2048 && index < 10240,
    "AAC timing check failed",
    "Ошибка проверки задержки AAC",
  );
  return index - 2048;
}
async function* samples(t, track) {
  if (t.codec !== "mp3") {
    yield* new AudioSampleSink(track).samples();
    return;
  }
  const dec = new MPEGDecoder({ enableGapless: true });
  try {
    await dec.ready;
    for (let i = 0; i < t.file.size; i += 65536) {
      checkStop();
      const result = dec.decode(
        new Uint8Array(await t.file.slice(i, i + 65536).arrayBuffer()),
      );
      assert(
        !result.errors.length,
        "MP3 decode failed: " + t.file.name,
        "Ошибка декодирования MP3 — " + t.file.name,
      );
      if (!result.samplesDecoded) continue;
      const [left, right] = result.channelData;
      yield {
        numberOfFrames: result.samplesDecoded,
        numberOfChannels: t.channels,
        sampleRate: result.sampleRate,
        close() {},
        copyTo(v) {
          if (t.channels === 1) v.set(left);
          else
            for (let j = 0; j < left.length; j++) {
              v[2 * j] = left[j];
              v[2 * j + 1] = right[j];
            }
        },
      };
    }
  } finally {
    dec.free();
  }
}
async function encode(tracks, write) {
  const rate = tracks.every((t) => t.rate === 48000) ? 48000 : 44100,
    ch = Math.max(...tracks.map((t) => t.channels));
  const bitrate = ch === 1 ? 128000 : 192000,
    config = {
      codec: "mp4a.40.2",
      sampleRate: rate,
      numberOfChannels: ch,
      bitrate,
    };
  assert(
    self.AudioEncoder &&
      (await AudioEncoder.isConfigSupported(config)).supported,
    "AAC encoding is unavailable. Try Chrome on macOS or Windows, or Safari 26+.",
    "Кодирование AAC недоступно. Откройте в Chrome на macOS или Windows либо Safari 26+.",
  );
  const delay = await priming(config);
  const state = { rate, frames: 0, count: 0, chapters: [], sizes: [] };
  const total = tracks.reduce((n, t) => n + t.seconds, 0);
  let err,
    buffer = new Uint8Array(2 ** 20),
    pos = 0,
    waiting = [],
    table = new DataView(new ArrayBuffer(65536)),
    i = 0;
  function queue() {
    if (pos) {
      waiting.push(buffer.subarray(0, pos));
      buffer = new Uint8Array(2 ** 20);
      pos = 0;
    }
  }
  const encoder = new AudioEncoder({
    error: (e) => (err = e),
    output: (chunk, meta) => {
      if (!state.entry) {
        const asc = meta?.decoderConfig?.description;
        const idx = rate === 48000 ? 3 : 4;
        state.entry = entry(
          rate,
          ch,
          asc
            ? new Uint8Array(asc)
            : Uint8Array.of(16 | (idx >> 1), ((idx & 1) << 7) | (ch << 3)),
          bitrate,
        );
      }
      if (pos + chunk.byteLength > buffer.length) queue();
      chunk.copyTo(buffer.subarray(pos));
      pos += chunk.byteLength;
      if (i === table.byteLength) {
        state.sizes.push(new Uint8Array(table.buffer));
        table = new DataView(new ArrayBuffer(65536));
        i = 0;
      }
      table.setUint32(i, chunk.byteLength);
      i += 4;
      state.count++;
    },
  });
  async function drain() {
    if (err) throw err;
    while (waiting.length) await write(waiting.shift());
    checkStop();
  }
  const capacity = 16384;
  let frame = 0,
    raw = new Float32Array(capacity * ch);
  async function send() {
    while (encoder.encodeQueueSize > 12) {
      await new Promise((r) => setTimeout(r, 4));
      await drain();
    }
    const data = new AudioData({
      format: "f32",
      sampleRate: rate,
      numberOfFrames: frame,
      numberOfChannels: ch,
      timestamp: Math.round((state.frames * 1e6) / rate),
      data: raw.subarray(0, frame * ch),
    });
    encoder.encode(data);
    data.close();
    state.frames += frame;
    frame = 0;
    await drain();
  }
  try {
    encoder.configure(config);
    for (const [partIndex, t] of tracks.entries()) {
      const input = source(t.file),
        start = state.frames + frame;
      try {
        const track = await input.getPrimaryAudioTrack(),
          sink = samples(t, track);
        let processed = 0;
        for await (const sample of sink) {
          try {
            checkStop();
            const n = sample.numberOfFrames,
              c = sample.numberOfChannels,
              sr = sample.sampleRate;
            const values = new Float32Array(n * c);
            sample.copyTo(values, { format: "f32", planeIndex: 0 });
            const prev = Math.round((processed * rate) / sr),
              out = Math.round(((processed + n) * rate) / sr) - prev;
            for (let j = 0; j < out; j++) {
              const src = Math.max(0, ((j + prev) * sr) / rate - processed),
                a = Math.min(Math.floor(src), n - 1),
                b = Math.min(a + 1, n - 1),
                f = src - a;
              for (let k = 0; k < ch; k++) {
                let h = k % c;
                raw[frame * ch + k] =
                  values[a * c + h] * (1 - f) + values[b * c + h] * f;
              }
              if (++frame === capacity) await send();
            }
            processed += n;
            progress(state.frames / rate / total, t.file.name);
          } finally {
            sample.close();
          }
        }
        const len = state.frames + frame - start;
        assert(
          len > 0 &&
            Math.abs(len / rate - t.seconds) < Math.max(2, t.seconds * 0.01),
          "Duration mismatch: " + t.file.name,
          "Расхождение длительности — " + t.file.name,
        );
        marks(state.chapters, t, start, len, rate, partIndex);
      } finally {
        input.dispose();
      }
    }
    if (frame) await send();
    const actual = state.frames;
    raw.fill(0);
    frame = 4096;
    await send();
    state.frames = actual;
    await encoder.flush();
    queue();
    await drain();
    state.sizes.push(new Uint8Array(table.buffer, 0, i));
    const extra = state.count * 1024 - state.frames;
    assert(
      extra >= 0 && extra < 16384,
      "Incomplete AAC output",
      "Неполный поток AAC",
    );
    assert(delay <= extra, "Missing AAC tail", "Неполный конец AAC");
    state.edits = [[Math.min(delay, extra), state.frames]];
    return state;
  } finally {
    if (encoder.state !== "closed") encoder.close();
  }
}
let pending;
async function cleanup() {
  if (pending) {
    const previous = pending;
    pending = null;
    await previous.root.removeEntry(previous.name).catch(() => {});
    previous.release?.();
  }
}
async function convert({ tracks, info, handle }) {
  await cleanup();
  let sync,
    stream,
    ok = false,
    offset = payload;
  try {
    if (handle) {
      assert(
        !(await handle.getFile()).size,
        "Choose a new file name",
        "Выберите новое имя файла",
      );
      stream = await handle.createWritable();
    } else {
      assert(
        navigator.storage?.getDirectory,
        "Local storage unavailable",
        "Хранилище браузера недоступно",
      );
      const root = await navigator.storage.getDirectory();
      // Remove abandoned temporary books only when no other tab holds their lock.
      if (navigator.locks) {
        for await (const [old, h] of root.entries()) {
          if (
            h.kind === "file" &&
            /^booksplice-[0-9a-f-]{36}\.m4b$/.test(old)
          ) {
            await navigator.locks.request(
              old,
              { ifAvailable: true },
              async (lock) => {
                if (lock) await root.removeEntry(old).catch(() => {});
              },
            );
          }
        }
      }
      const name = "booksplice-" + crypto.randomUUID() + ".m4b";
      pending = { root, name };
      if (navigator.locks)
        await new Promise((resolve, reject) => {
          navigator.locks
            .request(
              name,
              () =>
                new Promise((release) => {
                  pending.release = release;
                  resolve();
                }),
            )
            .catch(reject);
        });
      handle = await root.getFileHandle(name, { create: true });
      sync = await handle.createSyncAccessHandle();
    }
    async function write(b, at = offset) {
      checkStop();
      if (sync) {
        if (sync.write(b, { at }) !== b.length) throw Error("Storage");
      } else await stream.write({ type: "write", position: at, data: b });
      offset = Math.max(offset, at + b.length);
    }
    const lossless =
      tracks[0].copy && tracks.every((t) => t.copy === tracks[0].copy);
    const s = await (lossless ? copy : encode)(tracks, write);
    checkStop();
    progress(1, say("Checking M4B", "Проверка M4B"), true);
    assert(
      overlay(s, info.edits),
      "Chapter boundaries changed. Undo chapter edits and retry.",
      "Границы глав изменились. Отмените правки глав и повторите.",
    );
    const { body, moov, head } = finish({ ...s, offset, info });
    await write(body);
    await write(moov);
    await write(head, 0);
    if (sync) {
      sync.flush();
      sync.close();
      sync = null;
    } else {
      await stream.close();
      stream = null;
    }
    const file = await handle.getFile(),
      v = await inspect(file);
    assert(
      file.size === offset &&
        v.count === s.count &&
        v.frames === s.frames &&
        v.ranges.reduce((a, b) => a + b[1], 0) +
          payload +
          body.length +
          moov.length ===
          file.size,
      "Invalid output",
      "Проверка файла не пройдена",
    );
    const meta = await parseBlob(file, {
      includeChapters: true,
      skipCovers: true,
    });
    assert(
      meta.common.title === info.title &&
        meta.common.chapters?.length === s.chapters.length,
      "Chapter or title mismatch",
      "Ошибка проверки глав или названия",
    );
    checkStop();
    ok = true;
    postMessage({
      type: "done",
      file: pending ? file : null,
      bytes: file.size,
      frames: s.frames,
      rate: s.rate,
      chapters: s.chapters.length,
    });
  } finally {
    sync?.close();
    if (stream) await stream.abort().catch(() => {});
    if (!ok) await cleanup();
  }
}
onmessage = async ({ data }) => {
  if (data.type === "stop") {
    stop = true;
    return;
  }
  if (data.type === "clean") {
    await cleanup();
    return;
  }
  ru = data.ru;
  stop = false;
  try {
    if (data.type === "scan") await scan(data.files);
    else await convert(data);
  } catch (e) {
    console.error(e.stack);
    postMessage({
      type: "error",
      message: stop ? "cancel" : e.message || String(e),
    });
  }
};
