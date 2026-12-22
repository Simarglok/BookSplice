## BookSplice 0.5.0 Beta 13

[Open the beta web app](https://simarglok.github.io/BookSplice/beta/) · [Stable web app](https://simarglok.github.io/BookSplice/) · [Stable desktop release](https://github.com/Simarglok/BookSplice/releases/latest)

- **More and larger covers.** **Find cover** now also searches Apple Books, and LitRes for Russian books (desktop only), with pictures up to 2000 pixels. Your search text is sent to these services.
- Open Library covers are now taken in their original size. Before, BookSplice loaded copies limited to 500 pixels. This also applies to the cover in **Find details** and to covers chosen through MCP. The small copy appears first and is replaced when the original arrives.

Also in the 0.5.0 betas:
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

**Больше обложек, и они крупнее.** **«Найти обложку»** теперь ищет и в Apple Books, а для русских книг ещё в ЛитРес (только в приложении для компьютера); размер до 2000 пикселей. Текст поиска отправляется в эти сервисы.

Обложки Open Library теперь загружаются в исходном размере. Раньше BookSplice брал копии не больше 500 пикселей. Это касается и обложки в **«Найти данные»**, и обложек, выбранных через MCP. Сначала появляется маленькая копия, затем её заменяет оригинал.

Из прошлых бет 0.5.0:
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
