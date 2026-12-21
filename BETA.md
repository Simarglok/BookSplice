## BookSplice 0.5.0 Beta 3

[Open the beta web app](https://simarglok.github.io/BookSplice/beta/) · [Stable web app](https://simarglok.github.io/BookSplice/) · [Stable desktop release](https://github.com/Simarglok/BookSplice/releases/latest)

- New **Find details** button in the Ebooks tab. It searches by the book's ISBN, or by title and author, and lists the editions it finds. Pick one to see what it would fill in.
- Empty fields and a wrong ISBN are ticked; what you already typed is replaced only if you tick it. **Fill in selected** puts the values in the form, and nothing is saved until you save a new EPUB. **Undo changes** brings back the book's own values.
- Desktop: Open Library for every language, and LitRes for Russian books, with series and number, genres and description. LitRes does not allow web pages to ask it, so the web app searches Open Library only.
- The description comes as plain paragraphs, without catalog notes and links.

Also in the 0.5.0 betas: the **Ebooks** tab (Beta 2) edits an EPUB's title, authors, series, language, publisher, date, ISBN, genres, description and cover and saves a checked **new** file; the original is never changed. Books with DRM are refused.

### Testing notes

The macOS archive is for Apple Silicon, ad hoc signed and not notarized. Extract the entire Windows x64 archive before running BookSplice.exe. The Windows build is cross-compiled and has not been run on Windows, including the updater. If you have an earlier 0.5.0 beta, use its **Update** button.

## По-русски

[Открыть бета-версию PWA](https://simarglok.github.io/BookSplice/beta/) · [Стабильная PWA](https://simarglok.github.io/BookSplice/)

Во вкладке «Электронные книги» появилась кнопка **«Найти данные»**. Она ищет книгу по ISBN или по названию и автору и показывает найденные издания. Выберите издание, и BookSplice покажет, что можно подставить.

Пустые поля и неверный ISBN отмечены сразу. То, что уже вписано, заменяется, только если поставить галочку. **«Подставить выбранное»** заполняет форму, а файл меняется, только когда вы сохраните новый EPUB. **«Отменить правки»** возвращает данные самой книги.

В приложении для компьютера поиск идёт в Open Library, а для русских книг ещё и в ЛитРес: с серией и номером, жанрами и аннотацией. ЛитРес не отвечает веб-страницам, поэтому PWA ищет только в Open Library.

Аннотация приходит обычными абзацами, без служебных пометок каталога и ссылок.

Из Beta 2: вкладка **«Электронные книги»** правит название, авторов, серию, язык, издательство, дату, ISBN, жанры, аннотацию и обложку EPUB и сохраняет проверенный **новый** файл; исходный не меняется. Книги с DRM не открываются.

Если стоит более ранняя бета 0.5.0, обновитесь кнопкой **«Обновить»**.
