## BookSplice 0.5.1 Beta 5

[Open the beta web app](https://simarglok.github.io/BookSplice/beta/) · [Stable web app](https://simarglok.github.io/BookSplice/) · [Stable desktop release](https://github.com/Simarglok/BookSplice/releases/latest)

New in the MCP server:

- **A whole library in one call.** `process_library` looks up every book in a folder and saves the certain ones as new M4B files in another folder. Books with a doubt are left open for the agent, with the reasons: no edition, only numbered chapters, no cover. Sources are not changed, and nothing is overwritten.
- **Chapter titles without a new build.** `save_tags` now also writes new chapter titles into a copy of a finished M4B. The audio is copied as it is.
- **Covers side by side.** `find_covers` searches Apple Books, LitRes and Open Library and returns one numbered picture with the real sizes. The agent then names the number.

Fixed:

- **Another book as the edition.** Audible could offer a different book with the same length. The title is now compared too, in the app as well.
- `save_tags` refused books that were joined from several M4B files.
- “(Narrated by …)” is no longer part of a title from Audible.
- On a Mac, titles taken from file names with letters like “ё” or “й” are now found in catalogs.

From Beta 4, in the MCP server, so that agents do less by hand and use far fewer tokens:

- **Short answers.** Long chapter lists, file lists and descriptions come only when the agent asks for them with `include`. A book with 76 chapters now takes about 3,000 characters from opening to new metadata, instead of about 50,000.
- **Suggestions by name.** `update_book` with `apply` takes the fields, the cover and the chapter titles found by `find_metadata`. The agent does not copy them back.
- **Several chapters in one file** keep all their names, like “74. Ghostblood • 75. In the Top Room”.
- **`check_m4b`** checks a whole folder of finished books in one call and compares it with the sources: length, chapters, lost details, missing books.
- **Clear search results.** `find_metadata` says what Audible, MusicBrainz and LitRes each answered.
- **No polling.** `build_status` can wait until the build ends.

The shape of the answers of `scan_library`, `open_book`, `get_book`, `find_metadata`, `update_book`, `update_ebook` and `save_ebook` has changed. Scripts that read them need an update.

From Beta 3, in the **Ebooks** tab, the web app and the MCP server:

- **HTML to EPUB.** Open an `.html`, `.htm` or `.xhtml` file and save it as an EPUB. Contents are made from the headings, and the title, author, language and description are taken from the page.
- **Downloads from the Archive of Our Own.** Author, series, fandoms, relationships, tags, summary, language and date go into the book's details, and each chapter is in the contents.
- Pictures are kept when they are inside the HTML file. Pictures in separate files or on the web are not loaded. Fonts, colours and page layout are left to the reader.
- Converting a folder skips HTML files, because a saved site has hundreds. Choose such files directly.

From Beta 2, in the MCP server, for agents that sort out an audiobook library:

- **More details in an M4B.** `update_book` also sets the series and number, description, publisher, date, language, ISBN, ASIN and copyright.
- **New tags without a new build.** `save_tags` saves a copy of a finished M4B with a new cover, title, credits and details. Audio and chapters are copied as they are and then checked. The source is not changed, and existing files are never replaced.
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

Новое на сервере MCP:

- **Целая библиотека одним вызовом.** `process_library` ищет каждую книгу из папки и сохраняет надёжно найденные как новые M4B в другую папку. Сомнительные книги остаются открытыми для агента, с причинами: нет издания, главы только с номерами, нет обложки. Исходные файлы не меняются, ничего не перезаписывается.
- **Названия глав без пересборки.** `save_tags` теперь записывает в копию готовой M4B и новые названия глав. Звук копируется как есть.
- **Обложки рядом.** `find_covers` ищет в Apple Books, ЛитРес и Open Library и возвращает одну картинку с номерами и настоящими размерами. Агенту остаётся назвать номер.

Исправлено:

- **Чужая книга вместо издания.** Audible мог предложить другую книгу той же длительности. Теперь сравнивается и название, в приложении тоже.
- `save_tags` отказывал на книгах, склеенных из нескольких M4B.
- «(Narrated by …)» больше не попадает в название из Audible.
- На Mac названия из имён файлов с буквами вроде «ё» и «й» теперь находятся в каталогах.

Из Beta 4, на сервере MCP, чтобы агенты меньше делали вручную и тратили гораздо меньше токенов:

- **Короткие ответы.** Полные списки глав и файлов и длинные описания приходят, только если агент просит их через `include`. Книга из 76 глав от открытия до новых данных занимает около 3 000 символов вместо 50 000.
- **Применение по имени.** `update_book` с параметром `apply` сам берёт поля, обложку и названия глав, которые нашёл `find_metadata`. Агенту не нужно пересылать их обратно.
- **Несколько глав в одном файле** сохраняют все названия, например «74. Ghostblood • 75. In the Top Room».
- **`check_m4b`** одним вызовом проверяет папку готовых книг и сравнивает её с исходниками: длительность, главы, потерянные данные, недостающие книги.
- **Понятный результат поиска.** `find_metadata` сообщает, что ответили Audible, MusicBrainz и ЛитРес.
- **Без опроса.** `build_status` умеет ждать окончания сборки.

Формат ответов `scan_library`, `open_book`, `get_book`, `find_metadata`, `update_book`, `update_ebook` и `save_ebook` изменился. Скрипты, которые их читают, нужно обновить.

Из Beta 3, на вкладке «Электронные книги», в веб-версии и на сервере MCP:

- **HTML в EPUB.** Откройте файл `.html`, `.htm` или `.xhtml` и сохраните его как EPUB. Оглавление собирается из заголовков, а название, автор, язык и описание берутся со страницы.
- **Файлы с Archive of Our Own.** Автор, серия, фэндомы, отношения, теги, описание, язык и дата попадают в данные книги, а каждая глава – в оглавление.
- Картинки сохраняются, если они внутри самого HTML. Картинки из отдельных файлов и из интернета не загружаются. Шрифты, цвета и разметка страницы остаются за читалкой.
- При конвертации папки файлы HTML пропускаются: в сохранённом сайте их сотни. Выбирайте такие файлы напрямую.

Из Beta 2, на сервере MCP, для агентов, которые приводят в порядок библиотеку аудиокниг:

- **Больше данных в M4B.** `update_book` записывает ещё серию и номер, описание, издательство, дату, язык, ISBN, ASIN и авторские права.
- **Новые теги без сборки.** `save_tags` сохраняет копию готовой M4B с новой обложкой, названием, автором, чтецом и остальными данными. Звук и главы копируются как есть, затем копия проверяется. Исходный файл не меняется, существующие файлы не заменяются.
- **ЛитРес для русских аудиокниг.** `find_metadata` находит издание той же длительности и предлагает автора, чтеца, серию, ISBN, описание и обложку. Названия глав берутся из оглавления электронной книги. Они предлагаются, только если длина глав в тексте и в записи согласуется или совпадает число глав.
- **Обложки из Audible и ЛитРес.** `find_metadata` даёт `cover_url` для `update_book`.

В приложении и в сервере MCP:

- **Данные не теряются.** При сборке из M4B, где есть серия, ISBN, издательство или ASIN, они сохраняются. Раньше пропадали.

Из первой беты: на Mac аудиокниги можно сохранять на диски exFAT.

В окне приложения новые данные аудиокниг пока не показываются.
