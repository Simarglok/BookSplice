## BookSplice 0.5.0 Beta 14

[Open the beta web app](https://simarglok.github.io/BookSplice/beta/) · [Stable web app](https://simarglok.github.io/BookSplice/) · [Stable desktop release](https://github.com/Simarglok/BookSplice/releases/latest)

- **Edit the table of contents.** Entries are now text fields: rename "1" to "Chapter 1" and save the new EPUB. Only the titles change; the order, levels and links stay. Books that carry two contents, for new and old readers, get the new titles in both.
- **Headings from the text.** If the contents have only numbers but the chapters have full headings, **Use headings from the text** fills them in. It appears only when there is something to fill in, and you can correct or undo the result.
- A contents page inside the text of the book does not change.
- MCP: `update_ebook` sets contents titles, and `open_ebook` shows the headings found.

Also in the 0.5.0 betas:
- more and larger covers from Apple Books, LitRes and Open Library (Beta 13);
- desktop layout fixes for smaller windows (Beta 12);
- a fix for a macOS crash when clicking in an open or save window (Beta 11);
- clear messages for files with DRM or a password, and tests on Windows (Beta 10);
- folder to EPUB, the EPUB check and catalog covers (Beta 9);
- DOCX, ODT, RTF, TXT, FB3, CBZ and KEPUB to EPUB (Beta 8);
- KFX to EPUB (Beta 7);
- AZW3 and MOBI to EPUB (Beta 6);
- MCP ebook tools (Beta 5);
- FB2 to EPUB (Beta 4);
- **Find details** in catalogs (Beta 3);
- the **Ebooks** tab, which edits an EPUB's details and cover (Beta 2).

### Testing notes

The macOS archive is for Apple Silicon, ad hoc signed and not notarized. Extract the entire Windows x64 archive before running BookSplice.exe. The Windows build is cross-compiled; it passes all tests on Windows and was run under CrossOver, but its window and the updater have not been tried on real Windows. If you have an earlier 0.5.0 beta, use its **Update** button.

## По-русски

[Открыть бета-версию PWA](https://simarglok.github.io/BookSplice/beta/) · [Стабильная PWA](https://simarglok.github.io/BookSplice/)

**Правка оглавления.** Пункты оглавления теперь можно менять прямо в списке: исправьте «1» на «Глава 1» и сохраните новый EPUB. Меняются только названия; порядок, уровни и ссылки остаются прежними. Если в книге два оглавления, для новых и старых читалок, названия обновятся в обоих.

**Заголовки из текста.** Если в оглавлении одни номера, а в самих главах есть полные заголовки, их подставит кнопка **«Взять заголовки из текста»**. Она видна, только когда есть что подставить. Результат можно исправить или отменить.

Страница с оглавлением внутри текста книги не меняется.

MCP: `update_ebook` меняет названия в оглавлении, а `open_ebook` показывает найденные заголовки.

Из прошлых бет 0.5.0:
- больше обложек, и они крупнее: Apple Books, ЛитРес и Open Library (Beta 13);
- исправления вёрстки приложения в небольших окнах (Beta 12);
- исправление падения на macOS при клике в окне выбора или сохранения файла (Beta 11);
- понятные сообщения о файлах с DRM или паролем и тесты на Windows (Beta 10);
- папку в EPUB, проверка EPUB и обложки из каталогов (Beta 9);
- DOCX, ODT, RTF, TXT, FB3, CBZ и KEPUB → EPUB (Beta 8);
- KFX → EPUB (Beta 7);
- AZW3 и MOBI → EPUB (Beta 6);
- инструменты MCP для электронных книг (Beta 5);
- FB2 → EPUB (Beta 4);
- **«Найти данные»** в каталогах (Beta 3);
- вкладка **«Электронные книги»** для правки данных и обложки EPUB (Beta 2).

Если стоит более ранняя бета 0.5.0, обновитесь кнопкой **«Обновить»**.
