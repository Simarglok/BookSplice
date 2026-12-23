## BookSplice 0.5.0 Beta 20

[Open the beta web app](https://simarglok.github.io/BookSplice/beta/) · [Stable web app](https://simarglok.github.io/BookSplice/) · [Stable desktop release](https://github.com/Simarglok/BookSplice/releases/latest)

- **The web app opens without jumps.** The text, language and last used tab are in place from the first paint, so the page no longer shifts while it loads. It also appears sooner on phones.
- **Easier to tap.** On phones and tablets, buttons, fields, ticks and links in the web app are at least 44 px high.
- **Screen readers.** Buttons, fields, lists and tabs in the desktop app now have names for VoiceOver on macOS and Narrator on Windows. The names were checked by automatic tests and in the macOS accessibility tree, not by ear and not with Narrator. Please report anything that is silent or read wrongly.

Also in the 0.5.0 betas:
- replacing the original ebook, with the old file moved to the Trash (Beta 19);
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

**PWA открывается без скачков.** Тексты, язык и последняя вкладка на месте с первой отрисовки, поэтому страница больше не сдвигается при загрузке. На телефонах она и появляется быстрее.

**Легче попасть пальцем.** На телефонах и планшетах кнопки, поля, галочки и ссылки в PWA не ниже 44 px.

**Экранный диктор.** Кнопки, поля, списки и вкладки приложения для компьютера получили имена для VoiceOver на macOS и Экранного диктора Windows. Имена проверены автоматическими тестами и по дереву доступности macOS, но не на слух и не с диктором Windows. Сообщите, если что-то молчит или читается неверно.

Из прошлых бет 0.5.0:
- замена исходной книги, прежний файл попадает в Корзину (Beta 19);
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
