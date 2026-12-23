async function coverData(url, job, max, image = false) {
  const response = await fetch(url, {
    signal: job.signal,
    credentials: "omit",
    referrerPolicy: "no-referrer",
    redirect: image ? "follow" : "error",
  });
  if (!response.ok) throw Error();
  if (image) {
    // Open Library redirects cover IDs through Internet Archive storage hosts.
    const { protocol, hostname, port } = new URL(response.url);
    if (
      protocol !== "https:" ||
      port ||
      !(
        hostname === "covers.openlibrary.org" ||
        hostname === "archive.org" ||
        hostname.endsWith(".archive.org") ||
        hostname.endsWith(".mzstatic.com")
      )
    )
      throw Error("Unexpected cover origin");
  }
  const reader = response.body.getReader();
  const chunks = [];
  let total = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    if ((total += value.length) > max) {
      await reader.cancel();
      throw Error();
    }
    chunks.push(value);
  }
  return new Blob(chunks, { type: "image/jpeg" });
}

const $ = (id) => document.getElementById(id);
const t = (en, ru) => (document.documentElement.lang === "ru" ? ru : en);
const valid = (id) => Number.isSafeInteger(id) && id > 0;
const langCode = (value) => {
  const code = String(value || "")
    .toLowerCase()
    .split(/[-_]/)[0];
  return (
    {
      en: "eng",
      ru: "rus",
      fr: "fre",
      fra: "fre",
      de: "ger",
      deu: "ger",
      es: "spa",
      it: "ita",
      pt: "por",
      uk: "ukr",
      pl: "pol",
      zh: "chi",
      zho: "chi",
      ja: "jpn",
      nl: "dut",
      nld: "dut",
      ko: "kor",
    }[code] || (/^[a-z]{3}$/.test(code) && code !== "und" ? code : "")
  );
};
function languageName(code) {
  if (!code) return t("Unknown language", "Язык не указан");
  try {
    return new Intl.DisplayNames([document.documentElement.lang], {
      type: "language",
    }).of({ ger: "de", fre: "fr", chi: "zh", dut: "nl" }[code] || code);
  } catch {
    return code;
  }
}
function formatKind(f) {
  if (/audio|cassette|\bcd\b|mp3|аудио/i.test(f)) return "audio";
  if (
    /paperback|hardcover|hardback|softcover|binding|print|brochura|taschenbuch|mass market|poche|перепл[её]т|обложк/i.test(
      f,
    )
  )
    return "print";
  return "other";
}
export function editions(work, entries, language) {
  const rows = [];
  for (const e of entries) {
    const format = String(e.physical_format || "").slice(0, 65);
    const lang = langCode(e.languages?.[0]?.key?.split("/").pop());
    const kind = formatKind(format);
    const year = String(e.publish_date || "").match(
      /\b(?:1\d{3}|20\d\d)\b/,
    )?.[0];
    for (const id of (Array.isArray(e.covers) ? e.covers : [])
      .filter(valid)
      .slice(0, 4)) {
      rows.push({
        id,
        lang,
        kind,
        format,
        year,
        publisher: String(e.publishers?.[0] || "").slice(0, 95),
        title: String(e.title || work.title).slice(0, 160),
      });
    }
  }
  if (valid(work.cover_i) && !rows.some((r) => r.id === work.cover_i))
    rows.push({ id: work.cover_i, lang: "", kind: "other", title: work.title });
  const prefer = langCode(language);
  const score = (r) =>
    (r.kind === "audio" ? 0 : 2) + (prefer && r.lang !== prefer ? 1 : 0);
  return rows.sort((a, b) => score(a) - score(b)).slice(0, 100);
}
const words = (s) =>
  String(s || "")
    .toLowerCase()
    .replaceAll("ё", "е")
    .match(/[\p{L}\p{N}]+/gu) || [];
