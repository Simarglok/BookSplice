## BookSplice 0.5.1 Beta 3

[Open the beta web app](https://simarglok.github.io/BookSplice/beta/) · [Stable web app](https://simarglok.github.io/BookSplice/) · [Stable desktop release](https://github.com/Simarglok/BookSplice/releases/latest)

New in the **Ebooks** tab, the web app and the MCP server:

- **HTML to EPUB.** Open an `.html`, `.htm` or `.xhtml` file and save it as an EPUB. Contents are made from the headings, and the title, author, language and description are taken from the page.
- **Downloads from the Archive of Our Own.** Author, series, fandoms, relationships, tags, summary, language and date go into the book's details, and each chapter is in the contents.
- Pictures are kept when they are inside the HTML file. Pictures in separate files or on the web are not loaded. Fonts, colours and page layout are left to the reader.
- Converting a folder skips HTML files, because a saved site has hundreds. Choose such files directly.

From Beta 2, in the MCP server, for agents that sort out an audiobook library:

- **More details in an M4B.** `update_book` also sets the series and number, description, publisher, date, language, ISBN, ASIN and copyright.
- **New tags without a new build.** `save_tags` saves a copy of a finished M4B with a new cover, title, credits and details. Audio and chapters are copied as they are and then checked. The source is not changed, and existing files are never replaced. New chapter titles still need `build_m4b`.
- **LitRes for Russian audiobooks.** `find_metadata` finds the edition with the same runtime and suggests its credits, series, ISBN, description and cover. Chapter titles come from the contents of the ebook. They are suggested only when the lengths of the chapters in the text and in the audio agree, or when the number of chapters is the same.
- **Covers from Audible and LitRes.** `find_metadata` gives a `cover_url` for `update_book`.

In the app and in the MCP server:

- **Details are kept.** Building from an M4B that has a series, ISBN, publisher or ASIN keeps them. Before, they were lost.

From Beta 1: audiobooks can be saved to exFAT disks on a Mac.

The app window does not show the new audiobook details yet.

### Testing notes

The macOS archive is for Apple Silicon, ad hoc signed and not notarized. Extract the entire Windows x64 archive before running BookSplice.exe. The Windows build is cross-compiled; its tests run on Windows, but its window and the updater have not been tried on real Windows.

## По-русски

[Открыть бета-версию PWA](https://simarglok.github.io/BookSplice/beta/) · [Стабильная PWA](https://simarglok.github.io/BookSplice/)

Новое на вкладке «Электронные книги», в веб-версии и на сервере MCP:

- **HTML в EPUB.** Откройте файл `.html`, `.htm` или `.xhtml` и сохраните его как EPUB. Оглавление собирается из заголовков, а название, автор, язык и описание берутся со страницы.
- **Файлы с Archive of Our Own.** Автор, серия, фэндомы, отношения, теги, описание, язык и дата попадают в данные книги, а каждая глава – в оглавление.
- Картинки сохраняются, если они внутри самого HTML. Картинки из отдельных файлов и из интернета не загружаются. Шрифты, цвета и разметка страницы остаются за читалкой.
- При конвертации папки файлы HTML пропускаются: в сохранённом сайте их сотни. Выбирайте такие файлы напрямую.

Из Beta 2, на сервере MCP, для агентов, которые приводят в порядок библиотеку аудиокниг:

- **Больше данных в M4B.** `update_book` записывает ещё серию и номер, описание, издательство, дату, язык, ISBN, ASIN и авторские права.
- **Новые теги без сборки.** `save_tags` сохраняет копию готовой M4B с новой обложкой, названием, автором, чтецом и остальными данными. Звук и главы копируются как есть, затем копия проверяется. Исходный файл не меняется, существующие файлы не заменяются. Для новых названий глав по-прежнему нужен `build_m4b`.
- **ЛитРес для русских аудиокниг.** `find_metadata` находит издание той же длительности и предлагает автора, чтеца, серию, ISBN, описание и обложку. Названия глав берутся из оглавления электронной книги. Они предлагаются, только если длина глав в тексте и в записи согласуется или совпадает число глав.
- **Обложки из Audible и ЛитРес.** `find_metadata` даёт `cover_url` для `update_book`.

В приложении и в сервере MCP:

- **Данные не теряются.** При сборке из M4B, где есть серия, ISBN, издательство или ASIN, они сохраняются. Раньше пропадали.

Из первой беты: на Mac аудиокниги можно сохранять на диски exFAT.

В окне приложения новые данные аудиокниг пока не показываются.
