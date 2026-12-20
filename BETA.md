## BookSplice 0.5.0 Beta 2

[Open the beta web app](https://simarglok.github.io/BookSplice/beta/) · [Stable web app](https://simarglok.github.io/BookSplice/) · [Stable desktop release](https://github.com/Simarglok/BookSplice/releases/latest)

- New **Ebooks** tab in the desktop app and the web app: open an EPUB and edit its title, authors, series and number, language, publisher, date, ISBN, genres, description and cover. Drop an `.epub` on the window, or choose one.
- Saving writes a **new** EPUB (suggested name "Author - Title.epub"); the original file is never changed. Only the changed metadata is rewritten, the rest of the book is copied byte for byte, and the new file is read back and checked before it counts as saved.
- Series are written for both Calibre and EPUB 3 readers. Authors are separated with `&`. The cover keeps its proportions and its format; **Find cover** searches Open Library as for audiobooks.
- The tab also shows the EPUB version, the table of contents, and warnings: an ISBN with a wrong checksum, a small cover, files that were already damaged in the source.
- Books with DRM are refused; BookSplice does not remove protection.
- Desktop: in a narrow window the update button says just **Update**, so the tabs fit.
- Tested on 1,916 EPUB files from a real library: all opened, saved and passed the read-back check; EPUBCheck found no new problems in the saved copies.

### Testing notes

The macOS archive is for Apple Silicon, ad hoc signed and not notarized. Extract the entire Windows x64 archive before running BookSplice.exe. The Windows build is cross-compiled and has not been run on Windows, including the updater. If you have BookSplice Beta 1, use its **Update** button.

## По-русски

[Открыть бета-версию PWA](https://simarglok.github.io/BookSplice/beta/) · [Стабильная PWA](https://simarglok.github.io/BookSplice/)

Новая вкладка **«Электронные книги»** в приложении и в PWA: откройте EPUB и поправьте название, авторов, серию и номер, язык, издательство, дату, ISBN, жанры, аннотацию и обложку. Файл `.epub` можно перетащить в окно или выбрать.

При сохранении создаётся **новый** EPUB (имя по умолчанию «Автор - Название.epub»), исходный файл не меняется. Переписываются только изменённые метаданные, остальное копируется байт в байт, а новый файл читается заново и проверяется.

Серия записывается и для Calibre, и для читалок EPUB 3. Авторов разделяйте знаком `&`. Обложка сохраняет пропорции и формат; **«Найти обложку»** ищет в Open Library, как для аудиокниг.

Вкладка показывает версию EPUB, оглавление и предупреждения: неверная контрольная цифра ISBN, маленькая обложка, файлы, повреждённые ещё в исходнике.

Книги с DRM не открываются: BookSplice не снимает защиту.

Проверено на 1916 EPUB из настоящей библиотеки: все открылись, сохранились и прошли повторную проверку; EPUBCheck не нашёл новых ошибок в сохранённых копиях.

Если стоит BookSplice Beta 1, обновитесь кнопкой **«Обновить»**.
