## BookSplice 0.5.0 Beta 9

[Open the beta web app](https://simarglok.github.io/BookSplice/beta/) · [Stable web app](https://simarglok.github.io/BookSplice/) · [Stable desktop release](https://github.com/Simarglok/BookSplice/releases/latest)

- **Folder to EPUB** in the Ebooks tab: choose a folder (or drop one, or drop several books) and every book in it that is not an EPUB is converted: FB2, Kindle, DOCX, RTF, TXT and the other formats. Subfolders are included. Each EPUB goes next to its book or into a folder you choose, with the same subfolders. Source files are not changed and existing files are never overwritten: a book whose EPUB is already there is skipped, so you can run it again on the same folder. At the end you get a report: what was converted, what failed and why (DRM, damaged file), and what the check found. Copy it or save it as a text file. Short text files like Readme.txt inside folders are not taken for books.
  - The web app converts several chosen or dropped books (or a folder in desktop browsers) and saves the EPUBs with the report in one ZIP.
  - The MCP server has a new tool, `convert_ebooks`.
  - Tested on the Kindle backup and the Calibre library (read only, EPUBs written to another folder): 297 books in 20 seconds; 293 converted, and 4 dictionaries were refused because of DRM. A second run skipped all 293.
- **EPUB check** before saving. Every opened or converted book is checked for:
  - XML errors that can stop a reader from opening a page;
  - files the book lists but does not contain;
  - links to missing files or anchors;
  - no table of contents;
  - no cover.
  Problems are shown under the book's details, in the batch report and in MCP warnings. Checked on 703 real books: all converted AZW3, FB2 and KFX books were clean, and the problems found in 8 store EPUBs were real.
- **Covers in Find details:** the catalog's cover is offered next to the other fields, with its size and the size of the book's cover. It is ticked when the book has no cover or a small one (under 600 pixels) and the catalog's is larger. LitRes covers come in up to 1500 pixels; Open Library's are smaller. The web app uses Open Library covers. In MCP, `find_ebook_details` returns a `cover_url` that `update_ebook` accepts.
- Fixed: the "Drop a book here" line no longer runs out of the card in a narrow window.

Also in the 0.5.0 betas:
- DOCX, ODT, RTF, TXT, FB3, CBZ and KEPUB to EPUB (Beta 8);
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

**Папку в EPUB** во вкладке «Электронные книги»: выберите папку (или перетащите её, или перетащите несколько книг), и все книги в ней, кроме EPUB, сконвертируются: FB2, Kindle, DOCX, RTF, TXT и другие форматы. Вложенные папки тоже. Каждый EPUB сохраняется рядом со своей книгой или в выбранную папку с той же структурой подпапок. Исходные файлы не меняются, существующие файлы не перезаписываются: если EPUB уже есть, книга пропускается, так что папку можно обработать ещё раз. В конце показывается отчёт: что сконвертировано, что не удалось и почему (DRM, повреждённый файл), что нашла проверка. Его можно скопировать или сохранить в текстовый файл. Короткие текстовые файлы вроде Readme.txt внутри папок за книги не считаются.
- PWA конвертирует несколько выбранных или перетащенных книг (а в браузерах на компьютере и папку) и сохраняет EPUB вместе с отчётом в один ZIP.
- В MCP-сервере новый инструмент `convert_ebooks`.
- Проверено на бэкапе Kindle и библиотеке Calibre (только чтение, EPUB записывались в другую папку): 297 книг за 20 секунд; 293 сконвертированы, 4 словаря отклонены из-за DRM. Повторный запуск пропустил все 293.

**Проверка EPUB** перед сохранением. Каждая открытая или сконвертированная книга проверяется:
- ошибки XML, из-за которых читалка может не открыть страницу;
- файлы, которые книга перечисляет, но которых в ней нет;
- ссылки на отсутствующие файлы и якоря;
- нет оглавления;
- нет обложки.

Замечания показываются под данными книги, в отчёте пакетной конвертации и в предупреждениях MCP. Проверено на 703 настоящих книгах: все сконвертированные AZW3, FB2 и KFX чистые, а замечания в 8 магазинных EPUB настоящие.

**Обложки в «Найти данные»:** обложка из каталога предлагается вместе с остальными полями, с её размером и размером обложки книги. Галочка стоит, если у книги нет обложки или она маленькая (меньше 600 пикселей), а в каталоге больше. Обложки ЛитРес — до 1500 пикселей, у Open Library меньше. PWA берёт обложки Open Library. В MCP `find_ebook_details` возвращает `cover_url`, который принимает `update_ebook`.

Исправлено: строка «Перетащите книгу сюда» больше не вылезает за карточку в узком окне.

Из прошлых бет 0.5.0:
- DOCX, ODT, RTF, TXT, FB3, CBZ и KEPUB → EPUB (Beta 8);
- KFX → EPUB (Beta 7);
- AZW3 и MOBI → EPUB (Beta 6);
- инструменты MCP для электронных книг (Beta 5);
- FB2 → EPUB (Beta 4);
- **«Найти данные»** в каталогах (Beta 3);
- вкладка **«Электронные книги»** для правки данных и обложки EPUB (Beta 2).

Если стоит более ранняя бета 0.5.0, обновитесь кнопкой **«Обновить»**.