// Whether a store's result is the book asked for: stores fill the list up
// with other books of the author.
export function about(query, title, author) {
  const q = words(query),
    by = words(author),
    all = words(title),
    main = words(title.split(/[([:]/)[0]);
  return (
    q.length > 0 &&
    (q.every((w) => all.includes(w) || by.includes(w)) ||
      (main.length > 0 &&
        main.every((w) => q.includes(w)) &&
        by.some((w) => q.includes(w))))
  );
}
// Books of an Apple search answer. The address in it is a thumbnail; the same
// picture is served at any size up to the original.
export function appleRows(data, query, kind) {
  const rows = [];
  for (const r of Array.isArray(data?.results) ? data.results : []) {
    const title = String(r.trackName || r.collectionName || "").slice(0, 160),
      id = r.trackId || r.collectionId,
      art = String(r.artworkUrl100 || "");
    if (!valid(id) || !/^https:\/\/[a-z0-9.-]+\.mzstatic\.com\/.+\//.test(art))
      continue;
    if (!about(query, title, r.artistName)) continue;
    rows.push({
      id: "apple" + id,
      url: art.slice(0, art.lastIndexOf("/")) + "/2000x2000bb.jpg",
      lang: "",
      kind,
      format:
        kind === "audio" ? t("Audiobook", "Аудиокнига") : t("Ebook", "Электронная книга"),
      year: String(r.releaseDate || "").slice(0, 4),
      publisher: "Apple Books",
      title,
    });
  }
  return rows.slice(0, 6);
}
const COUNTRY = { ger: "de", fre: "fr", spa: "es", ita: "it", por: "br", pol: "pl", jpn: "jp", dut: "nl" };
function fingerprint(img) {
  const c = document.createElement("canvas");
  c.width = c.height = 16;
  const ctx = c.getContext("2d");
  ctx.drawImage(img, 0, 0, 16, 16);
  return ctx.getImageData(0, 0, 16, 16).data;
}
function duplicate(a, b) {
  if (Math.abs((a.w * b.h) / (b.w * a.h) - 1) > 0.015) return false;
  let d = 0;
  for (let i = 0; i < a.hash.length; i++) d += Math.abs(a.hash[i] - b.hash[i]);
  return d <= 16 * 16 * 3 * 3;
}
// The same search serves the audiobook cover (square layouts) and the ebook
// cover (original proportions only): open() switches the target.
export function gallery({ language, apply, current, tr }) {
  const audio = { language, apply, square: true };
  let target = audio;
  const dialog = $("coverSearch"),
    results = $("coverResults"),
    query = $("coverQuery"),
    status = $("coverStatus"),
    works = $("coverWork"),
    format = $("coverFormat"),
    lang = $("coverLanguage"),
    more = $("coverMore"),
    editor = $("coverEditor"),
    mode = $("coverMode"),
    slider = $("coverOffset"),
    canvas = $("coverCanvas");
  let job,
    books = [],
    // Covers from Apple Books; they answer the query, not one work.
    extra = [],
    rows = [],
    selected,
    loading = false,
    failed = false;
  const assets = new Map();
  function clear() {
    job?.abort();
    job = null;
    loading = false;
    failed = false;
    for (const a of new Set(assets.values())) if (a) URL.revokeObjectURL(a.src);
    assets.clear();
    rows = [];
    results.replaceChildren();
    status.textContent = "";
    more.hidden = $("coverFilters").hidden = true;
  }
  function reset() {
    clear();
    books = [];
    extra = [];
    works.hidden = true;
    works.replaceChildren();
  }
  function start() {
    clear();
    return (job = new AbortController());
  }
  async function fetchData(url, task, max, image = false) {
    const controller = new AbortController(),
      cancel = () => controller.abort();
    task.signal.addEventListener("abort", cancel, { once: true });
    const timer = setTimeout(cancel, 15000);
    try {
      return await coverData(url, controller, max, image);
    } finally {
      clearTimeout(timer);
      task.signal.removeEventListener("abort", cancel);
    }
  }
  function show(text, to) {
    target = to;
    reset();
    query.value = text.trim().slice(0, 250);
    dialog.showModal();
    query.focus();
  }
  $("findCover").onclick = () =>
    show([$("title").value, $("author").value].join(" "), audio);
  $("closeCovers").onclick = () => dialog.close();
  dialog.onclose = reset;
  query.oninput = reset;
  $("coverForm").onsubmit = async (event) => {
    event.preventDefault();
    reset();
    if (!query.value.trim()) return;
    const task = start();
    status.textContent = tr("searching");
    try {
      const params = new URLSearchParams({
        q: query.value.trim(),
        fields: "key,title,author_name,cover_i",
        limit: "12",
      });
      const [found, stores] = await Promise.all([
        fetchData(
          "https://openlibrary.org/search.json?" + params,
          task,
          524288,
        )
          .then(async (d) => JSON.parse(await d.text()).docs)
          .then((d) => d.filter((w) => /^\/works\/OL\d+W$/.test(w.key)))
          .catch(() => null),
        apple(query.value.trim(), task),
      ]);
      if (task !== job) return;
      extra = stores;
      if (!found && !extra.length) throw Error();
      books = found || [];
      if (!books.length && extra.length) {
        failed = !found;
        return showRows([...extra]);
      }
      if (!books.length) {
        status.textContent = tr("noCovers");
        return;
      }
      works.replaceChildren(
        ...books.map(
          (w, i) =>
            new Option(
              [w.title, w.author_name?.[0]].filter(Boolean).join(" · "),
              i,
            ),
        ),
      );
      works.hidden = books.length < 2;
      loadWork();
    } catch {
      if (task === job) status.textContent = tr("coverError");
    }
  };
  works.onchange = loadWork;
  async function apple(text, task) {
    const country = COUNTRY[langCode(target.language())] || "us";
    const ask = async (media, kind) => {
      for (const c of new Set([country, "us"]))
        try {
          const data = await fetchData(
            "https://itunes.apple.com/search?" +
              new URLSearchParams({ term: text, media, country: c, limit: "15" }),
            task,
            1048576,
          );
          const rows = appleRows(JSON.parse(await data.text()), text, kind);
          if (rows.length) return rows;
        } catch {}
      return [];
    };
    return (
      await Promise.all([ask("ebook", "other"), ask("audiobook", "audio")])
    ).flat();
  }
  // Store covers go first; audiobook covers lead for an audiobook and close
  // the list for an ebook.
  const arrange = (list) => {
    const last = (r) => +((r.kind === "audio") !== target.square) * 2 + !r.url;
    return list.sort((a, b) => last(a) - last(b));
  };
  function showRows(list) {
    rows = arrange(list);
    format.value = "";
    lang.replaceChildren(
      new Option(t("All languages", "Все языки"), ""),
      ...[...new Set(rows.map((r) => r.lang).filter(Boolean))].map(
        (c) => new Option(languageName(c), c),
      ),
    );
    $("coverFilters").hidden = !rows.length;
    loadImages();
  }
  async function loadWork() {
    const work = books[+works.value],
      task = start();
    status.textContent = tr("searching");
    let entries = [];
    try {
      const data = await fetchData(
        "https://openlibrary.org" + work.key + "/editions.json?limit=50",
        task,
        4194304,
      );
      entries = JSON.parse(await data.text()).entries;
      if (!Array.isArray(entries)) throw Error();
    } catch {
      if (job !== task) return;
      failed = true;
      entries = [];
    }
    if (task !== job) return;
    // Another work picked by hand shows only the store covers of its book.
    const name = [work.title, work.author_name?.[0]].filter(Boolean).join(" ");
    showRows([
      ...extra.filter((r) => +works.value === 0 || about(name, r.title, name)),
      ...editions(work, entries, target.language()),
    ]);
  }
  const filtered = () =>
    rows.filter(
      (r) =>
        (!format.value || format.value === r.kind) &&
        (!lang.value || lang.value === r.lang),
    );
  const remaining = () => [
    ...new Set(
      filtered()
        .map((r) => r.id)
        .filter((id) => !assets.has(id)),
    ),
  ];
  format.onchange = lang.onchange = () => {
    render();
    if (!loading && remaining().length) loadImages();
  };
  more.onclick = loadImages;
  async function loadImages() {
    const task = job;
    if (!task || loading) return;
    loading = true;
    render();
    let count = 0;
    async function next() {
      while (task === job && count < 8) {
        const id = remaining()[0];
        if (!id) return;
        count++;
        assets.set(id, null);
        const { url } = rows.find((r) => r.id === id);
        if (url) {
          if (!(await load(id, url)) && task === job) failed = true;
          continue;
        }
        // The small copy comes quickly; the original, often much larger,
        // takes its place.
        const cover = "https://covers.openlibrary.org/b/id/" + id;
        const small = await load(id, cover + "-L.jpg?default=false");
        if (task !== job) return;
        const full = await load(id, cover + ".jpg?default=false");
        if (!small && !full && task === job) failed = true;
      }
    }
    async function load(id, url) {
      let src;
      try {
        const blob = await fetchData(url, task, 8388608, true);
        const bytes = new Uint8Array(await blob.slice(0, 3).arrayBuffer());
        if (bytes[0] !== 255 || bytes[1] !== 216 || bytes[2] !== 255)
          throw Error();
        const img = new Image();
        src = img.src = URL.createObjectURL(blob);
        await img.decode();
        if (task !== job) return false;
        const w = img.naturalWidth,
          h = img.naturalHeight;
        if (w < 32 || h < 32 || w * h > 10000000) throw Error();
        const a = { src, blob, w, h, hash: fingerprint(img) };
        const same = [...assets.values()].find((b) => b && duplicate(a, b));
        if (same && same.w * same.h >= w * h) assets.set(id, same);
        else {
          if (same) {
            for (const [key, value] of assets)
              if (value === same) assets.set(key, a);
            if (selected?.asset === same && editor.open) {
              // Keep the current crop while a higher-resolution copy arrives.
              Object.assign(selected, { asset: a, img, w, h });
              draw();
              $("coverApply").disabled = false;
            }
            URL.revokeObjectURL(same.src);
          }
          assets.set(id, a);
          src = null;
        }
        render();
        return true;
      } catch {
        return false;
      } finally {
        if (src) URL.revokeObjectURL(src);
      }
    }
    await Promise.all([next(), next(), next(), next()]);
    if (task !== job) return;
    loading = false;
    render();
  }
  function describe(r) {
    return [
      r.publisher,
      r.year,
      r.format || t("Format unknown", "Формат не указан"),
      r.lang && languageName(r.lang),
    ]
      .filter(Boolean)
      .join(" · ");
  }
  function render() {
    const cards = new Map();
    for (const row of filtered()) {
      const asset = assets.get(row.id);
      if (!asset) continue;
      if (!cards.has(asset)) cards.set(asset, []);
      cards.get(asset).push(row);
    }
    const nodes = [];
    for (const [asset, list] of cards) {
      const item = list[0],
        card = document.createElement("article"),
        button = document.createElement("button"),
        img = new Image(),
        title = document.createElement("strong"),
        meta = document.createElement("span"),
        dim = document.createElement("small");
      img.src = asset.src;
      img.alt = item.title;
      img.loading = "lazy";
      button.setAttribute(
        "aria-label",
        t("Preview", "Просмотр") + " · " + item.title,
      );
      title.textContent = item.title;
      meta.textContent = describe(item);
      dim.textContent =
        asset.w +
        " × " +
        asset.h +
        (list.length > 1 ? " · +" + (list.length - 1) : "");
      button.append(img, title, meta, dim);
      button.onclick = () => preview(asset, list);
      card.append(button);
      nodes.push(card);
    }
    results.replaceChildren(...nodes);
    more.hidden = loading || !remaining().length;
    status.textContent = loading
      ? tr("searching")
      : failed
        ? cards.size
          ? t(
              "Some editions could not be loaded.",
              "Часть изданий не загрузилась.",
            )
          : tr("coverError")
        : cards.size
          ? ""
          : tr("noCovers");
  }
  function draw() {
    const { img, w, h } = selected,
      original = mode.value === "original";
    const size = Math.min(
      2000,
      mode.value === "crop" ? Math.min(w, h) : Math.max(w, h),
    );
    const c = canvas;
    c.width = original ? w : size;
    c.height = original ? h : size;
    const ctx = c.getContext("2d");
    ctx.imageSmoothingQuality = "high";
    slider.parentElement.hidden = mode.value !== "crop" || w === h;
    if (original) ctx.drawImage(img, 0, 0);
    else if (mode.value === "crop") {
      const side = Math.min(w, h),
        p = Number(slider.value) / 100;
      ctx.drawImage(
        img,
        (w - side) * p,
        (h - side) * p,
        side,
        side,
        0,
        0,
        size,
        size,
      );
    } else {
      const bg = document.createElement("canvas");
      bg.width = bg.height = 20;
      const side = Math.min(w, h);
      bg.getContext("2d").drawImage(
        img,
        (w - side) / 2,
        (h - side) / 2,
        side,
        side,
        0,
        0,
        20,
        20,
      );
      ctx.drawImage(bg, 0, 0, size, size);
      ctx.fillStyle = "rgba(0,0,0,0.22)";
      ctx.fillRect(0, 0, size, size);
      const k = size / Math.max(w, h);
      ctx.drawImage(img, (size - w * k) / 2, (size - h * k) / 2, w * k, h * k);
    }
    $("coverDimensions").textContent = c.width + " × " + c.height;
    return c;
  }
  async function preview(asset, list) {
    const img = new Image();
    img.src = asset.src;
    const item = (selected = { asset, img, w: asset.w, h: asset.h });
    $("coverDetails").textContent = list
      .map((r) => r.title + " · " + describe(r))
      .join("\n");
    mode.value =
      asset.w === asset.h || !target.square ? "original" : "blur";
    mode.hidden = !target.square;
    slider.value = 50;
    $("coverApply").disabled = true;
    canvas.width = 1;
    editor.showModal();
    try {
      await img.decode();
      if (item !== selected) return;
      draw();
      $("coverApply").disabled = false;
    } catch {
      if (selected === item && item.img === img)
        $("coverDetails").textContent = tr("coverError");
    }
  }
  mode.onchange = slider.oninput = () => {
    if (selected && selected.img.complete) draw();
  };
  $("coverBack").onclick = () => editor.close();
  editor.onclose = () => {
    if (
      selected &&
      ![...assets.values()].includes(selected.asset) &&
      selected.asset.blob
    )
      URL.revokeObjectURL(selected.asset.src);
    selected = null;
    canvas.width = canvas.height = 1;
  };
  $("coverApply").onclick = async () => {
    const item = selected;
    if (!item) return;
    $("coverApply").disabled = true;
    try {
      const blob =
        mode.value === "original"
          ? item.asset.blob
          : await new Promise((resolve) =>
              canvas.toBlob(resolve, "image/jpeg", 0.9),
            );
      const bytes = new Uint8Array(await blob.arrayBuffer());
      if (selected === item && editor.open && target.apply(bytes)) {
        editor.close();
        dialog.close();
      }
    } catch {
      if (selected === item) $("coverDetails").textContent = tr("coverError");
    } finally {
      if (selected === item) $("coverApply").disabled = false;
    }
  };
  $("editCover").onclick = () => {
    target = audio;
    const bytes = current(),
      img = $("preview");
    if (!bytes || !img.naturalWidth) return;
    if (img.naturalWidth * img.naturalHeight > 10000000) {
      alert(
        t(
          "Editing is limited to 10 MP. Your original is unchanged.",
          "Для правки выберите изображение до 10 Мп. Оригинал сохранён.",
        ),
      );
      return;
    }
    const blob = new Blob([bytes], {
      type: bytes[0] === 137 ? "image/png" : "image/jpeg",
    });
    preview(
      {
        blob,
        src: URL.createObjectURL(blob),
        w: img.naturalWidth,
        h: img.naturalHeight,
      },
      [],
    );
  };
  return {
    // Ebook covers keep their proportions.
    open: (text, opts) => show(text, { ...opts, square: false }),
  };
}
