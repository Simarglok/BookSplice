## BookSplice 0.5.1 Beta 1

[Open the beta web app](https://simarglok.github.io/BookSplice/beta/) · [Stable web app](https://simarglok.github.io/BookSplice/) · [Stable desktop release](https://github.com/Simarglok/BookSplice/releases/latest)

- **Audiobooks can be saved to exFAT disks on a Mac.** Many external drives and memory cards use exFAT. In 0.5.0 the M4B was built and checked, but saving it there failed with "Operation not supported (os error 45)". The same applies to the MCP tool `build_m4b`. Existing files are still never replaced.

The web app has no changes other than its version.

### Good to know

Finder's preview (the space bar) lists chapters as "Chapter 1", "Chapter 2" even when they have titles. The titles are in the file.

### Testing notes

Saving was tested on a real exFAT disk image on macOS. The macOS archive is for Apple Silicon, ad hoc signed and not notarized. Extract the entire Windows x64 archive before running BookSplice.exe. The Windows build is cross-compiled; its tests run on Windows, but its window and the updater have not been tried on real Windows.

## По-русски

[Открыть бета-версию PWA](https://simarglok.github.io/BookSplice/beta/) · [Стабильная PWA](https://simarglok.github.io/BookSplice/)

**На Mac аудиокниги можно сохранять на диски exFAT.** Так отформатированы многие внешние диски и карты памяти. В 0.5.0 книга M4B собиралась и проверялась, но сохранить её туда не удавалось: «Operation not supported (os error 45)». То же исправлено в инструменте MCP `build_m4b`. Существующие файлы по-прежнему не заменяются.

В PWA изменилась только версия.

**Полезно знать.** Просмотр в Finder (клавиша «Пробел») показывает главы как «Chapter 1», «Chapter 2», даже если у них есть названия. Сами названия в файле есть.

Сохранение проверено на настоящем образе диска exFAT в macOS.
