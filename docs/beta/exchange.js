import {
  keys,
  valid,
  safeTag,
  requestURL,
  linkLimit,
  timeline,
  prompt,
  parse,
  ReplyError,
  notices,
  serviceTrack,
  coverage,
  paginate,
  halve,
  record,
  progress,
  decline,
  summary,
  ranges,
  continuation,
} from "./metadata.js";
import {
  detectLanguage,
  audibleEdition,
  audibleFields,
  audibleChanges,
  alignedChanges,
  musicbrainz,
  releaseURL,
  validAsin,
  asinFrom,
  searchURL,
  audibleRegion,
} from "./sources.js";
const $ = (id) => document.getElementById(id);
const say = (en, ru) => (document.documentElement.lang === "ru" ? ru : en);
const storage = "beta-booksplice-request-v1";
const uid = () => crypto.randomUUID();
async function fingerprint(files) {
  const list = await Promise.all(
    files.map(async (t) => {
      const f = t.file;
      const sample = new Blob([f.slice(0, 4096), f.slice(-4096)]);
      return [
        f.name,
        f.size,
        f.lastModified,
        t.chapters,
        Array.from(
          new Uint8Array(
            await crypto.subtle.digest("SHA-256", await sample.arrayBuffer()),
          ),
        ),
      ];
    }),
  );
  return Array.from(
    new Uint8Array(
      await crypto.subtle.digest(
        "SHA-256",
        new TextEncoder().encode(JSON.stringify(list)),
      ),
    ),
  ).join(".");
}
export function exchange({ tracks, editable, render, tr, duration }) {
  let session,
    layout = [],
    names = {},
    history = [],
    batch = 0,
    pages = [],
    request,
    rows = [],
    states = {},
    directUsed = null,
    generation = 0;
  const dialog = $("exchange"),
    input = $("response"),
    output = $("request"),
    feedback = $("feedback");
  const values = () => Object.fromEntries(keys.map((k) => [k, $(k).value]));
  const current = (id) =>
    keys.includes(id)
      ? $(id).value
      : (names[id] ?? layout.find((x) => x.id === id).name);
  const write = (id, v) => {
    if (keys.includes(id)) $(id).value = v;
    else if (layout.find((x) => x.id === id)?.name === v) delete names[id];
    else names[id] = v;
  };
  const label = (id) =>
    keys.includes(id)
      ? tr(id)
      : "#" +
        (layout.findIndex((x) => x.id === id) + 1) +
        " · " +
        duration(Math.round(layout.find((x) => x.id === id).start));
  // The dialog shows one step at a time: request, reply, review. The user
  // can still open any step. A request counts as sent once it is copied
  // or opened in ChatGPT.
  let sentFor = "";
  const sentKey = () => (session ? session.request + ":" + batch : "");
  function step(name) {
    for (const [k, id] of [
      ["request", "stepRequest"],
      ["reply", "stepReply"],
      ["review", "stepReview"],
    ])
      $(id).open = k === name;
    place(name);
  }
  // Messages belong to the open step: under the request or reply buttons,
  // and above the suggestions they describe in review.
  function place(name) {
    if (name === "review") $("changes").before(feedback);
    // Catalog results sit above the ChatGPT steps: they are the main path.
    else if (name === "request") $("stepRequest").before(feedback);
    else $("stepReply").append(feedback);
  }
  for (const [k, id] of [
    ["request", "stepRequest"],
    ["reply", "stepReply"],
    ["review", "stepReview"],
  ])
    $(id).addEventListener("toggle", () => $(id).open && place(k));
  function stepTitles() {
    $("requestStep").replaceChildren(
      say("Ask ChatGPT", "Спросить ChatGPT") +
        (request ? " · " + say("tracks ", "дорожки ") + range(request) : "") +
        " ",
      badge(),
    );
    $("replyStep").textContent = say("Reply", "Ответ");
    $("reviewStep").textContent =
      say("Review", "Проверка") +
      (rows.length ? " · " + say("suggestions: ", "предложений: ") + rows.length : "");
  }
  function sent() {
    sentFor = sentKey();
    // Opening ChatGPT leaves the page: the reply step waits on return.
    setTimeout(() => step("reply"), 0);
  }
  // The ChatGPT search is experimental: say so wherever it is offered.
  function badge() {
    const b = document.createElement("span");
    b.className = "badge";
    b.textContent = say("Experimental", "Эксперимент");
    return b;
  }
  function sync(busy) {
    $("lookup").hidden = !tracks().length || !!busy;
    $("lookup").textContent =
      say("Find metadata", "Найти метаданные") + (history.length ? " ✓" : "");
  }
  function forget() {
    try {
      localStorage.removeItem(storage);
    } catch {}
  }
  function clear() {
    generation++;
    forget();
    session = null;
    names = {};
    layout = [];
    history = [];
    states = {};
    batch = 0;
    input.value = output.value = "";
    dialog.close();
    reset();
  }
  function reset() {
    rows = [];
    $("changes").replaceChildren();
    feedback.textContent = "";
    delete feedback.dataset.state;
    $("bulk").hidden = true;
    $("continueBatch").hidden = true;
    updateSelection();
    $("undoChanges").disabled = !history.length;
    stepTitles();
  }
  function option(id, en, ru, checked) {
    const box = document.createElement("input"),
      l = document.createElement("label");
    box.type = "checkbox";
    box.id = "send-" + id;
    box.checked = checked;
    l.append(box, say(en, ru));
    $("options").append(l);
    box.onchange = () => {
      session.flags[id] = box.checked;
      if (id !== "restore") {
        session.request = uid();
        batch = 0;
      }
      build();
    };
  }
  function build() {
    reset();
    input.value = "";
    const { flags, base } = session,
      files = tracks(),
      book = {};
    for (const k of keys) if (flags[k] && safeTag(base[k])) book[k] = base[k];
    if (flags.hints)
      for (const [k, v] of Object.entries(files[0].hints || {}))
        if (v != null && safeTag(String(v))) book[k] = String(v);
    // A language code steers ChatGPT to sources in that language.
    const language = detectLanguage(
      files[0].hints?.language,
      base.title,
      base.author,
    );
    if (language) book.language = language;
    else delete book.language;
    if (flags.time)
      book.seconds = Math.round(files.reduce((n, t) => n + t.seconds, 0));
    const chapters = layout.map((c, i) => {
      const name = session.names[c.id] ?? c.name;
      return {
        id: c.id,
        position: i + 1,
        ...(flags.time ? { seconds: Math.round(c.seconds) } : {}),
        ...(flags.names && safeTag(name) && (flags.files || !fromFile(name))
          ? { name }
          : {}),
      };
    });
    const ru = document.documentElement.lang === "ru";
    pages = paginate(
      {
        v: 1,
        request: session.request,
        revision: session.revision,
        batch: batch + 1,
        book,
        count: layout.length,
        chapters,
      },
      session.groups,
      ru,
    );
    batch = Math.min(batch, pages.length - 1);
    request = pages[batch];
    output.value = prompt(request, ru);
    const destination = requestURL(output.value);
    const link = $("sendToChat");
    // Keep the tap a real universal-link navigation. Never truncate a
    // request: a long one is copied and ChatGPT opens without it.
    const fits = destination.length <= linkLimit;
    link.textContent = say("Send to ChatGPT", "Отправить в ChatGPT");
    link.href = fits ? destination : "https://chatgpt.com/open-app";
    link.onclick = () => {
      if (!fits)
        navigator.clipboard?.writeText(output.value).catch(() => {});
      sent();
    };
    if (!fits)
      feedback.textContent = say(
        "Request too long for a link. Send to ChatGPT copies it: paste it into the new chat.",
        "Запрос слишком длинный для ссылки. «Отправить в ChatGPT» скопирует его: вставьте в новый чат.",
      );
    // A single request needs no pager.
    $("pager").hidden = pages.length < 2;
    $("previous").disabled = !batch;
    $("next").disabled = !pages[batch + 1];
    // Later parts can go to the chat that already has the instructions.
    $("copyContinue").hidden = !batch && !session.groups;
    $("batch").textContent =
      batch +
      1 +
      " / " +
      pages.length +
      " · " +
      range(request) +
      " / " +
      layout.length;
    showProgress();
    stepTitles();
    step(input.value.trim() || sentFor === sentKey() ? "reply" : "request");
    if (flags.restore) {
      try {
        localStorage.setItem(
          storage,
          JSON.stringify({ ...session, batch, format: 2 }),
        );
      } catch {
        feedback.textContent = say(
          "Cannot save draft",
          "Не удалось сохранить черновик",
        );
      }
    } else forget();
  }
  function showProgress() {
    const ru = document.documentElement.lang === "ru",
      p = progress(layout, states),
      requested = p.total - p.pending;
    let text = summary(p, ru);
    const gaps = p.open.filter((n) => states[layout[n - 1].id]);
    if (gaps.length)
      text +=
        ". " +
        (ru ? "Без названия пока: дорожки " : "Still without a title: tracks ") +
        ranges(gaps.slice(0, 40)) +
        (gaps.length > 40 ? "…" : "");
    $("accepted").textContent = text;
    // Follow-up covers every track without an accepted or matching title.
    $("gaps").hidden = !requested || !p.ask.length;
    $("gaps").textContent =
      say("Request remaining", "Дозапросить оставшиеся") +
      " (" +
      p.ask.length +
      ")";
  }
  function fromFile(s) {
    return tracks().some(
      (t) =>
        t.stem === s ||
        t.file.webkitRelativePath.split("/").slice(0, -1).includes(s),
    );
  }
  $("lookup").onclick = async () => {
    const token = ++generation;
    if (!session) {
      let hash;
      try {
        hash = await fingerprint(tracks());
      } catch {
        if (token === generation)
          alert(
            say(
              "Cannot verify these files. Select them again.",
              "Не удалось проверить файлы. Выберите их снова.",
            ),
          );
        return;
      }
      if (token !== generation || $("lookup").hidden) return;
      layout = timeline(tracks());
      let draft;
      try {
        draft = JSON.parse(localStorage.getItem(storage));
      } catch {}
      if (
        draft?.hash === hash &&
        draft.flags?.restore &&
        draft.base &&
        draft.names &&
        Number.isInteger(draft.batch) &&
        draft.batch >= 0 &&
        draft.batch < layout.length &&
        draft.format === 2 &&
        (draft.groups === undefined ||
          (Array.isArray(draft.groups) &&
            draft.groups.some((g) => g.length) &&
            draft.groups.every(
              (g) =>
                Array.isArray(g) &&
                g.every(
                  (n, i) =>
                    Number.isInteger(n) &&
                    n > (g[i - 1] ?? 0) &&
                    n <= layout.length,
                ),
            ))) &&
        confirm(
          say(
            "Restore the pending request for these files?",
            "Восстановить запрос для этих файлов?",
          ),
        )
      ) {
        session = draft;
        batch = draft.batch;
      } else
        session = {
          hash,
          request: uid(),
          revision: uid(),
          base: values(),
          names: { ...names },
          flags: {
            title: !fromFile($("title").value),
            author: !fromFile($("author").value),
            narrator: !fromFile($("narrator").value),
            hints: true,
            time: true,
            names: true,
          },
        };
    }
    $("exchangeTitle").textContent = say("Find metadata", "Найти метаданные");
    $("instructions").textContent = say(
      "Suggestions can be incomplete or wrong. Check each one before applying.",
      "Предложения могут быть неполными или ошибочными. Проверяйте каждое перед применением.",
    );
    $("aboutTitle").textContent = say(
      "How it works and what is sent",
      "Как это работает и что отправляется",
    );
    $("aboutSteps").replaceChildren(
      ...[
        say(
          "BookSplice first looks for the edition in Audible and MusicBrainz and matches chapters by duration.",
          "Сначала BookSplice ищет издание в Audible и MusicBrainz и сопоставляет главы по длительности.",
        ),
        say(
          "If nothing fits, Send to ChatGPT opens a chat with the request: book fields, track durations and titles.",
          "Если ничего не подошло, «Отправить в ChatGPT» открывает чат с запросом: поля книги, длительности и названия дорожек.",
        ),
        say(
          "Copy the JSON reply from ChatGPT and paste it in step 2.",
          "Скопируйте ответ JSON из ChatGPT и вставьте его в шаге 2.",
        ),
        say(
          "In step 3 select the suggestions to apply. Nothing changes until you apply.",
          "В шаге 3 выберите, что применить. До применения ничего не меняется.",
        ),
      ].map((text) => {
        const li = document.createElement("li");
        li.textContent = text;
        return li;
      }),
    );
    $("aboutPrivacy").textContent = say(
      "Audio and artwork stay on this device. The request travels in a ChatGPT link and may be sent at once and kept in chat history. The catalog search sends the title to MusicBrainz and the Audible ASIN to api.audnex.us.",
      "Аудио и обложка остаются на устройстве. Запрос передаётся в ссылке ChatGPT: он может отправиться сразу и сохраниться в истории чата. Поиск по каталогам отправляет название в MusicBrainz и ASIN Audible на api.audnex.us.",
    );
    $("settingsTitle").textContent = say(
      "Request settings and text",
      "Настройки и текст запроса",
    );
    for (const [id, en, ru] of [
      ["copyRequest", "Copy", "Скопировать"],
      ["readResponse", "Preview", "Сравнить"],
      ["loadResponse", "Import file", "Из файла"],
      ["matching", "Select matches", "Совпавшие"],
      ["allEdits", "Select all", "Выбрать все"],
      ["none", "Clear", "Снять все"],
      ["applyChanges", "Apply selected", "Применить выбранное"],
      ["undoChanges", "Undo", "Отменить правки"],
      ["forget", "New request", "Новый запрос"],
        ["copyContinue", "Copy for same chat", "Для того же чата"],
      ["pasteResponse", "Paste from clipboard", "Вставить из буфера"],
      ["direct", "Search Audible and MusicBrainz", "Искать в Audible и MusicBrainz"],
    ])
      $(id).textContent = say(en, ru);
    input.placeholder = say("Paste ChatGPT reply", "Вставьте ответ ChatGPT");
    output.setAttribute("aria-label", say("Request", "Запрос"));
    $("closeExchange").setAttribute("aria-label", say("Close", "Закрыть"));
    $("options").replaceChildren();
    for (const k of keys) {
      const l =
        tr(k) +
        (fromFile(session.base[k]) ? say(" (filename)", " (имя файла)") : "");
      option(k, l, l, session.flags[k]);
    }
    for (const [k, en, ru] of [
      ["hints", "Edition tags", "Издание"],
      ["time", "Durations", "Длительности"],
      ["names", "Chapter titles", "Названия глав"],
      ["files", "Include filename titles", "Включить названия из имён файлов"],
      [
        "restore",
        "Save request locally for reopening",
        "Хранить запрос на устройстве для восстановления",
      ],
    ])
      option(k, en, ru, !!session.flags[k]);
    const previous = input.value;
    build();
    input.value = previous;
    dialog.showModal();
    dialog.scrollTop = 0;
    // Catalog search first; ChatGPT is the fallback when it finds nothing.
    if (!history.length && !Object.keys(states).length && !input.value.trim())
      direct(null, $("direct"), true);
  };
  $("closeExchange").onclick = () => dialog.close();
  $("forget").onclick = () => {
    forget();
    session = null;
    states = {};
    input.value = "";
    batch = 0;
    dialog.close();
    $("lookup").click();
  };
  $("previous").onclick = () => {
    batch--;
    build();
  };
  $("next").onclick = () => {
    batch++;
    build();
  };
  // A new request id makes replies to the previous layout fail closed.
  // A reply cut off by ChatGPT's length limit means the request was too
  // large: halve the part and ask again. There is no manual control.
  function split() {
    const groups = halve(pages, batch);
    if (!groups) return false;
    session.groups = groups;
    session.request = uid();
    input.value = "";
    build();
    step("request");
    feedback.textContent = say(
      "ChatGPT's reply was cut off: the request was too long. BookSplice split it into smaller parts. Send the new request for tracks " + range(request) + ".",
      "Ответ ChatGPT оборвался: запрос был слишком длинным. BookSplice разделил его на части поменьше. Отправьте новый запрос для дорожек " + range(request) + ".",
    );
    return true;
  }
  $("gaps").onclick = () => {
    const open = progress(layout, states).ask;
    if (!open.length) return;
    session.groups = [open];
    session.request = uid();
    batch = 0;
    input.value = "";
    build();
    dialog.scrollTop = 0;
  };
  $("copyRequest").onclick = async () => {
    try {
      await navigator.clipboard.writeText(output.value);
      feedback.textContent = say("Copied", "Скопировано");
      sent();
    } catch {
      output.select();
      feedback.textContent = say(
        "Copy the selected text manually",
        "Скопируйте выделенный текст вручную",
      );
    }
  };
  $("copyContinue").onclick = async () => {
    sent();
    const text = continuation(request, document.documentElement.lang === "ru");
    let copied = false;
    try {
      await navigator.clipboard.writeText(text);
      copied = true;
    } catch {
      // Keep the full request in its box. Copy through a temporary field.
      const temp = document.createElement("textarea");
      temp.value = text;
      dialog.append(temp);
      temp.select();
      try {
        copied = document.execCommand("copy");
      } catch {}
      temp.remove();
    }
    feedback.textContent = copied
      ? say(
          "Copied. Paste it into the same ChatGPT chat.",
          "Скопировано. Вставьте в тот же чат ChatGPT.",
        )
      : say(
          "Copy is unavailable in this browser. Select the request and copy it manually.",
          "Копирование недоступно в этом браузере. Выделите запрос и скопируйте вручную.",
        );
  };
  $("pasteResponse").onclick = async () => {
    try {
      const text = await navigator.clipboard.readText();
      if (!text.trim()) throw Error();
      input.value = text;
      preview();
    } catch {
      input.focus();
      feedback.textContent = say(
        "Clipboard unavailable. Paste the reply into the field.",
        "Буфер недоступен. Вставьте ответ в поле.",
      );
    }
  };
  const invalid = (error) => {
    reset();
    feedback.dataset.state = "error";
    feedback.textContent =
      error instanceof ReplyError
        ? error.local(document.documentElement.lang === "ru")
        : say(
            "Could not read the JSON reply. Check the file or paste the text.",
            "Не удалось прочитать ответ JSON. Проверьте файл или вставьте текст.",
          );
    if (error?.foreign) {
      feedback.textContent +=
        " " +
        say(
          "It may be an earlier reply for this book.",
          "Возможно, это прежний ответ для этой книги.",
        );
      const use = document.createElement("button");
      use.type = "button";
      use.textContent = say("Use for this book", "Использовать для этой книги");
      use.onclick = () => {
        if (
          confirm(
            say(
              "Use this reply only if it was made for this book with the same track order. Every suggestion is still shown for review.",
              "Используйте ответ, только если он сделан для этой книги с тем же порядком дорожек. Все предложения всё равно покажутся для проверки.",
            ),
          )
        )
          preview(true);
      };
      feedback.append(" ", use);
    }
    // Only a reply that got as far as its changes was cut off for length.
    if (
      error?.broken &&
      request?.chapters.length > 1 &&
      /"changes"/.test(input.value)
    )
      return split();
    return false;
  };
  input.oninput = reset;
  $("loadResponse").onclick = () => $("responseFile").click();
  $("responseFile").onchange = async (e) => {
    const f = e.target.files[0];
    e.target.value = "";
    if (!f) return;
    if (f.size > 262144)
      return invalid(
        new ReplyError(
          "JSON file exceeds 256 KiB.",
          "Файл JSON больше 256 КиБ.",
        ),
      );
    try {
      input.value = await f.text();
      preview();
    } catch {
      invalid();
    }
  };
  // Search without ChatGPT: the Audible edition (ASIN from the reply, the
  // file tags or the user) gives book fields and chapters with durations;
  // otherwise a MusicBrainz audiobook release with the same track durations.
  // Results replace ChatGPT's suggestions for the same fields and tracks.
  function say2(state, en, ru) {
    const el = document.createElement("span");
    el.dataset.state = state;
    el.textContent = say(en, ru);
    feedback.append(el);
  }
  const hours = (s) => duration(Math.round(s));
  // An inline field for an Audible link or ASIN, with a store search for
  // this book. Audible blocks title searches from web pages.
  function asinForm(r) {
    const box = document.createElement("div"),
      field = document.createElement("input"),
      find = document.createElement("button"),
      store = document.createElement("a"),
      region = audibleRegion(request.book?.language),
      query = [session.base.title, session.base.author].filter(Boolean).join(" ");
    box.id = "asinBox";
    field.id = "asinInput";
    field.type = "text";
    field.autocomplete = "off";
    field.spellcheck = false;
    field.placeholder = say("Audible link or ASIN", "Ссылка Audible или ASIN");
    field.setAttribute("aria-label", field.placeholder);
    find.type = "button";
    find.id = "asinFind";
    find.textContent = say("Use this edition", "Взять это издание");
    store.id = "audibleSearch";
    store.href = searchURL(query, region);
    store.target = "_blank";
    store.rel = "noopener noreferrer";
    store.textContent = say("Find the book on Audible ↗", "Найти книгу на Audible ↗");
    const go = () => {
      const asin = asinFrom(field.value);
      if (!asin) {
        field.setCustomValidity(say("Paste an Audible book link or a 10-character ASIN.", "Вставьте ссылку на книгу в Audible или ASIN из 10 знаков."));
        return field.reportValidity();
      }
      field.setCustomValidity("");
      direct({ ...(r || {}), changes: r?.changes || [], asin }, find);
    };
    find.onclick = go;
    field.onkeydown = (e) => e.key === "Enter" && go();
    field.oninput = () => field.setCustomValidity("");
    const hint = document.createElement("span");
    hint.textContent = say(
      "Audible does not let web pages search its catalog by title. Open the book on Audible and paste its link here: chapters are then matched by duration. The desktop app searches Audible by itself.",
      "Audible не даёт веб-страницам искать в каталоге по названию. Откройте книгу на Audible и вставьте сюда ссылку — главы сопоставятся по длительности. Настольное приложение ищет в Audible само.",
    );
    box.append(hint, store, field, find);
    feedback.append(box);
  }
  async function direct(r, button, auto = false) {
    const label = button.textContent,
      asked = session?.request,
      before = input.value;
    let asin = r?.asin || tracks().map((t) => t.asin).find(validAsin),
      edition = null,
      mb = null;
    if (auto === true)
      say2(
        "info",
        asin ? "Searching Audible and MusicBrainz…" : "Searching MusicBrainz…",
        asin ? "Ищем издание в Audible и MusicBrainz…" : "Ищем издание в MusicBrainz…",
      );
    button.disabled = true;
    button.textContent = say("Searching…", "Поиск…");
    const seconds = layout.map((c) => c.seconds),
      total = seconds.reduce((a, b) => a + b, 0),
      language = request.book?.language;
    const messages = [];
    let busy = false;
    const lookup = async () => {
      edition = asin ? await audibleEdition(asin, language, seconds) : null;
      if (edition?.runtimeMismatch) {
        messages.push([
          "warning",
          "Audible edition " + asin + " lasts " + hours(edition.book.runtime * 60) + ", this book " + hours(total) + ". It is a different edition, so it was not used.",
          "Издание Audible " + asin + " длится " + hours(edition.book.runtime * 60) + ", а эта книга — " + hours(total) + ". Это другое издание, оно не использовано.",
        ]);
        edition = null;
      } else if (edition && !edition.aligned)
        messages.push([
          "warning",
          "Audible lists " + edition.chapters + " chapters. Their durations do not fit the " + layout.length + " tracks, so only book fields are used.",
          "У Audible глав — " + edition.chapters + ". Их длительности не сходятся с " + layout.length + " дорожками, взяты только поля книги.",
        ]);
    };
    await lookup();
    if (!edition?.aligned) {
      const title =
        r?.changes.find((c) => c.id === "title")?.value || session.base.title;
      mb = await musicbrainz(title, seconds);
      if (mb?.unavailable) {
        busy = true;
        mb = null;
      } else if (mb?.generic) {
        messages.push([
          "note",
          "MusicBrainz release “" + mb.title + "” matches the track durations but has only numbered titles.",
          "Издание MusicBrainz «" + mb.title + "» совпадает по длительностям дорожек, но названия там только номера.",
        ]);
        mb = null;
      }
    }
    // Results of an automatic search are dropped once the user moved on.
    if (
      asked !== session?.request ||
      (auto === true && (rows.length || input.value.trim())) ||
      (auto === "reply" && input.value !== before)
    ) {
      button.disabled = false;
      button.textContent = label;
      return;
    }
    button.disabled = false;
    button.textContent = label;
    const found = [];
    if (edition) found.push(...audibleFields(edition, total));
    if (edition?.aligned)
      found.push(...audibleChanges(request, edition.aligned, edition.asin, edition.region));
    else if (mb)
      found.push(
        ...alignedChanges(request, mb.aligned, releaseURL(mb.id), (a) =>
          "MusicBrainz release " + mb.title + (mb.date ? " (" + mb.date + ")" : "") +
          (a.first === a.last ? ", track " + a.first : ", tracks " + a.first + "–" + a.last + " merged by duration"),
        ),
      );
    if (!found.length) {
      // After a ChatGPT reply its suggestions stay on screen.
      if (auto === "reply") {
        for (const m of messages) say2(...m);
        if (!messages.length)
          say2("note", "Audible has no data for ASIN " + asin + ".", "У Audible нет данных по ASIN " + asin + ".");
        return;
      }
      reset();
      for (const m of messages) say2(...m);
      if (busy)
        say2(
          "warning",
          "MusicBrainz is busy and did not answer. Search again in a minute.",
          "MusicBrainz сейчас перегружен и не ответил. Повторите поиск через минуту.",
        );
      else
        say2(
          "warning",
          r?.asin
            ? "This Audible edition does not fit, and MusicBrainz has no edition with matching durations."
            : "MusicBrainz has no edition with matching durations.",
          r?.asin
            ? "Это издание Audible не подходит, а в MusicBrainz нет издания с подходящими длительностями."
            : "В MusicBrainz нет издания с подходящими длительностями.",
        );
      asinForm(r);
      return say2("note", "Or ask ChatGPT below.", "Или спросите ChatGPT ниже.");
    }
    const ids = new Set(found.map((c) => c.id));
    const kept = (r?.changes || [])
      .filter((c) => !ids.has(c.id))
      .map(({ mismatch, ...c }) => c);
    if (edition) directUsed = edition.asin;
    input.value = JSON.stringify(
      {
        v: 1,
        request: request.request,
        revision: request.revision,
        batch: request.batch,
        count: request.count,
        ...(edition ? { asin: edition.asin } : {}),
        ...(r?.note ? { note: r.note } : {}),
        changes: [...kept, ...found],
      },
      null,
      1,
    );
    preview();
    const aligned = edition?.aligned || mb?.aligned;
    if (aligned) {
      const order = aligned.filter((a) => !a.timed).length;
      say2(
        "success",
        (edition ? "Audible" : "MusicBrainz") + ": all " + layout.length + " tracks matched by duration" + (order ? ", " + order + " by order only." : "."),
        (edition ? "Audible" : "MusicBrainz") + ": все " + layout.length + " дорожек сопоставлены по длительности" + (order ? ", только по порядку — " + order + "." : "."),
      );
    }
    for (const m of messages) say2(...m);
  }
  $("direct").onclick = () => direct(null, $("direct"));
  function preview(foreign = false) {
    reset();
    try {
      const r = parse(input.value, request, { foreign: foreign === true });
      record(states, request, r.changes, current);
      showProgress();
      const matched = [];
      const line = (state, text) => {
        if (!text) return;
        const el = document.createElement("span");
        el.dataset.state = state;
        el.textContent = text;
        feedback.append(el);
        return el;
      };
      const linkFor = (c) => {
        const link = document.createElement("a");
        link.href = c.source;
        link.target = "_blank";
        link.rel = "noopener noreferrer";
        link.textContent = new URL(c.source).hostname;
        return link;
      };
      for (const c of r.changes) {
        const old = current(c.id);
        const order = c.basis === "order";
        const protectedTrack = order && serviceTrack(old);
        if (old === c.value && !c.mismatch && !order) {
          matched.push(c);
          continue;
        }
        const conflict =
          old !==
          (keys.includes(c.id)
            ? session.base[c.id]
            : (session.names[c.id] ?? layout.find((x) => x.id === c.id).name));
        const row = document.createElement("article"),
          l = document.createElement("label"),
          box = document.createElement("input"),
          edit = document.createElement("input"),
          reason = document.createElement("div"),
          link = linkFor(c);
        box.type = "checkbox";
        box.disabled =
          c.mismatch || conflict || protectedTrack || old === c.value;
        l.append(box, label(c.id) + " · " + (old || "—"));
        edit.value = c.value;
        edit.maxLength = 250;
        edit.disabled = box.disabled;
        edit.setAttribute("aria-label", label(c.id));
        const badge = document.createElement("strong");
        const seconds = request.chapters.find((ch) => ch.id === c.id)?.seconds;
        const delta =
          seconds && c.duration ? Math.abs(seconds - c.duration) : 0;
        badge.dataset.state =
          box.disabled || order || delta > 1
            ? "warning"
            : keys.includes(c.id)
              ? "info"
              : "success";
        badge.textContent = conflict
          ? say(
              "Local edit. Restart request.",
              "Локальная правка. Обновите запрос.",
            )
          : protectedTrack
            ? say("Credits protected", "Служебная дорожка защищена")
            : c.mismatch
              ? say(
                  "Track or duration mismatch",
                  "Не совпадает дорожка или длительность",
                )
              : order
                ? say(
                    "By order only · check before applying",
                    "По порядку · проверьте вручную",
                  )
                : delta > 1
                  ? say(
                      "Timing differs by " + delta + " s · review",
                      "Разница " + delta + " с · проверьте",
                    )
                  : keys.includes(c.id)
                    ? say("Source provided", "Есть источник")
                    : say(
                        "Position and duration match",
                        "Порядок и длительность совпадают",
                      );
        reason.append(badge, c.reason, " ", link);
        row.append(l, edit, reason);
        $("changes").append(row);
        rows.push({
          id: c.id,
          old,
          box,
          edit,
          match:
            !!seconds &&
            !!c.duration &&
            !order &&
            delta <= 1 &&
            r.count === layout.length,
        });
        box.onchange = updateSelection;
      }
      $("bulk").hidden = !rows.some((x) => !x.box.disabled);
      updateSelection();
      if (pages[batch + 1]) {
        $("continueBatch").hidden = false;
        $("continueBatch").textContent =
          say("Continue", "Продолжить") + " · " + range(pages[batch + 1]);
      }
      const available = rows.some((x) => !x.box.disabled);
      const unchanged = matched.length && !rows.length;
      line(
        unchanged ? "success" : "info",
        unchanged
          ? say(
              "✓ Match. Nothing to apply.",
              "✓ Данные совпадают. Применять нечего.",
            )
          : available
            ? say(
                "Select the suggestions you want to apply.",
                "Выберите предложения для применения.",
              )
            : say("No changes available to apply.", "Нет доступных изменений."),
      );
      for (const c of matched) {
        line("success", label(c.id) + " · " + c.value + " ").append(linkFor(c));
      }
      if (r.count !== layout.length)
        line(
          "warning",
          r.count
            ? say("Source tracks", "Дорожек в источнике") +
                " — " +
                r.count +
                " · " +
                say("in book", "в книге") +
                " — " +
                layout.length
            : say(
                "Source track count unknown.",
                "Число дорожек в источнике неизвестно.",
              ),
        );
      if (r.changes.some((c) => c.basis === "order"))
        line(
          "warning",
          say(
            "Order matches have no verified timing. Check each against the audio before selecting.",
            "Для сопоставлений по порядку время не подтверждено. Сверьте каждое название с аудио перед выбором.",
          ),
        );
      line(
        "note",
        coverage(r.changes, request, document.documentElement.lang === "ru"),
      );
      line(
        "note",
        r.note ? say("ChatGPT note · ", "Комментарий ChatGPT · ") + r.note : "",
      );
      line(
        r.issues.length ? "warning" : "note",
        notices(r, document.documentElement.lang === "ru"),
      );
      if (validAsin(r.asin) && directUsed !== r.asin) {
        const button = document.createElement("button");
        button.type = "button";
        button.id = "audible";
        button.textContent = say(
          "Use Audible chapters (ASIN " + r.asin + ")",
          "Взять главы Audible (ASIN " + r.asin + ")",
        );
        button.title = say(
          "Sends only the ASIN to api.audnex.us and matches Audible chapters to your tracks by duration.",
          "Отправляет только ASIN на api.audnex.us и сопоставляет главы Audible с вашими дорожками по длительности.",
        );
        button.onclick = () => direct(r, button);
        feedback.append(button);
        // Audible chapters carry durations, so use them right away; the
        // button stays for a retry if the lookup fails.
        directUsed = r.asin;
        direct(r, button, "reply");
      }
      stepTitles();
      step("review");
    } catch (error) {
      if (!invalid(error)) step("reply");
    }
  }
  function range(q) {
    const list = q.chapters.map((c) => c.position);
    if (list.at(-1) - list[0] + 1 === list.length)
      return list[0] + "–" + list.at(-1);
    const text = ranges(list);
    return text.length > 60
      ? text.slice(0, text.lastIndexOf(",", 60)) + "…"
      : text;
  }
  function updateSelection() {
    const count = rows.filter((x) => x.box.checked && !x.box.disabled).length;
    $("applyChanges").disabled = !count;
    $("applyChanges").textContent =
      say("Apply selected", "Применить выбранное") + " (" + count + ")";
    $("matching").disabled = !rows.some((x) => x.match && !x.box.disabled);
    $("continueBatch").disabled = !!count;
  }
  for (const mode of ["matching", "allEdits", "none"])
    $(mode).onclick = () => {
      for (const x of rows)
        x.box.checked =
          !x.box.disabled &&
          (mode === "allEdits" || (mode === "matching" && x.match));
      updateSelection();
    };
  $("continueBatch").onclick = () => {
    if (pages[batch + 1]) {
      batch++;
      build();
      dialog.scrollTop = 0;
    }
  };
  $("readResponse").onclick = () => preview();
  $("applyChanges").onclick = () => {
    const changes = rows
      .filter((x) => x.box.checked && !x.box.disabled)
      .map(({ id, old, edit }) => ({ id, old, value: edit.value.trim() }));
    if (changes.some((x) => current(x.id) !== x.old || !valid(x.value)))
      return invalid(
        new ReplyError(
          "The book changed or edited text is invalid. Preview again.",
          "Книга изменилась или правка недопустима. Повторите сравнение.",
        ),
      );
    if (!changes.length || !editable()) return;
    history.push(changes);
    if (session.flags.restore) {
      forget();
      session.flags.restore = false;
    }
    for (const c of changes) {
      write(c.id, c.value);
      if (!keys.includes(c.id)) states[c.id] = "renamed";
    }
    decline(states, request, new Set(changes.map((c) => c.id)));
    reset();
    render();
    input.value = "";
    if (pages[batch + 1]) {
      batch++;
      build();
      dialog.scrollTop = 0;
    } else dialog.close();
  };
  $("undoChanges").onclick = () => {
    if (!history.length || !editable()) return;
    for (const c of history.pop())
      if (current(c.id) === c.value) {
        write(c.id, c.old);
        if (states[c.id] === "renamed") states[c.id] = "review";
      }
    reset();
    render();
    dialog.close();
  };
  return {
    sync,
    clear,
    edits: () => (Object.keys(names).length ? { layout, names } : null),
  };
}
