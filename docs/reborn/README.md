# AnimeView для Windows и macOS

Клиент `movex-native` рисует интерфейс в Iced. Видеокадры поступают из libmpv. Сборка приложения не запускает Vite, Node.js или браузер. Для получения каталога, обложек, синхронизации и сетевого видео по-прежнему требуется подключение к серверу.

![Каталог в нативном окне](screens/catalog.png)

| Что проверить | Снимки на macOS |
|---|---|
| Каталог и избранное | [1280×800](screens/catalog.png) · [960×640](screens/compact.png) · [Закладки](screens/favorites.png) |
| Тайтл и серии | [Детальная карточка](screens/episode.png) |
| Выбор озвучки | [Меню с поиском](screens/select.png) · [Один релиз](screens/single-release.png) |
| Видео | [Панели поверх видео](screens/player.png) · [Автоскрытие](screens/video.png) |
| Профиль и данные | [Вход](screens/profile.png) · [Настройки](screens/settings.png) |

Снимки сделаны средствами нативного окна в изолированном гостевом профиле. Указаны логические размеры окна. Файлы Retina имеют удвоенное разрешение. В плеере использован локальный тестовый ролик с цветными полосами.

## Запуск

Выполняйте команды из корня ветки `disign-reborn`. Понадобятся Rust stable и инструменты сборки платформы. Прежний клиент в `apps/desktop` сохранён для сверки. Команда `npm run tauri dev` открывает именно прежнюю версию.

### macOS

```sh
brew install mpv
apps/native/scripts/bundle-macos.sh
open "target/release/AnimeView Native.app"
```

Сценарий собирает локальный пакет с подписью ad hoc. Он использует библиотеку mpv, установленную на компьютере, и не проходил нотарификацию Apple. Для отдельного тестового профиля можно запустить исполняемый файл напрямую.

```sh
MOVEX_DATA_DIR="$HOME/Library/Application Support/AnimeView-Test" \
  "target/release/AnimeView Native.app/Contents/MacOS/AnimeView"
```

### Windows x64

После успешной [сборки Windows](https://github.com/AlexandrRCGIT/movix/actions/workflows/native.yml) распакуйте весь архив из Artifacts. Оставьте `AnimeView.exe` и `libmpv-2.dll` в одном каталоге. Это тестовая сборка без установщика. При сборке из исходников используйте `cargo build --locked -p movex-native` и положите DLL из проверенного архива рядом с `target/debug/movex-native.exe`. Ссылка и контрольные суммы закреплены в [workflow](../../.github/workflows/native.yml).

```powershell
$env:MOVEX_DATA_DIR = "$env:LOCALAPPDATA\AnimeView-Test"
.\AnimeView.exe
```

### Данные и управление

- По умолчанию клиент подключается к `https://anime-view.org`. Для теста с собственным сервером задайте `MOVEX_SERVER_URL` до запуска. Используйте доверенный адрес. Первый импорт метаданных занимает время и место на диске.
- По умолчанию используется каталог данных `app.movex.desktop`. Для сравнения двух клиентов запускайте их в разных каталогах `MOVEX_DATA_DIR`. Кэш обложек и кэш торрентов очищаются отдельно в настройках.
- Cmd на macOS или Ctrl на Windows в сочетании с K переводит фокус в поиск, O открывает локальное видео. Клавиши 1–5 с тем же модификатором выбирают каталог, избранное, историю, профиль и настройки.
- В плеере пробел переключает паузу, стрелки влево и вправо перематывают на 10 секунд, F переключает полноэкранный режим. Escape возвращает на уровень выше.

[Техническое задание](SPEC.md) · [Проверки, ограничения и задачи для следующего ревью](REVIEW.md)
