## BookSplice 0.5.0 Beta 6

[Open the beta web app](https://simarglok.github.io/BookSplice/beta/) · [Stable web app](https://simarglok.github.io/BookSplice/) · [Stable desktop release](https://github.com/Simarglok/BookSplice/releases/latest)

- **Kindle books to EPUB** in the Ebooks tab (desktop and web) and in the MCP server. Open or drop a `.azw3` or `.mobi` file without DRM. BookSplice converts it to EPUB 3 on your device and fills the form from the book's metadata. Then you save a new EPUB. The Kindle file is not changed.
- New Kindle books (AZW3, KF8) keep their chapters, styles, embedded fonts, pictures, cover, links and table of contents. Old MOBI books (KF6) are split into pages at their page breaks. Their links, pictures and old-style formatting (indents, alignment, font sizes) are kept.
- Taken from the book: title, authors, publisher, date, ISBN, subjects, description, language and cover.
- Books with DRM (most AZW files bought from Amazon, Kindle dictionaries) are refused with a clear message. So are KFX books, the format newer Kindles download.
- Tested on 47 real Kindle books: 43 AZW3 from a real library, plus old and combined MOBI files made by Calibre.
  - All converted in under a second each, also in the web app.
  - Every page was checked as strict XML, and every link, picture, style and font points to an existing file.
  - The text, pictures and table of contents match Calibre's own conversion of the same books.
  - 4 books with DRM were refused.
- Fixed: after you save a book, opening another one no longer asks to discard changes, unless you edited it again after saving.

Also in the 0.5.0 betas:
- MCP ebook tools (Beta 5);
- FB2 to EPUB (Beta 4);
- **Find details** in catalogs (Beta 3);
- the **Ebooks** tab, which edits an EPUB's details and cover (Beta 2).

### Testing notes

The macOS archive is for Apple Silicon, ad hoc signed and not notarized. Extract the entire Windows x64 archive before running BookSplice.exe. The Windows build is cross-compiled and has not been run on Windows, including the updater. If you have an earlier 0.5.0 beta, use its **Update** button.

## По-русски

[Открыть бета-версию PWA](https://simarglok.github.io/BookSplice/beta/) · [Стабильная PWA](https://simarglok.github.io/BookSplice/)

**Книги Kindle → EPUB** во вкладке «Электронные книги» (приложение и PWA) и в MCP-сервере. Откройте или перетащите файл `.azw3` или `.mobi` без DRM. BookSplice сконвертирует его в EPUB 3 прямо на устройстве и заполнит форму из данных книги. Затем вы сохраните новый EPUB. Файл Kindle не меняется.

Новые книги Kindle (AZW3, KF8) сохраняют главы, стили, встроенные шрифты, картинки, обложку, ссылки и оглавление. Старые MOBI (KF6) делятся на страницы по разрывам страниц. Их ссылки, картинки и старое оформление (отступы, выравнивание, размеры шрифта) сохраняются.

Из книги берутся название, авторы, издательство, дата, ISBN, жанры, аннотация, язык и обложка.

Книги с DRM (большинство купленных на Amazon файлов AZW, словари Kindle) не открываются, и BookSplice понятно объясняет почему. Так же и с книгами KFX: это формат, который скачивают новые Kindle.

Проверено на 47 настоящих книгах Kindle: 43 AZW3 из настоящей библиотеки, а также старые и комбинированные MOBI, сделанные в Calibre.
- Каждая сконвертировалась меньше чем за секунду, в том числе в PWA.
- Каждая страница проверена как строгий XML. Все ссылки, картинки, стили и шрифты ведут на существующие файлы.
- Текст, картинки и оглавление совпадают с конвертацией тех же книг в Calibre.
- 4 книги с DRM отклонены.

Исправлено: после сохранения книги открытие другой больше не спрашивает, отменить ли правки. Вопрос появится, только если вы правили книгу после сохранения.

Из прошлых бет 0.5.0:
- инструменты MCP для электронных книг (Beta 5);
- FB2 → EPUB (Beta 4);
- **«Найти данные»** в каталогах (Beta 3);
- вкладка **«Электронные книги»** для правки данных и обложки EPUB (Beta 2).

Если стоит более ранняя бета 0.5.0, обновитесь кнопкой **«Обновить»**.
