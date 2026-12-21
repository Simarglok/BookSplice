## BookSplice 0.5.0 Beta 8

[Open the beta web app](https://simarglok.github.io/BookSplice/beta/) · [Stable web app](https://simarglok.github.io/BookSplice/) · [Stable desktop release](https://github.com/Simarglok/BookSplice/releases/latest)

- **More formats to EPUB** in the Ebooks tab (desktop and web) and in the MCP server: Word (DOCX), OpenDocument (ODT), RTF, plain text (TXT), FB3 from LitRes, CBZ comics and Kobo KEPUB. Open or drop the file. BookSplice converts it to EPUB 3 on your device and fills the form from the book. Then you save a new EPUB. The original file is not changed.
- **DOCX and ODT:** headings become chapters and the table of contents (from heading styles, the document's own contents field, or a printed contents list). Bold, italic, links, lists, tables, pictures, footnotes and endnotes are kept. Details come from the document properties: title, authors, language, description, keywords.
- **RTF:** formatting, headings, links, footnotes, pictures and tables; details from the document info. Russian RTF in any of the usual encodings.
- **TXT:** the encoding is detected (UTF-8, UTF-16, Windows-1251, KOI8-R, DOS 866). Hard-wrapped lines are joined into paragraphs, chapters are found ("Глава 1", "Chapter One", "Часть первая", Roman numerals and others), "* * *" becomes a scene break, and simple Markdown works. Title and author come from the first lines or the file name ("Author - Title.txt").
- **FB3:** converted like FB2, with notes, poems, tables, series, genres, ISBN and cover.
- **CBZ:** one page per picture in name order, the first picture is the cover, details from ComicInfo.xml when present.
- **KEPUB** files are EPUBs and open as they are.
- TXT, RTF, DOCX and ODT are not included in the MCP library scan, since most such files in a folder are not books; open_ebook opens them one by one.
- Tested on 7 real books (5 Russian, 2 English) saved by Calibre as DOCX, RTF and TXT, by macOS TextEdit as ODT and RTF, and in other encodings and line wrappings: 100 files in all.
  - All converted in under a second each, also in the web app (a 10 MB RTF in about half a second).
  - The text matches the original EPUB: DOCX 100%, ODT, RTF and TXT 99.8–100%. What is missing was already missing in the exported files.
  - The DOCX table of contents matches the original book on all 7.
  - Every page was checked as strict XML.
- FB3 was checked with test files built from LitRes' published FB3 schema; no real FB3 book was available.

Also in the 0.5.0 betas:
- KFX to EPUB (Beta 7);
- AZW3 and MOBI to EPUB (Beta 6);
- MCP ebook tools (Beta 5);
- FB2 to EPUB (Beta 4);
- **Find details** in catalogs (Beta 3);
- the **Ebooks** tab, which edits an EPUB's details and cover (Beta 2).

### Testing notes

The macOS archive is for Apple Silicon, ad hoc signed and not notarized. Extract the entire Windows x64 archive before running BookSplice.exe. The Windows build is cross-compiled and has not been run on Windows, including the updater. If you have an earlier 0.5.0 beta, use its **Update** button.

## По-русски

[Открыть бета-версию PWA](https://simarglok.github.io/BookSplice/beta/) · [Стабильная PWA](https://simarglok.github.io/BookSplice/)

**Больше форматов → EPUB** во вкладке «Электронные книги» (приложение и PWA) и в MCP-сервере: Word (DOCX), OpenDocument (ODT), RTF, обычный текст (TXT), FB3 от ЛитРес, комиксы CBZ и KEPUB от Kobo. Откройте или перетащите файл. BookSplice сконвертирует его в EPUB 3 прямо на устройстве и заполнит форму из данных книги. Затем вы сохраните новый EPUB. Исходный файл не меняется.

**DOCX и ODT:** заголовки становятся главами и оглавлением (по стилям заголовков, по полю оглавления документа или по напечатанному содержанию). Сохраняются жирный и курсив, ссылки, списки, таблицы, картинки и сноски. Данные книги берутся из свойств документа: название, авторы, язык, аннотация, ключевые слова.

**RTF:** оформление, заголовки, ссылки, сноски, картинки и таблицы; данные из сведений о документе. Русские RTF в любой из обычных кодировок.

**TXT:** кодировка определяется сама (UTF-8, UTF-16, Windows-1251, KOI8-R, DOS 866). Строки, разбитые переносами, склеиваются в абзацы, главы находятся сами («Глава 1», «Chapter One», «Часть первая», римские цифры и другие), «* * *» становится разрывом сцены, простой Markdown тоже работает. Название и автор берутся из первых строк или из имени файла («Автор - Название.txt»).

**FB3:** конвертируется как FB2, со сносками, стихами, таблицами, серией, жанрами, ISBN и обложкой.

**CBZ:** по странице на картинку в порядке имён, первая картинка — обложка; данные из ComicInfo.xml, если он есть.

**KEPUB** — это EPUB, такие файлы открываются как есть.

TXT, RTF, DOCX и ODT не входят в сканирование библиотеки через MCP: большинство таких файлов в папке — не книги. open_ebook открывает их по одному.

Проверено на 7 настоящих книгах (5 русских, 2 английских), сохранённых Calibre в DOCX, RTF и TXT, программой TextEdit в ODT и RTF, а также в других кодировках и с переносами строк: всего 100 файлов.
- Каждый сконвертировался меньше чем за секунду, в том числе в PWA (RTF на 10 МБ — примерно за полсекунды).
- Текст совпадает с исходным EPUB: DOCX на 100%, ODT, RTF и TXT на 99,8–100%. Недостающее отсутствовало уже в экспортированных файлах.
- Оглавление DOCX совпадает с исходной книгой во всех 7.
- Каждая страница проверена как строгий XML.

FB3 проверен на тестовых файлах, собранных по опубликованной схеме FB3 от ЛитРес; настоящей книги FB3 не нашлось.

Из прошлых бет 0.5.0:
- KFX → EPUB (Beta 7);
- AZW3 и MOBI → EPUB (Beta 6);
- инструменты MCP для электронных книг (Beta 5);
- FB2 → EPUB (Beta 4);
- **«Найти данные»** в каталогах (Beta 3);
- вкладка **«Электронные книги»** для правки данных и обложки EPUB (Beta 2).

Если стоит более ранняя бета 0.5.0, обновитесь кнопкой **«Обновить»**.
