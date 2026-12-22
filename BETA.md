## BookSplice 0.5.0 Beta 10

[Open the beta web app](https://simarglok.github.io/BookSplice/beta/) · [Stable web app](https://simarglok.github.io/BookSplice/) · [Stable desktop release](https://github.com/Simarglok/BookSplice/releases/latest)

- **Clear messages for protected files.** BookSplice does not remove DRM or passwords; it now says so instead of failing in an unclear way:
  - Audible AAX and AAXC, and M4B or M4P protected by Apple FairPlay: such files are listed as skipped with "(DRM)", and a book made only of them is refused with a clear message. Before, a FairPlay file was taken for ordinary AAC.
  - DOCX and ODT saved with a password: "the document is protected by a password" with a hint to remove it in Word or LibreOffice and save a copy. Before, a password DOCX was "not a book".
  - EPUB with Adobe or Apple DRM and Kindle books with DRM were already refused clearly.
- **Windows:** the Beta 9 Windows build was run under CrossOver (Wine) through the MCP server: every format converted, a protected book refused, nothing overwritten, an M4B with Russian chapter names built by ffmpeg.exe. All tests now also run on real Windows in GitHub Actions on every change. Fixed: audio file paths on Windows showed a `\\?\` prefix.

Also in the 0.5.0 betas:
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

**Понятные сообщения о защищённых файлах.** BookSplice не снимает DRM и пароли и теперь прямо об этом говорит, а не падает с непонятной ошибкой:
- Audible AAX и AAXC, а также M4B и M4P с защитой Apple FairPlay: такие файлы попадают в пропущенные с пометкой «(DRM)», а книга только из них отклоняется с понятным сообщением. Раньше файл с FairPlay принимался за обычный AAC.
- DOCX и ODT, сохранённые с паролем: «документ защищён паролем» и подсказка убрать пароль в Word или LibreOffice и сохранить копию. Раньше DOCX с паролем был «не похож на книгу».
- EPUB с DRM Adobe или Apple и книги Kindle с DRM и раньше отклонялись с понятным сообщением.

**Windows:** Windows-сборку Beta 9 запустили в CrossOver (Wine) через MCP-сервер: все форматы сконвертированы, защищённая книга отклонена, ничего не перезаписано, M4B с русскими названиями глав собран через ffmpeg.exe. Все тесты теперь при каждом изменении проходят и на настоящей Windows в GitHub Actions. Исправлено: пути к аудиофайлам в Windows показывались с префиксом `\\?\`.

Из прошлых бет 0.5.0:
- папку в EPUB, проверка EPUB и обложки из каталогов (Beta 9);
- DOCX, ODT, RTF, TXT, FB3, CBZ и KEPUB → EPUB (Beta 8);
- KFX → EPUB (Beta 7);
- AZW3 и MOBI → EPUB (Beta 6);
- инструменты MCP для электронных книг (Beta 5);
- FB2 → EPUB (Beta 4);
- **«Найти данные»** в каталогах (Beta 3);
- вкладка **«Электронные книги»** для правки данных и обложки EPUB (Beta 2).

Если стоит более ранняя бета 0.5.0, обновитесь кнопкой **«Обновить»**.
