## BookSplice 0.5.2

**[Open BookSplice in your browser](https://simarglok.github.io/BookSplice/)** · [По-русски](#по-русски)

Download the ZIP for your computer below: macOS on Apple Silicon or Windows x64. Compare it with SHA256.txt before opening. If you have an older BookSplice, use the **Update** button in the app.

### What's new since 0.5.1

Updates of the desktop app:

- **BookSplice and BookSplice Beta are updated separately.** The stable app takes only stable releases, the beta only newer betas. Before, a beta turned into the stable app as soon as a newer stable release was out, and on a Mac BookSplice Beta disappeared from the Applications folder.
- **On a Mac an update replaces only the app it was started from.** Another BookSplice in the same folder is not touched.

Betas up to 0.5.1 Beta 5 still have the old rule: their **Update** button installs this stable release instead of the beta. To stay with the beta, download 0.5.2 Beta 1 or newer from the [releases page](https://github.com/Simarglok/BookSplice/releases).

Audiobooks, ebooks, the web app and the MCP server work as in [BookSplice 0.5.1](https://github.com/Simarglok/BookSplice/releases/tag/v0.5.1).

### Known limits

- The app window does not show series, publisher and other new audiobook details yet. They are kept in the file and can be changed through MCP.
- Finder's preview on a Mac lists chapters as “Chapter 1”, “Chapter 2” even when they have titles. The titles are in the file.
- The macOS app is ad hoc signed and not notarized. The Windows build has no publisher signature.
- All tests pass on Windows, but the window and the updater have not been tried by hand on real Windows. Please report problems in Issues.

## По-русски

**[Открыть BookSplice в браузере](https://simarglok.github.io/BookSplice/)**

Скачайте ниже архив для своего компьютера: macOS на Apple Silicon или Windows x64, и сверьте его с SHA256.txt. Если BookSplice уже стоит, обновитесь кнопкой **«Обновить»** в приложении.

### Что нового после 0.5.1

Обновление настольного приложения:

- **BookSplice и BookSplice Beta обновляются отдельно.** Стабильная версия получает только стабильные релизы, бета – только новые беты. Раньше бета превращалась в стабильную версию, как только выходил более новый релиз, и на Mac приложение BookSplice Beta пропадало из папки «Программы».
- **На Mac обновление заменяет только то приложение, из которого запущено.** Другой BookSplice в той же папке не затрагивается.

В бетах до 0.5.1 Beta 5 включительно ещё действует прежнее правило: кнопка «Обновить» поставит вместо беты этот стабильный релиз. Чтобы остаться на бете, скачайте 0.5.2 Beta 1 или новее со [страницы релизов](https://github.com/Simarglok/BookSplice/releases).

Аудиокниги, электронные книги, веб-версия и сервер MCP работают как в [BookSplice 0.5.1](https://github.com/Simarglok/BookSplice/releases/tag/v0.5.1).

### Известные ограничения

- В окне приложения серия, издательство и другие новые данные аудиокниг пока не показываются. В файле они сохраняются, изменить их можно через MCP.
- Просмотр в Finder на Mac показывает главы как «Chapter 1», «Chapter 2», даже если у них есть названия. Сами названия в файле есть.
- Приложение для macOS подписано локально и не нотаризовано. У сборки для Windows нет подписи издателя.
- Все тесты на Windows проходят, но окно и обновление никто не проверял вручную на настоящей Windows. Если что-то не работает, напишите в Issues.
