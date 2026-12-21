## BookSplice 0.5.0 Beta 5

[Open the beta web app](https://simarglok.github.io/BookSplice/beta/) · [Stable web app](https://simarglok.github.io/BookSplice/) · [Stable desktop release](https://github.com/Simarglok/BookSplice/releases/latest)

- **Ebook tools in the MCP server.** An AI agent such as Claude Code, Codex or Claude Desktop can now tidy an ebook library with BookSplice, as it already could with audiobooks. Ask it, for example: *“Scan ~/Books for ebooks without a cover or author, find the details and save fixed copies into ~/Books/Fixed. Show me the changes first.”*
- New tools:
  - `scan_ebooks` lists EPUB and FB2 books in a folder tree with their problems: no title, no author, invalid ISBN, no cover, not EPUB.
  - `open_ebook` and `get_ebook` read a book; an FB2 is converted to EPUB in memory.
  - `find_ebook_details` looks it up in Open Library and, for Russian books, LitRes.
  - `update_ebook` sets the details and cover; every value is checked before anything changes.
  - `save_ebook` writes a new, verified EPUB.
  - `close_ebook` forgets the book.
- Source books are only read. `save_ebook` never overwrites a file, including the source. `find_ebook_details` sends only the title, author and ISBN. See [MCP.md](https://github.com/Simarglok/BookSplice/blob/main/MCP.md) for setup.
- Tested on a real library of 1921 books (1915 EPUB, 6 FB2): read in 36 seconds with no errors. A real FB2 was opened, looked up in LitRes, edited and saved as a verified EPUB.
- FB2: the template text “Введите сюда краткую аннотацию” is no longer taken as the description.

Also in the 0.5.0 betas: **FB2 to EPUB** (Beta 4), **Find details** in catalogs (Beta 3) and the **Ebooks** tab that edits an EPUB's details and cover (Beta 2). Books with DRM are refused.

### Testing notes

The macOS archive is for Apple Silicon, ad hoc signed and not notarized. Extract the entire Windows x64 archive before running BookSplice.exe. The Windows build is cross-compiled and has not been run on Windows, including the updater. If you have an earlier 0.5.0 beta, use its **Update** button.

## По-русски

[Открыть бета-версию PWA](https://simarglok.github.io/BookSplice/beta/) · [Стабильная PWA](https://simarglok.github.io/BookSplice/)

**Электронные книги в MCP-сервере.** Теперь ИИ-агент (Claude Code, Codex, Claude Desktop) может через BookSplice навести порядок в библиотеке электронных книг, как уже умел с аудиокнигами. Например: *«Найди в ~/Books книги без обложки или автора, найди данные и сохрани исправленные копии в ~/Books/Fixed. Сначала покажи изменения»*.

Новые инструменты:
- `scan_ebooks` находит книги EPUB и FB2 в папках и перечисляет их проблемы: нет названия, нет автора, неверный ISBN, нет обложки, не EPUB.
- `open_ebook` и `get_ebook` читают книгу; FB2 конвертируется в EPUB в памяти.
- `find_ebook_details` ищет её в Open Library, а русские книги ещё и в ЛитРес.
- `update_ebook` меняет данные и обложку; все значения проверяются до изменения.
- `save_ebook` пишет новый проверенный EPUB.
- `close_ebook` закрывает книгу.

Исходные книги только читаются. `save_ebook` никогда не перезаписывает файлы, в том числе исходный. `find_ebook_details` отправляет только название, автора и ISBN. Подключение описано в [MCP.md](https://github.com/Simarglok/BookSplice/blob/main/MCP.md).

Проверено на настоящей библиотеке из 1921 книги (1915 EPUB, 6 FB2): прочитана за 36 секунд без ошибок. Настоящая книга FB2 открыта, найдена в ЛитРес, отредактирована и сохранена как проверенный EPUB.

FB2: шаблонный текст «Введите сюда краткую аннотацию» больше не попадает в аннотацию.

Из прошлых бет 0.5.0: **FB2 → EPUB** (Beta 4), **«Найти данные»** в каталогах (Beta 3) и вкладка **«Электронные книги»** для правки данных и обложки EPUB (Beta 2). Книги с DRM не открываются.

Если стоит более ранняя бета 0.5.0, обновитесь кнопкой **«Обновить»**.
