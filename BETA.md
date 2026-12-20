## BookSplice 0.4.0 Beta 27

[Open the beta web app](https://simarglok.github.io/BookSplice/beta/) · [Stable web app](https://simarglok.github.io/BookSplice/) · [Stable desktop release](https://github.com/Simarglok/BookSplice/releases/latest)

- Web: **Find metadata** now explains why it can miss a book. Audible does not let web pages search its catalog by title, so without an ASIN in the file tags the web app could only try MusicBrainz. When nothing is found, the window now offers **Find the book on Audible** (a store search for this title and author) and a field for the Audible link or ASIN; pasting it matches Audible chapters by duration. The desktop app and the MCP server search Audible by title themselves. Tested on a 106-track Words of Radiance: all 106 tracks matched.
- Web: when a ChatGPT reply contains an Audible ASIN, its chapters are loaded and matched by duration right away. Before, this needed a press on Use Audible chapters, which is why the search seemed to start working only after a reply.
- MusicBrainz is often busy and answers with an error. BookSplice now retries longer and says "MusicBrainz is busy, search again in a minute" instead of reporting that no edition exists (web, desktop, and `musicbrainz_busy` in the MCP find_metadata result).
- Web: catalog results appear above the Ask ChatGPT step, since the catalogs are the main path.
- **MCP server for agents** (desktop): `BookSplice --mcp` lets Claude Code, Codex, Claude Desktop or another MCP client process a whole audiobook library. Tools scan a folder tree for books (disc folders are merged), open a book, look up the edition in Audible and MusicBrainz, set title, author, narrator, chapter titles and cover, and build verified M4B files in the background. Sources are only read and existing files are never overwritten. Setup and tool list: [MCP.md](https://github.com/Simarglok/BookSplice/blob/v0.4.0-beta.26/MCP.md).
- **Find metadata** (web and desktop) replaces Find metadata with ChatGPT. Opening it searches Audible and MusicBrainz at once and matches chapters by duration. ChatGPT is the fallback: **Ask ChatGPT** opens when the catalogs find nothing, and the desktop app offers it after reviewing catalog results too. The ChatGPT part stays marked Experimental.
- Split part is gone (web and desktop). When ChatGPT's reply is cut off because the request was too long, BookSplice halves the part itself and asks you to send the new, smaller request.
- Desktop: **Listen to chapter openings** shows a progress bar: cutting the openings, then recognising them chapter by chapter. The first run notes that macOS may be downloading the speech model.
- Language menu (web and desktop) shows the language in use, English or Русский, instead of System. Until you pick one it follows the system language.
- Desktop: New book and the language menu have the same height.
- Web: the metadata window opens with one line of caution. How it works and what is sent is under **How it works and what is sent**.
- Web: request options and the request text are folded under **Request settings and text**, so step 1 is just Send to ChatGPT and Copy.
- Progress in plain words (web and desktop): "Done 80 of 106 chapters · renamed: 70 · waiting for your review: 5 · not found by ChatGPT: 6", or "Request not sent yet" before the first request.
- Web: messages appear inside the open step: under the request or reply buttons, and at the top of Review above the suggestions they describe.
- Web: the request step has one main button, **Send to ChatGPT**, next to Copy. Save TXT and Open app only are gone. A request too long for a link is copied and ChatGPT opens, ready for pasting. The page counter is hidden when the whole book fits in one request.
- Cover (web and desktop): the cover area takes the proportions of the image and is square until a cover is set, instead of a wide box with bars.
- Desktop: **New book** looks and reacts like a button and asks before clearing parts, cover, metadata and chapter titles, as the web app does.
- Chapter preview (web and desktop): each book part shows how many chapters were renamed and, under **Chapter titles**, the start time and title of every chapter as it will be written to the M4B. Renamed titles are highlighted; hover to see the previous title.
- Desktop: when every track is done, for example after Find without ChatGPT, applying closes the metadata window and stops a ChatGPT search that never started. Before, the window went back to waiting for ChatGPT.
- Desktop: wrapped text in the review table and the cover gallery is left-aligned. Long reasons no longer spread their letters across the column.
- Desktop: the cover search window now grows to show whole covers instead of a thin strip.
- Desktop: if ChatGPT says BookSplice tools are unavailable, the chat is not running in Codex, for example because the Codex usage limit is reached. The window now says so and points to the exchange without the plugin, which works in any ChatGPT chat.
- Finding metadata with ChatGPT is marked **Experimental**: suggestions can be incomplete or wrong, so check each one before applying.
- Web: the metadata window now shows three steps, Request, Reply and Review, and opens the one you need: the request first, the reply after you copy or open it in ChatGPT, the review once a reply is read. Any step can still be opened by hand. Request remaining, Undo and New request stay at the bottom.
- Web: chapter titles with characters outside basic Latin (Cyrillic, “•”, curly quotes) now show correctly in Apple Books and other AVFoundation players. Earlier web-built M4B files marked chapter text with the wrong encoding, so such titles appeared garbled, for example “,Ä¢” instead of “•”. Rebuild those books to fix them. Desktop-built files were not affected.
- **Find without ChatGPT** (web and desktop): BookSplice looks up the edition itself. It takes the Audible ASIN from the ChatGPT reply or from the file tags (asin, audible_asin, CDEK); the web app can also ask for one. It checks that the Audible runtime matches your book, fills title, author, narrator with publisher and year as evidence, and matches Audible chapters to your tracks by duration. Without an Audible match it tries MusicBrainz audiobook releases by title and matches their tracks by duration. Everything is shown for review; nothing is applied automatically.
- Tables of contents with a different number of entries: BookSplice first skips credits and very short tracks at the start and end of the book and matches one entry per remaining track. If the counts still differ and ChatGPT returned page numbers (contentsPages and contentsEnd), it estimates which chapter each track starts with at an even reading pace: "A … B" when a track holds several chapters, "B (continued)" when a chapter spans several tracks. These are order-only estimates; check them against the audio.
- Desktop, macOS 26 or later, experiment: **Listen to chapter openings** recognises the first 12 seconds of each chapter on the Mac and shows what was heard next to each suggestion, so you can check titles without playing every track. Audio never leaves the computer; Apple may download the speech model once. Russian and English were tested with synthetic speech only.
- Desktop: one ChatGPT chat now covers the whole book. After each part the plugin hands ChatGPT the next part, then follows up on tracks without a title. Parts appear in BookSplice as they arrive and can be reviewed while the search continues. Press Send once per book.
- Desktop: the window shows whether ChatGPT has received the request. If it has not after 20 seconds, BookSplice offers the plugin panel and a manual exchange: copy the request, paste the JSON reply. The manual exchange also works without the plugin.
- Desktop: Diagnostics checks ChatGPT Desktop, Codex CLI, Node.js, the catalog, the installed and running plugin, the app files and the port, with a copyable report. ChatGPT is also found in ~/Applications.
- Plugin 0.2 is a thin relay. Search logic ships inside the app, so app updates no longer need a plugin update. New ChatGPT chats use the updated plugin without restarting ChatGPT. Older plugin processes cannot interfere.
- Audible chapters: when ChatGPT returns the Audible ASIN, **Use Audible chapters** loads the edition's chapter list with durations from api.audnex.us and matches it to your tracks by duration. Opening credits and part headings merge into the neighbouring track. Matched titles count as timed matches, a few tracks that differ by more than 1% stay order-only, and nothing changes if the durations do not fit. Only the ASIN is sent. The desktop app can also find the edition in the Audible catalog by title, author and runtime without an ASIN.
- Book language: the request now carries a language code from the edition tags, or from the script of the title and author. ChatGPT searches in that language first. Russian editions point it to LitRes, Yandex Books, the publisher and the table of contents; other editions to Audible, Spotify, OverDrive and the publisher.
- Desktop: **Check LitRes** for Russian and Ukrainian books compares your tracks with the LitRes file list and reports a matching edition or the nearest one. LitRes does not publish chapter titles.
- Request remaining now asks only for tracks without a suggestion. Suggestions waiting for review are not requested again. Suggestions you leave unselected when applying count as declined and can be requested again.
- Long books: ChatGPT now returns the edition’s table of contents as plain facts, even when it cannot confirm how entries match tracks. When the contents have exactly one entry per track, BookSplice proposes each entry for the track in the same position as an order match for review. Otherwise BookSplice reports the difference and changes nothing.
- Web: a reply made for an earlier request can be used with **Use for this book** after confirmation, for example after starting a new request. Batch and track positions must still match, and every suggestion is shown for review.
- Long books: when chapter titles come from a table of contents, ChatGPT returns one list of titles in track order instead of a row per track. The reply is about half as long and is asked to cover the whole part at once. A list of the wrong length is rejected so titles never shift.
- ChatGPT replies whose note is a list of sentences or longer than usual are accepted. The note is joined and shortened instead of rejecting the whole reply.
- When an audio track list has timings but no titles, ChatGPT is now asked to take titles from the matching edition’s table of contents and align them by order, instead of returning no chapters. Review these order matches before applying.
- Web: Paste from clipboard, and Copy for same chat sends the next part or follow-up to the chat that already has the instructions.
- Request remaining tracks after a reply. BookSplice builds a follow-up with only the tracks that are not yet matched or renamed, keeping their positions in the book. Accepted changes stay applied.
- Split part halves the current request. Use it when a reply is cut off. Truncated replies are never accepted, and replies to the previous layout are rejected.
- A progress line shows done, renamed, already matching, to review, no reply and not requested tracks, with the track numbers that need attention.
- Search up to 256 tracks per request. Long books continue in numbered batches. Web links adapt to the size of shared titles. Select matching tracks within one second or select all eligible changes, then review before applying.
- Ask ChatGPT to validate its reply before sending. Web replies use one JSON code block. BookSplice can restore missing array brackets around a list of suggestions and reports missing track numbers and timing discrepancies by batch.
- Matching fields now appear separately from chapter warnings and import errors. If verified timings are missing, review chapter candidates from a matching table of contents. Order-only suggestions are excluded from matching tracks. No audio boundaries are changed.
- Web 16 and Desktop plugin 0.2 handle smart JSON quotes and a single change object. Invalid suggestions are skipped with an explanation. Request, book revision and batch must match. Review changes before applying.
- Search checks full narrator credits even without a verified chapter list. Update the plugin from the metadata dialog on desktop.
- Browse covers by edition and language in Open Library. Audio editions come first. Check publisher, date and image size before choosing. Images may load from Internet Archive.
- Preview a square cover with a soft background or an adjustable crop, or keep the original. Select Edit to adjust a cover from your device.
- The gallery checks up to 50 editions per work and loads images in groups of eight.
- Review metadata and chapter suggestions side by side. Edit individual values, apply selected changes or undo them.
- The desktop apps include an experimental local BookSplice plugin for ChatGPT Desktop. Load a book, choose **Find metadata with ChatGPT** and install the plugin. Review the draft and press **Send**. If the draft does not open, try **Use plugin panel**. Restart ChatGPT if the previous plugin version remains active.
- Audio processing stays on your device. Cover searches send your search text to Open Library. Audible lookups send only the ASIN to api.audnex.us; Find without ChatGPT also sends the book title to MusicBrainz, and the desktop app sends the title and author to the Audible catalog and, for Check LitRes, to LitRes. Only use the optional ChatGPT workflow with metadata you are comfortable sharing.

### Testing notes

Install the beta PWA separately from the link above. The browser version uses manual metadata exchange. The local plugin requires a compatible ChatGPT Desktop client with Codex and Node.js. Direct draft opening in the live client remains unverified.

The macOS archive is for Apple Silicon, ad-hoc signed and not notarized. Extract the entire Windows x64 archive before running BookSplice.exe. The Windows build is cross-compiled and has not been run on Windows. Check SHA256.txt for package hashes.

## По-русски

[Открыть бета-версию PWA](https://simarglok.github.io/BookSplice/beta/) · [Стабильная PWA](https://simarglok.github.io/BookSplice/)

Веб: «Найти метаданные» теперь объясняет, почему книга может не найтись. Audible не даёт веб-страницам искать в каталоге по названию, поэтому без ASIN в тегах PWA могла проверить только MusicBrainz. Если ничего не нашлось, окно предлагает «Найти книгу на Audible» (поиск в магазине по названию и автору) и поле для ссылки Audible или ASIN; после вставки главы Audible сопоставляются по длительности. Настольное приложение и MCP-сервер ищут в Audible по названию сами. Проверено на Words of Radiance из 106 дорожек: совпали все 106.

Веб: если в ответе ChatGPT есть ASIN Audible, главы загружаются и сопоставляются по длительности сразу. Раньше для этого нужно было нажать «Взять главы Audible» — поэтому казалось, что поиск начинает работать только после ответа.

MusicBrainz часто перегружен и отвечает ошибкой. BookSplice теперь дольше повторяет запрос и пишет «MusicBrainz перегружен, повторите через минуту», а не «издания нет» (веб, компьютер и поле `musicbrainz_busy` в ответе find_metadata у MCP).

Веб: результаты каталогов показываются над шагом «Спросить ChatGPT»: это основной путь.

MCP-сервер для агентов (компьютер): `BookSplice --mcp` позволяет Claude Code, Codex, Claude Desktop или другому MCP-клиенту оформить целую библиотеку аудиокниг. Инструменты находят книги в дереве папок (папки дисков объединяются), открывают книгу, ищут издание в Audible и MusicBrainz, задают название, автора, чтеца, названия глав и обложку и собирают проверенные M4B в фоне. Исходные файлы только читаются, существующие файлы не перезаписываются. Подключение и список инструментов — в [MCP.md](https://github.com/Simarglok/BookSplice/blob/v0.4.0-beta.26/MCP.md).

«Найти метаданные» (веб и компьютер) вместо «Найти метаданные через ChatGPT». При открытии BookSplice сразу ищет издание в Audible и MusicBrainz и сопоставляет главы по длительности. ChatGPT — запасной вариант: «Спросить ChatGPT» раскрывается, если каталоги ничего не нашли, а на компьютере его можно вызвать и после проверки найденного. Часть с ChatGPT по-прежнему помечена как эксперимент.

Кнопки «Разделить часть» больше нет (веб и компьютер). Если ответ ChatGPT оборвался из-за слишком длинного запроса, BookSplice сам делит часть пополам и просит отправить новый, меньший запрос.

Компьютер: у «Послушать начало глав» появилась полоса прогресса: сначала вырезается начало глав, затем они распознаются по одной. При первом запуске показано, что macOS может скачивать модель речи.

Меню языка (веб и компьютер) показывает используемый язык — English или Русский — вместо «Системный». Пока язык не выбран, он берётся из системы.

Компьютер: «Новая книга» и меню языка одной высоты.

Веб: окно метаданных начинается с одной строки-предупреждения. Порядок работы и что отправляется — под «Как это работает и что отправляется».

Веб: настройки и текст запроса свёрнуты в «Настройки и текст запроса», в шаге 1 остаются «Отправить в ChatGPT» и «Скопировать».

Ход работы простыми словами (веб и компьютер): «Готово 80 из 106 глав · переименовано: 70 · ждут вашей проверки: 5 · ChatGPT не нашёл: 6», а до первого запроса — «Запрос ещё не отправлен».

Веб: сообщения показываются внутри открытого шага: под кнопками запроса или ответа и вверху «Проверки», над предложениями, к которым относятся.

Веб: в шаге «Запрос» одна главная кнопка — «Отправить в ChatGPT» — рядом с «Скопировать». «Сохранить TXT» и «Только приложение» убраны. Если запрос слишком длинный для ссылки, он копируется, и открывается ChatGPT — останется вставить. Счётчик частей скрыт, когда вся книга помещается в один запрос.

Обложка (веб и компьютер): область обложки принимает пропорции картинки, а пока обложки нет — квадратная, вместо широкой рамки с полями.

Компьютер: «Новая книга» выглядит и реагирует как кнопка и, как в веб-версии, спрашивает подтверждение перед сбросом частей, обложки, метаданных и названий глав.

Предпросмотр глав (веб и компьютер): у каждой части книги видно, сколько глав переименовано, а в разделе «Названия глав» — время начала и название каждой главы в том виде, в каком они попадут в M4B. Переименованные выделены цветом, при наведении видно прежнее название.

Компьютер: когда все дорожки готовы (например, после «Найти без ChatGPT»), «Применить» закрывает окно метаданных и останавливает так и не начавшийся поиск через ChatGPT. Раньше окно возвращалось к ожиданию ChatGPT.

Компьютер: перенесённый текст в таблице проверки и в галерее обложек выровнен по левому краю. Длинные обоснования больше не растягивают буквы на всю ширину колонки.

Компьютер: окно поиска обложки теперь вырастает и показывает обложки целиком, а не узкой полосой.

Компьютер: если ChatGPT отвечает, что инструменты BookSplice недоступны, чат идёт не в Codex — например, исчерпан лимит Codex. Окно теперь говорит об этом и предлагает обмен без плагина, который работает в любом чате ChatGPT.

Поиск метаданных через ChatGPT помечен как **эксперимент**: предложения могут быть неполными или ошибочными, проверяйте каждое перед применением.

Веб: окно метаданных разбито на три шага — «Запрос», «Ответ» и «Проверка» — и само открывает нужный: сначала запрос, после копирования или открытия в ChatGPT — ответ, после чтения ответа — проверку. Любой шаг можно открыть вручную. «Дозапросить оставшиеся», «Отменить правки» и «Новый запрос» остаются внизу.

Веб: названия глав с символами вне базовой латиницы (кириллица, «•», типографские кавычки) теперь правильно показываются в Apple Books и других плеерах на AVFoundation. Раньше M4B из веб-версии помечал текст глав неверной кодировкой, и такие названия искажались, например «,Ä¢» вместо «•». Пересоберите такие книги. Файлы, собранные на компьютере, не затронуты.

«Найти без ChatGPT» (веб и компьютер): BookSplice сам ищет издание. ASIN Audible берётся из ответа ChatGPT или из тегов файлов (asin, audible_asin, CDEK), веб-версия может его спросить. Приложение проверяет, что длительность издания Audible совпадает с вашей книгой, предлагает название, автора и чтеца с издательством и годом в обосновании и сопоставляет главы Audible с дорожками по длительности. Если Audible не подошёл, ищет аудиокниги в MusicBrainz по названию и сопоставляет их дорожки по длительности. Всё показывается для проверки, само ничего не применяется.

Оглавление с другим числом пунктов: сначала пропускаются титры и очень короткие дорожки в начале и конце книги, и оглавление сопоставляется по одному пункту на оставшуюся дорожку. Если число всё равно не сходится, а ChatGPT вернул номера страниц (contentsPages и contentsEnd), BookSplice оценивает, с какой главы начинается каждая дорожка, при ровном темпе чтения: «A … B», если в дорожке несколько глав, и «B (продолжение)», если глава занимает несколько дорожек. Это оценки «по порядку», сверяйте их со звуком.

Эксперимент на компьютере с macOS 26 и новее: «Послушать начало глав» распознаёт первые 12 секунд каждой главы прямо на Mac и показывает услышанное рядом с предложением, чтобы проверить названия, не прослушивая каждую дорожку. Звук не покидает компьютер; Apple может один раз загрузить речевую модель. Проверено на русской и английской синтетической речи.

На компьютере вся книга обрабатывается в одном чате ChatGPT. После каждой части плагин сам передаёт следующую, затем дозапрашивает дорожки без названий. Части появляются в BookSplice по мере готовности, их можно проверять, пока поиск продолжается. «Отправить» нужно нажать один раз на книгу.

Окно показывает, получил ли ChatGPT запрос. Если через 20 секунд запроса нет, BookSplice предлагает панель плагина и ручной обмен: скопировать запрос и вставить ответ JSON. Ручной обмен работает и без плагина. «Диагностика» проверяет ChatGPT Desktop, Codex CLI, Node.js, каталог, установленный и активный плагин, файлы приложения и порт, отчёт можно скопировать.

Главы Audible: если ChatGPT вернул ASIN издания Audible, кнопка «Взять главы Audible» загружает список глав с длительностями с api.audnex.us и сопоставляет его с вашими дорожками по длительности. Вступительные титры и заголовки частей присоединяются к соседней дорожке. Такие названия считаются совпадениями по времени; несколько дорожек с расхождением больше 1% остаются «по порядку», а если длительности не сходятся, ничего не меняется. Отправляется только ASIN. Десктопное приложение умеет найти издание в каталоге Audible по названию, автору и длительности и без ASIN.

Язык книги: в запрос добавляется код языка из тегов издания, а если его нет — по письменности названия и автора. ChatGPT сначала ищет на этом языке. Для русских изданий он смотрит ЛитРес, Яндекс Книги, издательство и оглавление, для остальных — Audible, Spotify, OverDrive и издательство.

На компьютере кнопка «Сверить с ЛитРес» для русских и украинских книг сравнивает ваши дорожки со списком файлов ЛитРес и сообщает о совпадающем или ближайшем издании. Названий глав ЛитРес не публикует.

«Дозапросить оставшиеся» теперь запрашивает только дорожки без предложений. Предложения, ожидающие проверки, повторно не запрашиваются. Предложения, которые вы не отметили при применении, считаются отклонёнными и их можно запросить снова.

Для длинных книг ChatGPT теперь присылает оглавление издания как есть, даже если не может подтвердить, как пункты соответствуют дорожкам. Если пунктов ровно столько же, сколько дорожек, BookSplice предлагает каждый пункт для дорожки с тем же номером как совпадение по порядку для проверки. Иначе BookSplice сообщает о расхождении и ничего не меняет.

В PWA ответ на прежний запрос (например, после «Новый запрос») можно принять кнопкой «Использовать для этой книги» после подтверждения. Номер части и позиции дорожек по-прежнему проверяются, все предложения показываются для проверки.

Для длинных книг, когда названия глав берутся из оглавления, ChatGPT возвращает один список названий по порядку дорожек вместо отдельной строки на каждую. Ответ вдвое короче, и ChatGPT просят вернуть всю часть за один раз. Список неверной длины отклоняется, поэтому названия не сдвигаются.

Ответ ChatGPT, где комментарий note пришёл списком фраз или оказался длиннее обычного, больше не отклоняется: комментарий склеивается и при необходимости сокращается.

Если у аудиоиздания есть список длительностей без названий, ChatGPT теперь берёт названия из оглавления того же издания и сопоставляет их по порядку, а не возвращает пустой список глав. Такие совпадения нужно проверить перед применением.

Плагин 0.2 только передаёт вызовы, логика поиска находится в приложении. Обновления BookSplice больше не требуют обновлять плагин. Новые чаты ChatGPT используют обновлённый плагин без перезапуска ChatGPT.

В веб-версии появились «Вставить из буфера» и «Для того же чата»: следующая часть или дозапрос отправляются в чат, где уже есть инструкции.

После ответа можно дозапросить оставшиеся дорожки. В новый запрос попадают только дорожки без совпавшего или принятого названия, с прежними номерами в книге. Принятые правки сохраняются.

Кнопка «Разделить часть» делит текущий запрос пополам. Она нужна, если ответ оборвался. Оборванный ответ не принимается, ответы на прежнее деление отклоняются.

Строка прогресса показывает готовые, переименованные, совпавшие, требующие проверки, оставшиеся без ответа и ещё не запрошенные дорожки, а также номера дорожек, которым нужно внимание.

До 256 дорожек за запрос. Для длинных книг доступны следующие части. Веб-версия учитывает размер ссылки. Можно выбрать совпадения с допуском в секунду или все доступные правки. Проверьте выбранное перед применением.

ChatGPT получает инструкцию проверить JSON перед отправкой. Веб-версия запрашивает один блок кода. BookSplice восстанавливает пропущенные скобки массива предложений и показывает пропуски и расхождения времени по каждой части.

Совпадения показаны отдельно от предупреждений и ошибок. Если нет подтверждённых длительностей, можно сверить названия по оглавлению. Такие предложения не входят в выбор совпадений. Границы глав не меняются.

Web 10 и плагин 0.2 распознают типографские кавычки и одиночное предложение вместо массива. Ошибочные строки пропускаются с объяснением. Запрос, версия книги и номер части должны совпадать. Поиск проверяет всех чтецов даже без списка глав. На компьютере обновите плагин в окне поиска метаданных.

В галерее обложек доступны фильтры по формату и языку. Сначала показаны аудиоиздания. Изображения могут загружаться из Internet Archive. Выберите квадрат с размытым фоном, измените положение кадра или сохраните оригинал. Кнопка «Правка» доступна и для своей обложки. Поиск охватывает до 50 изданий произведения.

В бете доступны предпросмотр и выборочное применение метаданных и названий глав. Для установки бета-PWA откройте отдельную ссылку и добавьте приложение на домашний экран.

В десктопной версии откройте книгу и выберите **Найти метаданные через ChatGPT**. Установите локальный плагин, проверьте черновик и нажмите **Отправить**. Если черновик не появился, выберите **Через панель плагина**. При конфликте версий полностью перезапустите ChatGPT. Прямое открытие черновика в самом клиенте ещё требует проверки. В браузере доступен ручной обмен.

Аудио обрабатывается локально. При поиске обложки текст запроса получает Open Library. «Найти без ChatGPT» отправляет ASIN на api.audnex.us и название книги в MusicBrainz; на компьютере название и автор уходят также в каталог Audible, а для «Сверить с ЛитРес» — в ЛитРес. При поиске метаданных выбранные сведения получает ChatGPT. Плагину нужен совместимый ChatGPT Desktop с Codex и Node.js.

Сборка для Mac с Apple Silicon подписана локально и не прошла нотарификацию Apple. Архив для Windows x64 необходимо распаковать целиком. Запуск на Windows пока не проверен.
