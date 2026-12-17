## BookSplice 0.4.0 Beta 1

[Open the beta web app](https://simarglok.github.io/BookSplice/beta/) · [Stable web app](https://simarglok.github.io/BookSplice/) · [Stable desktop release](https://github.com/Simarglok/BookSplice/releases/latest)

- Find covers in Open Library, preview the results and choose which image to embed.
- Review metadata and chapter suggestions side by side. Edit individual values, apply selected changes or undo them.
- The desktop apps include an experimental local BookSplice plugin for ChatGPT Desktop. Load a book, choose **Find metadata with ChatGPT** and install the plugin. Review the draft and press **Send**. If the draft does not open, try **Use plugin panel**. Restart ChatGPT if the previous plugin version remains active.
- Audio processing stays on your device. Cover searches send your search text to Open Library. Only use the optional ChatGPT workflow with metadata you are comfortable sharing.

### Testing notes

Install the beta PWA separately from the link above. The browser version uses manual metadata exchange. The local plugin requires a compatible ChatGPT Desktop client with Codex and Node.js. Direct draft opening in the live client remains unverified.

The macOS archive is for Apple Silicon, ad-hoc signed and not notarized. Extract the entire Windows x64 archive before running BookSplice.exe. The Windows build is cross-compiled and has not been run on Windows. Check SHA256.txt for package hashes.

## По-русски

[Открыть бета-версию PWA](https://simarglok.github.io/BookSplice/beta/) · [Стабильная PWA](https://simarglok.github.io/BookSplice/)

В бете доступны поиск обложек в Open Library, предпросмотр и выборочное применение метаданных и названий глав. Для установки бета-PWA откройте отдельную ссылку и добавьте приложение на домашний экран.

В десктопной версии откройте книгу и выберите **Найти метаданные через ChatGPT**. Установите локальный плагин, проверьте черновик и нажмите **Отправить**. Если черновик не появился, выберите **Через панель плагина**. При конфликте версий полностью перезапустите ChatGPT. Прямое открытие черновика в самом клиенте ещё требует проверки. В браузере доступен ручной обмен.

Аудио обрабатывается локально. При поиске обложки текст запроса получает Open Library. При поиске метаданных выбранные сведения получает ChatGPT. Плагину нужен совместимый ChatGPT Desktop с Codex и Node.js.

Сборка для Mac с Apple Silicon подписана локально и не прошла нотарификацию Apple. Архив для Windows x64 необходимо распаковать целиком. Запуск на Windows пока не проверен.
