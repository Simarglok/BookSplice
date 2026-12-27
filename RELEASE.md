## BookSplice 0.5.1

**[Open BookSplice in your browser](https://simarglok.github.io/BookSplice/)** · [По-русски](#по-русски)

Download the ZIP for your computer below: macOS on Apple Silicon or Windows x64. Compare it with SHA256.txt before opening. If you have 0.5.0 or a beta, use the **Update** button in the app.

### What's new since 0.5.0

**Ebooks**, in the desktop app, the web app and the MCP server:

- **HTML to EPUB.** Open an `.html`, `.htm` or `.xhtml` file and save it as an EPUB. Contents are made from the headings, and the title, author, language and description are taken from the page. Pictures are kept only when they are inside the HTML file.
- **Downloads from the Archive of Our Own.** Author, series, fandoms, relationships, tags, summary, language and date go into the book's details, and each chapter is in the contents.
- Converting a folder skips HTML files, because a saved site can have hundreds. Choose such files directly.

**Audiobooks**, in the desktop app and the MCP server:

- **exFAT disks on a Mac.** Audiobooks can now be saved there. In 0.5.0 the book was built, but saving it failed with “Operation not supported (os error 45)”.
- **Details are kept.** Building from an M4B that has a series, ISBN, publisher or ASIN no longer loses them.
- **The right book from Audible.** The search could offer another book with the same length. The title is now compared too, and “(Narrated by …)” is no longer part of it.
- On a Mac, titles taken from file names with letters like “ё” or “й” are now found in catalogs.

**MCP server**, for agents that sort out an audiobook library. See [MCP.md](https://github.com/Simarglok/BookSplice/blob/v0.5.1/MCP.md).

- **A whole library in one call.** `process_library` looks up every book in a folder and saves the certain ones as new M4B files in another folder. Books with a doubt are left for the agent, with the reasons.
- **New tags without a new build.** `save_tags` saves a copy of a finished M4B with a new cover, chapter titles, credits and details. The audio is copied as it is.
- **More details in an M4B:** series and number, description, publisher, date, language, ISBN, ASIN and copyright.
- **LitRes for Russian audiobooks:** credits, series, ISBN, description, cover and, when they fit the recording, chapter titles.
- **Covers side by side.** `find_covers` returns one numbered picture with the real sizes.
- **Check of finished books.** `check_m4b` checks a whole folder and compares it with the sources: length, chapters, lost details, missing books.
- **Far fewer tokens.** Answers are short, long lists come only on request, and `apply` takes the found values by name. A book with 76 chapters needs about 3,000 characters instead of about 50,000.
- **Changed answers.** `scan_library`, `open_book`, `get_book`, `find_metadata`, `update_book`, `update_ebook` and `save_ebook` answer in a new shape. Scripts that read them need an update.

Source files are not changed, and the MCP server never replaces existing files.

### Known limits

- The app window does not show the new audiobook details yet. They are kept in the file and can be changed through MCP.
- Finder's preview on a Mac lists chapters as “Chapter 1”, “Chapter 2” even when they have titles. The titles are in the file.
- The macOS app is ad hoc signed and not notarized. The Windows build has no publisher signature.
- All tests pass on Windows, but the window and the updater have not been tried by hand on real Windows. Please report problems in Issues.

## По-русски

**[Открыть BookSplice в браузере](https://simarglok.github.io/BookSplice/)**

Скачайте ниже архив для своего компьютера: macOS на Apple Silicon или Windows x64, и сверьте его с SHA256.txt. Если стоит 0.5.0 или бета, обновитесь кнопкой **«Обновить»** в приложении.

### Что нового после 0.5.0

**Электронные книги**, в приложении, в веб-версии и на сервере MCP:

- **HTML в EPUB.** Откройте файл `.html`, `.htm` или `.xhtml` и сохраните его как EPUB. Оглавление собирается из заголовков, а название, автор, язык и описание берутся со страницы. Картинки сохраняются, только если они внутри самого HTML.
- **Файлы с Archive of Our Own.** Автор, серия, фэндомы, отношения, теги, описание, язык и дата попадают в данные книги, а каждая глава – в оглавление.
- При конвертации папки файлы HTML пропускаются: в сохранённом сайте их могут быть сотни. Выбирайте такие файлы напрямую.

**Аудиокниги**, в приложении и на сервере MCP:

- **Диски exFAT на Mac.** Теперь аудиокниги можно сохранять и на них. В 0.5.0 книга собиралась, но сохранить её не удавалось: «Operation not supported (os error 45)».
- **Данные не теряются.** При сборке из M4B, где есть серия, ISBN, издательство или ASIN, они сохраняются.
- **Правильная книга с Audible.** Поиск мог предложить другую книгу той же длительности. Теперь сравнивается и название, а «(Narrated by …)» в него больше не попадает.
- На Mac названия из имён файлов с буквами вроде «ё» и «й» теперь находятся в каталогах.

**Сервер MCP**, для агентов, которые приводят в порядок библиотеку аудиокниг. Подробнее в [MCP.md](https://github.com/Simarglok/BookSplice/blob/v0.5.1/MCP.md).

- **Целая библиотека одним вызовом.** `process_library` ищет каждую книгу из папки и сохраняет надёжно найденные как новые M4B в другую папку. Сомнительные книги остаются агенту, с причинами.
- **Новые теги без сборки.** `save_tags` сохраняет копию готовой M4B с новой обложкой, названиями глав, автором, чтецом и остальными данными. Звук копируется как есть.
- **Больше данных в M4B:** серия и номер, описание, издательство, дата, язык, ISBN, ASIN и авторские права.
- **ЛитРес для русских аудиокниг:** автор, чтец, серия, ISBN, описание, обложка и названия глав, если они подходят к записи.
- **Обложки рядом.** `find_covers` возвращает одну картинку с номерами и настоящими размерами.
- **Проверка готовых книг.** `check_m4b` проверяет целую папку и сравнивает её с исходниками: длительность, главы, потерянные данные, недостающие книги.
- **Гораздо меньше токенов.** Ответы короткие, длинные списки приходят только по запросу, а `apply` берёт найденные данные по имени. Книга из 76 глав занимает около 3 000 символов вместо 50 000.
- **Ответы изменились.** У `scan_library`, `open_book`, `get_book`, `find_metadata`, `update_book`, `update_ebook` и `save_ebook` новый формат ответа. Скрипты, которые их читают, нужно обновить.

Исходные файлы не меняются, а сервер MCP никогда не заменяет существующие.

### Известные ограничения

- В окне приложения новые данные аудиокниг пока не показываются. В файле они сохраняются, изменить их можно через MCP.
- Просмотр в Finder на Mac показывает главы как «Chapter 1», «Chapter 2», даже если у них есть названия. Сами названия в файле есть.
- Приложение для macOS подписано локально и не нотаризовано. У сборки для Windows нет подписи издателя.
- Все тесты на Windows проходят, но окно и обновление никто не проверял вручную на настоящей Windows. Если что-то не работает, напишите в Issues.
