## BookSplice 0.5.0 Beta 15

[Open the beta web app](https://simarglok.github.io/BookSplice/beta/) · [Stable web app](https://simarglok.github.io/BookSplice/) · [Stable desktop release](https://github.com/Simarglok/BookSplice/releases/latest)

- **A poor table of contents is improved when you open the book.** If the entries are only numbers or file names, BookSplice takes the headings from the chapters. Numbers that have no heading become "Chapter 1", "Chapter 2" in the language of the book.
- Nothing is saved until you save a new EPUB. A note above the contents shows what changed, and **Restore from the file** brings the old titles back. You can also edit any title.
- **Chapter names from Audible** (desktop and MCP). When the contents only number the chapters, **Find details** also looks for the audiobook in English, German, French, Spanish or Italian. The names are added only if both have the same last chapter number. The title and author are sent to Audible, and the audiobook's ID to audnex.us. Opening a book sends nothing.

Also in the 0.5.0 betas:
- editing the table of contents (Beta 14);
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

**Бедное оглавление исправляется при открытии книги.** Если в нём только номера или имена файлов, BookSplice берёт заголовки из самих глав. Номера, для которых заголовка нет, становятся «Глава 1», «Глава 2» на языке книги.

Ничего не записывается, пока вы не сохраните новый EPUB. Над оглавлением написано, что изменилось, а **«Вернуть как в файле»** возвращает прежние названия. Любое название можно исправить вручную.

**Названия глав с Audible** (приложение для компьютера и MCP). Если в оглавлении одни номера, **«Найти данные»** ищет и аудиокнигу на английском, немецком, французском, испанском или итальянском. Названия добавляются, только если номер последней главы совпадает. Название и автор отправляются в Audible, а номер аудиокниги в audnex.us. При открытии книги ничего не отправляется.

Из прошлых бет 0.5.0:
- правка оглавления (Beta 14);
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
