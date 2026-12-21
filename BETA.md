## BookSplice 0.5.0 Beta 4

[Open the beta web app](https://simarglok.github.io/BookSplice/beta/) · [Stable web app](https://simarglok.github.io/BookSplice/) · [Stable desktop release](https://github.com/Simarglok/BookSplice/releases/latest)

- **FB2 to EPUB** in the Ebooks tab (desktop and web). Open or drop an `.fb2` or `.fb2.zip` file: BookSplice converts it to EPUB 3 on your device, fills the form from the FB2 description, and you save a new EPUB. The FB2 file is not changed.
- Taken from the FB2: title, authors, the book's series and number, language, publisher, year, ISBN, genres (FB2 genre codes become names, for example Fantasy), description and cover. A publisher's series and a series number 0 are left out.
- The text keeps chapters and nested sections with a table of contents, epigraphs, poems, quotes, tables, pictures, emphasis and footnotes; notes go to their own page with links both ways. Long chapters are split into smaller pages so readers stay fast.
- Old Russian FB2 files in Windows-1251 are read correctly.
- Tested on 18 FB2 books from a real library, from 0.7 to 10 MB: all converted in under a second on the desktop (about 2 seconds for the largest in the web app). Every page was checked as strict XML, and every link, note and picture points to an existing file.
- Sizes under 1 MB are shown in KB.

Also in the 0.5.0 betas: **Find details** (Beta 3) looks the book up in Open Library and, on the desktop, LitRes; the **Ebooks** tab (Beta 2) edits an EPUB's details and cover and saves a checked new file. Books with DRM are refused.

### Testing notes

The macOS archive is for Apple Silicon, ad hoc signed and not notarized. Extract the entire Windows x64 archive before running BookSplice.exe. The Windows build is cross-compiled and has not been run on Windows, including the updater. If you have an earlier 0.5.0 beta, use its **Update** button.

## По-русски

[Открыть бета-версию PWA](https://simarglok.github.io/BookSplice/beta/) · [Стабильная PWA](https://simarglok.github.io/BookSplice/)

**FB2 → EPUB** во вкладке «Электронные книги» (приложение и PWA). Откройте или перетащите файл `.fb2` или `.fb2.zip`: BookSplice сконвертирует его в EPUB 3 прямо на устройстве и заполнит форму из описания FB2, а вы сохраните новый EPUB. Файл FB2 не меняется.

Из FB2 берутся название, авторы, серия книги и номер, язык, издательство, год, ISBN, жанры (коды жанров FB2 превращаются в названия, например «Фэнтези»), аннотация и обложка. Издательская серия и номер 0 не переносятся.

В тексте сохраняются главы и вложенные разделы с оглавлением, эпиграфы, стихи, цитаты, таблицы, картинки, выделения и сноски. Примечания вынесены на отдельную страницу, ссылки работают в обе стороны. Длинные главы делятся на страницы поменьше, чтобы читалки не тормозили.

Старые русские FB2 в кодировке Windows-1251 читаются правильно.

Проверено на 18 книгах FB2 из настоящей библиотеки, от 0,7 до 10 МБ: в приложении каждая сконвертировалась меньше чем за секунду (в PWA самая большая — около 2 секунд). Каждая страница проверена как строгий XML, все ссылки, сноски и картинки ведут на существующие файлы.

Размер меньше 1 МБ показывается в КБ.

Из прошлых бет 0.5.0: **«Найти данные»** (Beta 3) ищет книгу в Open Library, а в приложении ещё и в ЛитРес; вкладка **«Электронные книги»** (Beta 2) правит данные и обложку EPUB и сохраняет проверенный новый файл. Книги с DRM не открываются.

Если стоит более ранняя бета 0.5.0, обновитесь кнопкой **«Обновить»**.
