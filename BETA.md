## BookSplice 0.5.0 Beta 19

[Open the beta web app](https://simarglok.github.io/BookSplice/beta/) · [Stable web app](https://simarglok.github.io/BookSplice/) · [Stable desktop release](https://github.com/Simarglok/BookSplice/releases/latest)

- **Replacing the original ebook.** The desktop app can now save an EPUB over the file you opened. macOS or Windows asks before replacing it. The new book is written and checked first, and the old file goes to the Trash (the Recycle Bin on Windows). If something fails, the old file stays.
- "(BookSplice)" is no longer added to file names, in the desktop app or the web app.
- MCP still never replaces a file.

Also in the 0.5.0 betas:
- ebooks chosen in the **Audiobooks** tab open in the **Ebooks** tab (Beta 18);
- the series and number from Audible and Wikidata (Beta 17);
- details for Russian books from FantLab (Beta 16);
- automatic improvement of a poor table of contents (Beta 15);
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

**Замена исходной книги.** Приложение для компьютера теперь может сохранить EPUB поверх открытого файла. Перед заменой macOS или Windows спросит подтверждение. Сначала записывается и проверяется новая книга, а прежний файл попадает в Корзину. При ошибке прежний файл остаётся на месте.

Пометка «(BookSplice)» больше не добавляется к имени файла ни в приложении, ни в PWA.

MCP по-прежнему никогда не заменяет файлы.

Из прошлых бет 0.5.0:
- электронные книги, выбранные на вкладке аудиокниг, открываются на своей вкладке (Beta 18);
- серия и номер в ней с Audible и Wikidata (Beta 17);
- данные о русских книгах с FantLab (Beta 16);
- автоматическое исправление бедного оглавления (Beta 15);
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
