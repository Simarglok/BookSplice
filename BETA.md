## BookSplice 0.5.0 Beta 7

[Open the beta web app](https://simarglok.github.io/BookSplice/beta/) · [Stable web app](https://simarglok.github.io/BookSplice/) · [Stable desktop release](https://github.com/Simarglok/BookSplice/releases/latest)

- **KFX books to EPUB** in the Ebooks tab (desktop and web) and in the MCP server. KFX is the format newer Kindles and the Kindle apps download, and the one Calibre's KFX Output plugin writes. Open or drop a `.kfx` file without DRM. BookSplice converts it to EPUB 3 on your device and fills the form from the book's metadata. Then you save a new EPUB. The KFX file is not changed.
- The book keeps its chapters, styles, embedded fonts, pictures, cover, links, lists, tables and table of contents.
- Pictures stored as JPEG XR, which browsers and ereaders cannot show, are converted to JPEG. BookSplice has its own decoder for this, so it also works in the web app.
- Taken from the book: title, authors ("Last, First" becomes "First Last"), publisher, date, language, description and cover.
- KFX books with DRM are refused with a clear message.
- Tested on 241 real KFX books: 100 from a Calibre library and 141 from a Kindle backup.
  - All converted: under 3 seconds each on the desktop. In the web app, up to 6 seconds for a large illustrated book.
  - The text matches the EPUBs these books were made from: exactly in 72 of 100, and within 0.5% in the rest (spaces and tables of contents).
  - Every page was checked as strict XML, and every picture link points to an existing file. All 5,768 pictures and all 241 covers were kept, including 579 JPEG XR pictures in 24 books.
  - The JPEG XR decoder gives exactly the same pixels as a reference decoder on 89 pictures from these books.

Also in the 0.5.0 betas:
- AZW3 and MOBI to EPUB (Beta 6);
- MCP ebook tools (Beta 5);
- FB2 to EPUB (Beta 4);
- **Find details** in catalogs (Beta 3);
- the **Ebooks** tab, which edits an EPUB's details and cover (Beta 2).

### Testing notes

The macOS archive is for Apple Silicon, ad hoc signed and not notarized. Extract the entire Windows x64 archive before running BookSplice.exe. The Windows build is cross-compiled and has not been run on Windows, including the updater. If you have an earlier 0.5.0 beta, use its **Update** button.

## По-русски

[Открыть бета-версию PWA](https://simarglok.github.io/BookSplice/beta/) · [Стабильная PWA](https://simarglok.github.io/BookSplice/)

**Книги KFX → EPUB** во вкладке «Электронные книги» (приложение и PWA) и в MCP-сервере. KFX — формат, который скачивают новые Kindle и приложения Kindle; его же создаёт дополнение KFX Output для Calibre. Откройте или перетащите файл `.kfx` без DRM. BookSplice сконвертирует его в EPUB 3 прямо на устройстве и заполнит форму из данных книги. Затем вы сохраните новый EPUB. Файл KFX не меняется.

Книга сохраняет главы, стили, встроенные шрифты, картинки, обложку, ссылки, списки, таблицы и оглавление.

Картинки в формате JPEG XR, который не показывают браузеры и читалки, превращаются в JPEG. У BookSplice для этого свой декодер, поэтому это работает и в PWA.

Из книги берутся название, авторы («Фамилия, Имя» становится «Имя Фамилия»), издательство, дата, язык, аннотация и обложка.

Книги KFX с DRM не открываются, и BookSplice понятно объясняет почему.

Проверено на 241 настоящей книге KFX: 100 из библиотеки Calibre и 141 из бэкапа Kindle.
- Все сконвертировались: в приложении меньше 3 секунд на книгу, в PWA до 6 секунд для большой иллюстрированной книги.
- Текст совпадает с EPUB, из которых были сделаны эти книги: полностью в 72 из 100, в остальных расхождение не больше 0,5% (пробелы и оглавления).
- Каждая страница проверена как строгий XML. Все картинки ведут на существующие файлы. Сохранены все 5768 картинок и все 241 обложка, включая 579 картинок JPEG XR в 24 книгах.
- Декодер JPEG XR даёт пиксель в пиксель тот же результат, что и эталонный декодер, на 89 картинках из этих книг.

Из прошлых бет 0.5.0:
- AZW3 и MOBI → EPUB (Beta 6);
- инструменты MCP для электронных книг (Beta 5);
- FB2 → EPUB (Beta 4);
- **«Найти данные»** в каталогах (Beta 3);
- вкладка **«Электронные книги»** для правки данных и обложки EPUB (Beta 2).

Если стоит более ранняя бета 0.5.0, обновитесь кнопкой **«Обновить»**.
