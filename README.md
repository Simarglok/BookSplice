# BookSplice

**[Open the web app](https://simarglok.github.io/BookSplice/)** · **[Download for macOS and Windows](https://github.com/Simarglok/BookSplice/releases/latest)** · [По-русски](#booksplice-на-русском) · [Build from source](#build-from-source)

BookSplice turns a folder of audio tracks into a single chaptered M4B audiobook. Drop files or a folder into the window, check the order, title, author, narrator and cover, then choose **Create M4B**. Conversion runs locally. The original files stay in place.

The **Ebooks** tab edits EPUB books: details, cover, series and table of contents. It also converts FB2, FB3, MOBI, AZW3, KFX, DOCX, ODT, RTF, TXT, HTML, CBZ and KEPUB to EPUB, one book or a whole folder.

![BookSplice in English](docs/english.png)

Agents such as Claude Code and Codex can process a whole audiobook or ebook library through the built-in [MCP server](MCP.md): `BookSplice --mcp`.

- BookSplice probes the audio inside each file. Common inputs include MP3, M4A, M4B, FLAC, WAV and Ogg Opus.
- Compatible AAC tracks can be joined without re-encoding. The status bar shows the chosen mode before export. Other inputs are encoded to AAC with lossy compression.
- Existing chapters are kept. Files without chapters get a chapter at their start. The app does not detect silence or remove spoken content.
- Explicit author and narrator credits take priority. Other tags vary by publisher, so review the suggested names before exporting. The output stores the author in artist and album artist, and the narrator in composer.
- After writing the file, BookSplice checks the duration, chapters and credits and decodes the result. The macOS bundle also runs a native AVFoundation check. These checks cannot establish whether a recording contains the entire book.
- **Find details** looks an ebook up in Open Library, Audible or Wikidata, and Russian books in FantLab and LitRes. You choose which fields to take. Books with DRM are not opened.
- A saved EPUB is read back and checked. The desktop app can replace the opened file; the old version goes to the Trash.
- The desktop app shows its version next to the name and checks GitHub Releases at start. When a newer release is out, **Update to …** downloads it, checks it against the release SHA-256 list, replaces the app and restarts it. Nothing is downloaded until you choose to update. `BookSplice --update` does the same from a terminal. BookSplice and BookSplice Beta are separate apps with separate updates: the stable app takes only stable releases, the beta only newer betas.
- The interface follows the system language by default. Russian systems use Russian, all others use English. The language selector remembers your choice. Book metadata stays in its original language.

## Web app

**[Open BookSplice in the browser](https://simarglok.github.io/BookSplice/)**

Choose multiple files or a folder, check the order and credits, and select **Create M4B**. Keep the tab open and the computer awake. Chrome can write to a new file you select. In browsers that use temporary storage, choose **Save M4B** when conversion finishes. Save the book before closing the tab or changing the project.

The app runs on your device. No audio, filenames, cover images or book metadata are sent to GitHub. The initial visit downloads the application from GitHub Pages. Once cached, the same URL works offline. To keep it in the Dock, open it in Safari and use **File → Add to Dock**. In Chrome, use the install action in the address bar when available.

- Use a regular browser window with enough free space. Temporary storage may require room for both the working file and the download. A private window may restrict that storage.
- The web app accepts mono and stereo recordings. Compatible AAC-LC files use packet copying. Other inputs require browser support for decoding the source and encoding AAC via WebCodecs. No server conversion is available.
- The browser checks the written container, sample counts, duration and chapter table. Use the desktop version for full decoding and the additional macOS AVFoundation check. The browser does not resume an interrupted export.

[Build and test the web app](web/README.md) · [Dependency notices](docs/notices.txt)

## Installation

Download the ZIP matching your computer from [Releases](https://github.com/Simarglok/BookSplice/releases). On Apple Silicon, extract the app and move it to Applications. On Windows x64, extract the whole folder and keep the helper programs beside BookSplice.exe. No separate FFmpeg installation is required for these packages.

The macOS build is ad hoc signed and has no Apple notarization. The Windows build has no publisher signature. Your operating system may warn you when opening a downloaded application. Compare the archive's SHA-256 digest with the release checksums before opening it.

## Build from source

Install Git, [Rust stable](https://rustup.rs/) and FFmpeg with ffprobe. The tests use a full FFmpeg installation with the lavfi input, sine filter and libmp3lame encoder to generate temporary samples. The smaller release helpers only need to decode MP3. Use the committed lockfile.

```sh
git clone https://github.com/Simarglok/BookSplice.git
cd BookSplice
cargo test --locked --release
cargo run --locked --release
```

### macOS

Install Xcode Command Line Tools, Python 3 and Homebrew FFmpeg. The packaging script compiles the Swift verifier, creates icons, bundles the media tools found on PATH and signs the result for local use.

```sh
brew install ffmpeg
npm ci --prefix scripts/runtime --ignore-scripts
python3 scripts/mac.py
open dist/BookSplice.app
```

For the release variant, use a clean output directory and build the standalone media tools first. Run these commands from the repository root on Apple Silicon.

```sh
sh scripts/media.sh mac
PATH="$PWD/target/media/mac:$PATH" BOOKSPLICE_OUTPUT=target/package/BookSplice.app python3 scripts/mac.py
```

The desktop plugin catalog is generated from web/plugin and docs using Node.js. Install Node.js before packaging either platform. The macOS script includes the catalog automatically.

Before packaging either target, run `npm ci --prefix scripts/runtime --ignore-scripts`. The local status helper uses the bundled ws library. Run `node --test scripts/runtime/status.test.cjs` to check version detection.

### Windows x64

Install Visual Studio Build Tools with Desktop development with C++ and the Windows SDK. Use the stable MSVC Rust toolchain. With standalone ffmpeg.exe and ffprobe.exe available on PATH, run in PowerShell

```powershell
cargo build --release --locked
New-Item -ItemType Directory -Force dist/BookSplice-Windows
Copy-Item target/release/booksplice.exe dist/BookSplice-Windows/BookSplice.exe
Copy-Item (Get-Command ffmpeg.exe).Source dist/BookSplice-Windows/
Copy-Item (Get-Command ffprobe.exe).Source dist/BookSplice-Windows/
$market = node web/plugin/package.mjs
Copy-Item -Recurse -Force $market dist/BookSplice-Windows/BookSplice-Local
node scripts/runtime/bundle.cjs dist/BookSplice-Windows
```

The release uses a cross-build on macOS with [LLVM-MinGW](https://github.com/mstorsjo/llvm-mingw/releases) UCRT 20261202 on PATH. Install ImageMagick and the Rust target, prepare the icon and run

```sh
rustup target add x86_64-pc-windows-gnullvm
sh scripts/media.sh win
magick icon.png -define icon:auto-resize=256,128,64,48,32,16 target/app.ico
echo '1 ICON "target/app.ico"' > target/icon.rc
x86_64-w64-mingw32-windres target/icon.rc -O coff -o target/icon.o
export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER=x86_64-w64-mingw32-clang
cargo rustc --locked --release --target x86_64-pc-windows-gnullvm -- -C link-arg="$PWD/target/icon.o"
```

Run `node scripts/runtime/bundle.cjs dist/BookSplice-Windows` to add the runtime helper. Place the catalog generated by `node web/plugin/package.mjs` next to BookSplice.exe as `BookSplice-Local`, including its hidden .agents directory. Package the executable from `target/x86_64-pc-windows-gnullvm/release`, the two executables from `target/media/win` and the matching x64 libunwind.dll from LLVM-MinGW. Include the dependency notices. The release media tools are separate FFmpeg 9.0.3 programs built without network protocols. The Windows build uses zlib 1.3.1. The [build script](scripts/media.sh) pins source checksums. Matching source archives are attached to the release.

## BookSplice на русском

**[Открыть BookSplice в браузере](https://simarglok.github.io/BookSplice/)**

Выберите папку или несколько файлов, проверьте автора, чтеца и порядок частей, затем нажмите «Создать M4B». Аудио обрабатывается на устройстве. Оставьте вкладку открытой до завершения. Если появится кнопка «Сохранить M4B», нажмите её перед закрытием страницы. В Safari на Mac приложение можно добавить в Dock через меню «Файл». После первой загрузки доступен офлайн-режим.

Для больших книг используйте обычное окно браузера и оставьте запас места для временного файла. Веб-версия работает с моно и стерео. Для перекодирования браузеру нужна поддержка AAC в WebCodecs. Полная проверка звука через AVFoundation доступна в приложении для Mac.

BookSplice собирает одну аудиокнигу M4B из папки или отдельных записей. На вкладке «Электронные книги» он правит EPUB (данные, обложку, серию и оглавление) и конвертирует в EPUB книги FB2, FB3, MOBI, AZW3, KFX, DOCX, ODT, RTF, TXT, HTML, CBZ и KEPUB. «Найти данные» ищет книгу в Open Library, Audible или Wikidata, а русские книги ещё на FantLab и ЛитРес. Книги с DRM не открываются. В [релизах](https://github.com/Simarglok/BookSplice/releases) выберите архив для macOS на Apple Silicon или Windows x64. Распакуйте его целиком. На Mac перенесите приложение в «Программы». В Windows оставьте вспомогательные файлы рядом с BookSplice.exe.

![Окно BookSplice](docs/russian.png)

Агенты вроде Claude Code и Codex могут оформить целую библиотеку аудиокниг или электронных книг через встроенный [MCP-сервер](MCP.md): `BookSplice --mcp`.


Версия приложения показана рядом с названием. При запуске BookSplice проверяет релизы на GitHub; если вышла новая версия, кнопка «Обновить до …» скачивает её, сверяет с контрольными суммами релиза, заменяет приложение и перезапускает его. Без нажатия ничего не скачивается. Из терминала: `BookSplice --update`. BookSplice и BookSplice Beta – отдельные приложения с отдельными обновлениями: стабильная версия получает только стабильные релизы, бета – только новые беты.

Язык интерфейса выбирается вверху окна. В системном режиме используется русский для русской системы и английский для остальных языков. Выбор сохраняется. Переключение не переводит названия книг и глав.

BookSplice учитывает явные теги автора и чтеца. При импорте MP3 он проверяет исполнителя и исполнителя альбома отдельно. Если данных для определения роли мало, проверьте поля перед сохранением.

## Как собрать книгу

1. Откройте BookSplice.app на Mac или распакуйте Windows ZIP целиком и запустите BookSplice.exe.
2. Нажмите «Добавить…» или большой «+». Выберите папку **одной книги** целиком или выделите только нужные файлы. На Mac используйте ⌘A для всего списка, ⌘ с щелчком для отдельных частей и Shift для диапазона. В Windows используйте Ctrl+A, Ctrl с щелчком и Shift. Двойной щелчок открывает папку для просмотра. Также можно перетащить несколько файлов или папку прямо в окно. Вложенные папки тоже сканируются. Формат аудио определяется по содержимому. Программа выбирает первую аудиодорожку.
3. Проверьте название, автора, чтеца и порядок частей. Нумерация дисков и треков используется при наличии номера трека у всех файлов в добавляемой группе. В остальных случаях действует естественная сортировка по пути. Новые группы добавляются в конец. Стрелки меняют порядок, крестик убирает файл из списка. Щёлкните по обложке для замены или перетащите JPEG либо PNG.
4. Нажмите «Создать M4B…» и выберите новое имя и папку. После проверки можно показать результат в Finder или Проводнике. Для следующей книги нажмите «Новая книга».

Программа сохраняет один M4B за операцию. Существующие аудиофайлы не заменяются. Открытую электронную книгу можно заменить, тогда прежняя версия попадёт в Корзину. Никаких изменений в iCloud, Calibre или архивах за пределами выбранного места сохранения программа не инициирует. Чтение облачных источников может вызвать их загрузку.

## Особенности

- Для одного AAC-файла с одним или двумя каналами используется копирование аудиопотока. Совместимые части AAC-LC в MP4/M4A/M4B также объединяются без перекодирования. Для этого звуковая дорожка должна идти первой, с одинаковыми параметрами декодера, частотой, каналами и поддерживаемой таблицей монтажа. Программа копирует полные пакеты, а границы слышимого звука задаёт в таблице монтажа MP4. Плееры с неполной поддержкой списков монтажа могут воспроизводить стыки иначе. Режим виден внизу окна до экспорта.
- Для несовместимых частей и остальных кодеков применяется единое кодирование AAC с потерями. При обработке MP3 на Mac используется AudioToolbox через FFmpeg с 16-битным входом. Если кодер недоступен, программа повторяет кодирование стандартным AAC-кодером FFmpeg. На Windows используется стандартный кодер. Моно 128 кбит/с, стерео 192 или 256 кбит/с. При необходимости частота приводится к 44,1 кГц, многоканальный звук сводится в стерео.
- Позиции глав для перекодируемых частей вычисляются по фактическому количеству декодированных отсчётов. Существующие названия сохраняются. При отсутствии глав используются границы файлов. Повторный маркер короче 25 мс на стыке с одноимённой следующей главой пропускается. Поиска тишины и обрезки звука нет.
- Поддерживается одна обложка. Для автора используется тег artist, для чтеца — composer. Сохраняются доступные язык, дата, описание и ряд других полей. Защищённые DRM-файлы не поддерживаются.
- Нужен запас места примерно под две копии результата при перекодировании. Временные файлы очищаются при штатном завершении и отмене.
- Готовый файл проходит сверку длительности, глав и метаданных и полный проход декодирования. В пакете Mac дополнительный проверяющий модуль AVFoundation на Swift и FFmpeg декодируют результат параллельно. При импорте одновременно читаются метаданные до шести файлов. Проверки не определяют литературную полноту книги.


Инструкции по сборке из исходников для обеих платформ приведены [выше](#build-from-source). [Результаты ранних тестов производительности](BENCHMARKS.md).
