// Loaded in the head without defer. The markup carries only string keys, so
// filling them after the first paint would move the page. The observer fills
// each element as the parser adds it, before anything is painted.
(() => {
  const dict = {
    tabAudio: ["Audiobooks", "Аудиокниги"],
    tabEbook: ["Ebooks", "Электронные книги"],
    ebookHeading: ["Edit an ebook", "Оформить электронную книгу"],
    authors: ["Authors", "Авторы"],
    authorsHint: ["Separate several with &", "Нескольких разделяйте знаком &"],
    series: ["Series", "Серия"],
    seriesIndex: ["No.", "№"],
    moreFields: ["Language, publisher, ISBN, description", "Язык, издательство, ISBN, аннотация"],
    language: ["Language", "Язык"],
    publisher: ["Publisher", "Издательство"],
    published: ["Published", "Дата издания"],
    subjects: ["Genres", "Жанры"],
    subjectsHint: ["Separated by commas", "Через запятую"],
    description: ["Description", "Аннотация"],
    ebookBook: ["Book", "Книга"],
    ebookOther: ["Another book", "Другая книга"],
    ebookDrop: ["Drop a book here: EPUB, FB2, Kindle, DOCX, RTF, TXT, HTML and more", "Перетащите книгу сюда: EPUB, FB2, Kindle, DOCX, RTF, TXT, HTML и другие"],
    ebookHint: [
      "Edit title, authors, series and cover. The original file stays unchanged.",
      "Правьте название, авторов, серию и обложку. Исходный файл не меняется.",
    ],
    ebookChoose: ["Choose book", "Выбрать книгу"],
    ebookFolder: ["Folder to EPUB…", "Папку в EPUB…"],
    batchTitle: ["Books to EPUB", "Книги в EPUB"],
    batchSave: ["Save ZIP with EPUBs", "Сохранить ZIP с EPUB"],
    batchStop: ["Stop", "Остановить"],
    ebookUndo: ["Undo changes", "Отменить правки"],
    tocFile: ["Restore from the file", "Вернуть как в файле"],
    tocAuto: ["Improve automatically", "Исправить автоматически"],
    catalogFind: ["Find details", "Найти данные"],
    catalogTitle: ["Details from catalogs", "Данные из каталогов"],
    catalogClose: ["Close", "Закрыть"],
    catalogAgain: ["Search again", "Искать снова"],
    catalogTake: ["What to fill in", "Что подставить"],
    catalogApply: ["Fill in selected", "Подставить выбранное"],
    catalogPage: ["Book page", "Страница книги"],
    ebookNone: ["No book", "Книга не выбрана"],
    ebookSave: ["Save EPUB", "Сохранить EPUB"],
    updateApp: ["Check for updates", "Проверить обновления"],
    editCover: ["Edit", "Правка"],
    allFormats: ["All editions", "Все издания"],
    audioOnly: ["Audiobooks", "Аудиокниги"],
    printOnly: ["Print", "Печатные"],
    moreCovers: ["Show more", "Показать ещё"],
    originalCover: ["Original proportions", "Исходные пропорции"],
    blurCover: ["Square · soft background", "Квадрат · размытый фон"],
    cropCover: ["Square · crop", "Квадрат · обрезка"],
    positionCover: ["Crop position", "Положение кадра"],
    backCover: ["Back", "Назад"],
    applyImage: ["Apply", "Применить"],
    previewCover: ["Cover preview", "Предпросмотр обложки"],
    findCover: ["Find cover", "Найти обложку"],
    coverInfo: [
      "Open Library and Apple Books receive your search text. Images may load from Internet Archive. Check the edition.",
      "Текст поиска получат Open Library и Apple Books. Обложки могут загружаться из Internet Archive. Проверьте издание.",
    ],
    coverHint: ["Title and author", "Название и автор"],
    search: ["Search", "Найти"],
    searching: ["Searching…", "Идёт поиск…"],
    noCovers: [
      "No covers found. Try a shorter query.",
      "Обложек нет. Попробуйте сократить запрос.",
    ],
    coverError: [
      "Could not load covers. Try again.",
      "Не удалось загрузить обложки. Повторите поиск.",
    ],
    applyCover: ["Use cover", "Выбрать"],
    new: ["New book", "Новая книга"],
    heading: ["Create an audiobook", "Создать аудиокнигу"],
    private: ["Your files stay on this device", "Файлы остаются на устройстве"],
    cover: ["Add cover", "Добавить обложку"],
    removeCover: ["Remove cover", "Убрать обложку"],
    title: ["Title", "Название"],
    titleHint: ["Book title", "Название книги"],
    author: ["Author", "Автор"],
    narrator: ["Narrator", "Чтец"],
    parts: ["Book parts", "Части книги"],
    add: ["Add", "Добавить"],
    drop: ["Drop files or a folder here", "Перетащите файлы или папку"],
    hint: [
      "All parts will become one M4B audiobook.",
      "Все части станут одной аудиокнигой в M4B.",
    ],
    files: ["Choose files", "Выбрать файлы"],
    folder: ["Folder", "Папка"],
    cancel: ["Cancel", "Отменить"],
    create: ["Create M4B", "Создать M4B"],
    download: ["Save M4B", "Сохранить M4B"],
    native: ["Desktop version", "Для компьютера"],
    automatic: [
      "Automatic format detection",
      "Формат определяется автоматически",
    ],
    copy: ["AAC · Original quality", "AAC · Без перекодирования"],
    encode: ["AAC · High quality", "AAC · Высокое качество"],
    scan: ["Reading files", "Чтение файлов"],
    run: ["Creating M4B", "Создание M4B"],
    working: ["Working", "Обработка"],
    up: ["Move up", "Выше"],
    down: ["Move down", "Ниже"],
    remove: ["Remove", "Удалить"],
    chapters: ["Chapters", "Глав"],
    titles: ["Chapter titles", "Названия глав"],
    renamed: ["renamed", "переименовано"],
    was: ["Was", "Было"],
    failed: ["Could not finish", "Не удалось завершить"],
    saved: ["M4B saved", "M4B сохранён"],
    ready: [
      "Ready. Save the book before leaving this page.",
      "Готово. Сохраните книгу перед закрытием страницы.",
    ],
    skip: ["Skipped files", "Пропущено файлов"],
    mixed: [
      "Multiple albums. Review the list before creating one book.",
      "Несколько альбомов. Проверьте состав книги перед объединением.",
    ],
    confirm: ["Use these parts", "Состав верный"],
    duplicate: ["Already added", "Уже добавлено"],
    reset: ["Clear the current book?", "Очистить текущую книгу?"],
    image: [
      "Choose a JPEG or PNG under 12 MB.",
      "Выберите JPEG или PNG до 12 МБ.",
    ],
    stay: [
      "Keep this tab open until the file is ready.",
      "Оставьте вкладку открытой до окончания сборки.",
    ],
    unsupported: [
      "This browser cannot write the file locally. Try the desktop version or a recent Chrome or Safari in a regular window.",
      "Браузер не может записать файл локально. Используйте приложение или обычное окно новой версии Chrome или Safari.",
    ],
    quota: [
      "Not enough temporary storage. Try a regular Chrome window or the desktop version.",
      "Не хватает временного места. Попробуйте обычное окно Chrome или приложение.",
    ],
    saveFirst: [
      "Save the finished book before changing the project. Continue?",
      "Сохраните готовую книгу перед изменениями. Продолжить?",
    ],
    unavailable: [
      "No supported audio found.",
      "Не найдено подходящих аудиофайлов.",
    ],
    untitled: ["Enter a book title", "Введите название книги"],
    newName: [
      "Choose a new file name. Existing files are protected.",
      "Выберите новое имя. Существующие файлы защищены.",
    ],
  };
  const storage = "beta-booksplice-language";
  let lang = "";
  try {
    lang = localStorage.getItem(storage);
  } catch {}
  if (!["en", "ru"].includes(lang))
    lang = /^ru\b/i.test(navigator.language) ? "ru" : "en";
  document.documentElement.lang = lang;
  // The remembered tab is shown from the first paint too.
  const tabKey = storage.replace("language", "tab");
  let ebook = false;
  try {
    ebook = localStorage.getItem(tabKey) === "ebook";
  } catch {}
  const showEbooks = () => {
    for (const [id, on] of [
      ["Audio", false],
      ["Ebook", true],
    ]) {
      const view = document.getElementById(id.toLowerCase() + "View");
      if (view) view.hidden = !on;
      document.getElementById("tab" + id)?.setAttribute("aria-selected", on);
    }
  };
  const fill = (x) => {
    const { t, ph } = x.dataset;
    if (t) x.textContent = dict[t]?.[+(lang === "ru")] ?? t;
    if (ph) x.placeholder = dict[ph]?.[+(lang === "ru")] ?? ph;
  };
  const observer = new MutationObserver((records) => {
    for (const { addedNodes } of records)
      for (const node of addedNodes)
        if (node instanceof HTMLElement) {
          fill(node);
          node.querySelectorAll("[data-t], [data-ph]").forEach(fill);
        }
    if (ebook) showEbooks();
  });
  observer.observe(document.documentElement, {
    childList: true,
    subtree: true,
  });
  // From here on app.js switches languages itself.
  document.addEventListener("DOMContentLoaded", () => observer.disconnect());
  window.bookspliceText = { dict, storage, tabKey };
})();
