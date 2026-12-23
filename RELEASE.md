## BookSplice 0.5.0

**[Open BookSplice in your browser](https://simarglok.github.io/BookSplice/)** · [По-русски](#по-русски)

Download the ZIP for your computer below: macOS on Apple Silicon or Windows x64. Compare it with SHA256.txt before opening. If you have 0.4.0 or a beta, use the **Update** button in the app.

### What's new since 0.4.0

**Ebooks.** A new tab next to **Audiobooks**, in the desktop app and in the web app:

- **Edit an EPUB:** title, authors, series and number, language, publisher, date, ISBN, genres, description, cover and table of contents. The saved book is read back and checked.
- **Convert to EPUB:** FB2, FB3, MOBI, AZW3, KFX, DOCX, ODT, RTF, TXT, CBZ and KEPUB, one book or a whole folder. Books with DRM are not opened, and the app says why.
- **Find details:** Open Library for all languages. For Russian books also FantLab, and LitRes in the desktop app. The series comes from Audible in the desktop app and from Wikidata in the web app. You choose which fields to fill in.
- **Table of contents:** bare numbers and file names get the chapter headings from the text. In the desktop app, chapter names can also come from Audible.
- **Check:** the app lists broken links, missing files, a missing cover or contents.
- **Replace the original** (desktop): save over the opened file, and the old version goes to the Trash or the Recycle Bin.

**Also new**

- **MCP:** agents can scan an ebook library, look books up, fix, convert and save them. Existing files are never overwritten. See [MCP.md](https://github.com/Simarglok/BookSplice/blob/v0.5.0/MCP.md).
- **Covers:** more and larger ones, from Apple Books, LitRes and Open Library.
- **DRM:** Audible AAX/AAXC and FairPlay files are named as protected instead of failing with an unclear error.
- **Desktop:** the layout fits small windows. Clicking in an open or save window on macOS no longer crashes the app. Controls have names for screen readers.
- **Web:** the page opens without jumps, and buttons are easier to tap on phones.

Books stay on your device. Searches send only what the catalogs need: the title, author or ISBN.

### Known limits

- The macOS app is ad hoc signed and not notarized. The Windows build has no publisher signature.
- All tests pass on Windows, but the window and the updater have not been tried by hand on real Windows. Screen reader names were not checked by ear. Please report problems in Issues.

## По-русски

**[Открыть BookSplice в браузере](https://simarglok.github.io/BookSplice/)**

Скачайте ниже архив для своего компьютера: macOS на Apple Silicon или Windows x64, и сверьте его с SHA256.txt. Если стоит 0.4.0 или бета, обновитесь кнопкой **«Обновить»** в приложении.

### Что нового после 0.4.0

**Электронные книги.** Новая вкладка рядом с аудиокнигами, в приложении и в веб-версии:

- **Правка EPUB:** название, авторы, серия и номер, язык, издательство, дата, ISBN, жанры, аннотация, обложка и оглавление. Сохранённая книга читается заново и проверяется.
- **Конвертация в EPUB:** FB2, FB3, MOBI, AZW3, KFX, DOCX, ODT, RTF, TXT, CBZ и KEPUB, по одной книге или целой папкой. Книги с DRM не открываются, и приложение объясняет почему.
- **«Найти данные»:** Open Library для всех языков. Для русских книг ещё и FantLab, а в приложении также ЛитРес. Серия берётся с Audible в приложении и из Wikidata в веб-версии. Какие поля подставить, решаете вы.
- **Оглавление:** вместо голых номеров и имён файлов подставляются заголовки глав из текста. В приложении названия глав могут прийти и с Audible.
- **Проверка:** приложение показывает битые ссылки, недостающие файлы, отсутствие обложки или оглавления.
- **Замена исходного файла** (приложение): книгу можно сохранить поверх открытой, прежняя версия попадёт в Корзину.

**Ещё новое**

- **MCP:** агенты могут просмотреть библиотеку электронных книг, найти данные, исправить, сконвертировать и сохранить книги. Существующие файлы не перезаписываются. Подробнее в [MCP.md](https://github.com/Simarglok/BookSplice/blob/v0.5.0/MCP.md).
- **Обложки:** их больше, и они крупнее: Apple Books, ЛитРес и Open Library.
- **DRM:** о файлах Audible AAX/AAXC и FairPlay прямо сказано, что они защищены, вместо непонятной ошибки.
- **Приложение:** вёрстка подходит для небольших окон. Клик в окне выбора или сохранения файла на macOS больше не роняет приложение. У элементов есть имена для экранного диктора.
- **Веб-версия:** страница открывается без скачков, на телефоне легче попасть по кнопкам.

Книги остаются на вашем устройстве. При поиске каталоги получают только название, автора или ISBN.

### Известные ограничения

- Приложение для macOS подписано локально и не нотаризовано. У сборки для Windows нет подписи издателя.
- Все тесты на Windows проходят, но окно и обновление никто не проверял вручную на настоящей Windows. Имена для экранного диктора не проверялись на слух. Если что-то не работает, напишите в Issues.
