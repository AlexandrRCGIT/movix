# video-player-engine

Самостоятельный крейт Rust 2021. Ядро не зависит от Cargo workspace, Tauri, React, mpv или провайдера. Его можно скопировать целиком в другое дерево. Для проверки базовой конфигурации достаточно `cargo test --manifest-path crates/video-player-engine/Cargo.toml`.

## Подключение

В приложении с соседним каталогом crates добавьте зависимость и флаг в Cargo.toml. Скорректируйте относительный путь к крейту.

```toml
[features]
rust-player = ["dep:video-player-engine"]

[target.'cfg(windows)'.dependencies]
video-player-engine = { path = "../crates/video-player-engine", optional = true, features = ["ffmpeg", "windows-output"] }
```

Вариант для другого репозитория без копирования исходников использует Git. Для повторяемой сборки зафиксируйте Cargo.lock.

```toml
[dependencies]
video-player-engine = { git = "https://github.com/AlexandrRCGIT/movix.git", branch = "video-player-engine", optional = true, features = ["ffmpeg", "windows-output"] }
```

Без флагов самого крейта доступны Pipeline, Timeline, Player и контракты. Флаг `ffmpeg` включает библиотечный адаптер. Для него нужны заголовки и библиотеки FFmpeg 8, libclang для bindgen и доступность DLL во время запуска. Флаг `windows-output` добавляет вывод через GDI и CPAL. Подготовка Windows описана в [ТЗ](../../docs/video-player-engine.md).

## Минимальный запуск на Windows

```rust
use video_player_engine::{ffmpeg, windows, Player};

fn play(hwnd: isize, url: String) -> Result<Player, String> {
    ffmpeg::silence_library_logs();
    Player::start(
        0.0, false,
        move |cancel| ffmpeg::open(&url, cancel),
        windows::speakers,
        windows::Window::new(hwnd),
        |s| println!("{:.2} / {:.2}", s.position, s.duration),
    )
}
```

Храните Player до конца просмотра. Дескриптор HWND должен оставаться действительным до уничтожения Player. Управление выполняется методами `pause(true)`, `pause(false)`, `seek(30.0)`, `volume(0.5)`, `speed(1.25)` и `cover(true)`. Громкость задаётся коэффициентом, время в секундах. На смену URL и повтор после EOF создавайте новый Player. Вызов `drop(player)` останавливает вывод и посылает отмену потоку чтения. Завершение сетевого чтения асинхронно.

Обработчик Status вызывается в потоке вывода. Не блокируйте его ожиданием UI или блокировкой, которую удерживает вызывающий drop поток. Ошибки открытия и декодирования приходят в Status.error. Функция silence_library_logs меняет уровень журнала libav для всего процесса и нужна, чтобы не записывать подписанные URL.

## Замена компонентов

- Передайте свою фабрику Source вместо ffmpeg::open. Для частичной замены соберите Pipeline из Demux, двух Decoder и двух Convert. Поля ffmpeg::Reader открыты. Тип пакета определяется Demux::Data, тип кадра определяется Decoder::Frame. Для несовместимых форматов понадобится преобразователь на границе заменяемой пары.
- Видеовывод реализует VideoSink. Кадр Video владеет пикселями BGRA с шагом строки stride. Адаптер FFmpeg передаёт владение буфером без дополнительной копии в Rust.
- Фабрика звукового устройства получает AudioFeed. В callback передавайте в render стереобуфер f32 и частоту устройства. При уничтожении возвращённого объекта callback должен прекратиться. Часы движутся при выдаче звука устройству. Задержка самого устройства пока не компенсируется.
- Встраивание не запускает дополнительный процесс. Отключение зависимости при компиляции исключает код и загрузку DLL движка. Во включённой сборке Windows загружает DLL при старте. Декодер, очереди, вывод и потоки создаются при запуске сеанса.
