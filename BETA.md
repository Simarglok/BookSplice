## BookSplice 0.4.0 Beta 7

[Open the beta web app](https://simarglok.github.io/BookSplice/beta/) · [Stable web app](https://simarglok.github.io/BookSplice/) · [Stable desktop release](https://github.com/Simarglok/BookSplice/releases/latest)

- Request remaining tracks after a reply. BookSplice builds a follow-up with only the tracks that are not yet matched or renamed, keeping their positions in the book. Accepted changes stay applied.
- Split part halves the current request. Use it when a reply is cut off. Truncated replies are never accepted, and replies to the previous layout are rejected.
- A progress line shows done, renamed, already matching, to review, no reply and not requested tracks, with the track numbers that need attention.
- Search up to 256 tracks per request. Long books continue in numbered batches. Web links adapt to the size of shared titles. Select matching tracks within one second or select all eligible changes, then review before applying.
- Ask ChatGPT to validate its reply before sending. Web replies use one JSON code block. BookSplice can restore missing array brackets around a list of suggestions and reports missing track numbers and timing discrepancies by batch.
- Matching fields now appear separately from chapter warnings and import errors. If verified timings are missing, review chapter candidates from a matching table of contents. Order-only suggestions are excluded from matching tracks. No audio boundaries are changed.
- Web 9 and Desktop plugin 0.1.11 handle smart JSON quotes and a single change object. Invalid suggestions are skipped with an explanation. Request, book revision and batch must match. Review changes before applying.
- Search checks full narrator credits even without a verified chapter list. Update the plugin from the metadata dialog on desktop.
- Browse covers by edition and language in Open Library. Audio editions come first. Check publisher, date and image size before choosing. Images may load from Internet Archive.
- Preview a square cover with a soft background or an adjustable crop, or keep the original. Select Edit to adjust a cover from your device.
- The gallery checks up to 50 editions per work and loads images in groups of eight.
- Review metadata and chapter suggestions side by side. Edit individual values, apply selected changes or undo them.
- The desktop apps include an experimental local BookSplice plugin for ChatGPT Desktop. Load a book, choose **Find metadata with ChatGPT** and install the plugin. Review the draft and press **Send**. If the draft does not open, try **Use plugin panel**. Restart ChatGPT if the previous plugin version remains active.
- Audio processing stays on your device. Cover searches send your search text to Open Library. Only use the optional ChatGPT workflow with metadata you are comfortable sharing.

### Testing notes

Install the beta PWA separately from the link above. The browser version uses manual metadata exchange. The local plugin requires a compatible ChatGPT Desktop client with Codex and Node.js. Direct draft opening in the live client remains unverified.

The macOS archive is for Apple Silicon, ad-hoc signed and not notarized. Extract the entire Windows x64 archive before running BookSplice.exe. The Windows build is cross-compiled and has not been run on Windows. Check SHA256.txt for package hashes.

## По-русски

[Открыть бета-версию PWA](https://simarglok.github.io/BookSplice/beta/) · [Стабильная PWA](https://simarglok.github.io/BookSplice/)

После ответа можно дозапросить оставшиеся дорожки. В новый запрос попадают только дорожки без совпавшего или принятого названия, с прежними номерами в книге. Принятые правки сохраняются.

Кнопка «Разделить часть» делит текущий запрос пополам. Она нужна, если ответ оборвался. Оборванный ответ не принимается, ответы на прежнее деление отклоняются.

Строка прогресса показывает готовые, переименованные, совпавшие, требующие проверки, оставшиеся без ответа и ещё не запрошенные дорожки, а также номера дорожек, которым нужно внимание.

До 256 дорожек за запрос. Для длинных книг доступны следующие части. Веб-версия учитывает размер ссылки. Можно выбрать совпадения с допуском в секунду или все доступные правки. Проверьте выбранное перед применением.

ChatGPT получает инструкцию проверить JSON перед отправкой. Веб-версия запрашивает один блок кода. BookSplice восстанавливает пропущенные скобки массива предложений и показывает пропуски и расхождения времени по каждой части.

Совпадения показаны отдельно от предупреждений и ошибок. Если нет подтверждённых длительностей, можно сверить названия по оглавлению. Такие предложения не входят в выбор совпадений. Границы глав не меняются.

Web 9 и плагин 0.1.11 распознают типографские кавычки и одиночное предложение вместо массива. Ошибочные строки пропускаются с объяснением. Запрос, версия книги и номер части должны совпадать. Поиск проверяет всех чтецов даже без списка глав. На компьютере обновите плагин в окне поиска метаданных.

В галерее обложек доступны фильтры по формату и языку. Сначала показаны аудиоиздания. Изображения могут загружаться из Internet Archive. Выберите квадрат с размытым фоном, измените положение кадра или сохраните оригинал. Кнопка «Правка» доступна и для своей обложки. Поиск охватывает до 50 изданий произведения.

В бете доступны предпросмотр и выборочное применение метаданных и названий глав. Для установки бета-PWA откройте отдельную ссылку и добавьте приложение на домашний экран.

В десктопной версии откройте книгу и выберите **Найти метаданные через ChatGPT**. Установите локальный плагин, проверьте черновик и нажмите **Отправить**. Если черновик не появился, выберите **Через панель плагина**. При конфликте версий полностью перезапустите ChatGPT. Прямое открытие черновика в самом клиенте ещё требует проверки. В браузере доступен ручной обмен.

Аудио обрабатывается локально. При поиске обложки текст запроса получает Open Library. При поиске метаданных выбранные сведения получает ChatGPT. Плагину нужен совместимый ChatGPT Desktop с Codex и Node.js.

Сборка для Mac с Apple Silicon подписана локально и не прошла нотарификацию Apple. Архив для Windows x64 необходимо распаковать целиком. Запуск на Windows пока не проверен.
