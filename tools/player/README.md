# Измерения MoveX под Windows

Инструменты предназначены для локальных испытаний с искусственными файлами. Тестовые сборки заменяют main.tsx и добавляют команды измерения. Не распространяйте их. Исполняемые файлы обычной сборки и стенда должны находиться в разных каталогах.

## Подготовка

Нужны PowerShell 7, Rust, npm, FFmpeg с libx264, libmpv, MSVC x64 и Windows SDK с C++/WinRT. Запустить из корня проекта в Developer PowerShell. Задать $Lab для нового временного каталога, $Before для исходного дерева с локальным diff и установленными npm-пакетами, $SdkInclude для include-каталога версии Windows SDK. В обоих деревьях сохранить одинаковые Cargo.lock и package-lock.json. Диск должен вместить две копии исходников, целевые артефакты и около 900 МБ роликов.

```powershell
$Tools = "$pwd\tools\player"
$After = $pwd.Path
$env:CARGO_TARGET_DIR = "$Lab\target"
$env:INCLUDE = "$SdkInclude\cppwinrt;$env:INCLUDE"
New-Item -ItemType Directory -Force "$Lab\short","$Lab\long"
Copy-Item target/debug/libmpv-2.dll $Lab
Push-Location $Lab
cl.exe /nologo /std:c++20 /EHsc /O2 /MD /LD "$Tools\probe.cpp" /link windowsapp.lib d3d11.lib user32.lib
Set-Location "$Lab\short"
& "$Tools\fixture.ps1"
ffmpeg -i sample.mp4 -t 1.5 -c copy -movflags +faststart short.mp4
Set-Location "$Lab\long"
& "$Tools\fixture.ps1" -Seconds 690
Pop-Location
& "$Tools\build-bench.ps1" -Lab $Lab -Source $Before -Revision before
& "$Tools\build-bench.ps1" -Lab $Lab -Source $After -Revision after
Push-Location "$Lab\short"
node "$Tools\fixture-torrent.mjs" "$Lab\before" "$Lab\after"
Pop-Location
```

Сценарий fixture-torrent.mjs создаёт приватный файл метаданных для сгенерированного MP4. Копии приложения используют отдельный каталог с подготовленным содержимым без DHT, трекеров, обнаружения пиров и внешних соединений с пирами. Проверяется чтение из кеша через локальный HTTP-сервер librqbit.

## Прогоны

Выполнять по одному сценарию. Сервер слушает только 127.0.0.1:17841. Скрипт дожидается результата перед закрытием тестового процесса. В случае ошибки проверить журналы и продолжить с -First для отсутствующих серий. Ранее полученные результаты защищены от перезаписи.

```powershell
$Short = @{Lab=$Lab; Fixtures="$Lab\short"; Profile="fast"; Seconds=90}
$Long = @{Lab=$Lab; Fixtures="$Lab\long"; Profile="fast"}
& "$Tools\profile.ps1" @Short -Mode launch -Repeat 20
& "$Tools\profile.ps1" @Long -Mode controls
node "$Tools\summarize.mjs" "$Lab\fast" "$Lab\launch.csv"
& "$Tools\profile.ps1" @Short -Mode errors -Revisions after -Formats mp4
& "$Tools\profile.ps1" @Short -Mode torrent -Formats mp4
foreach ($series in "threshold","cache","presets","cycles","resources") {
    & "$Tools\matrix.ps1" -Lab $Lab -Fixtures "$Lab\long" -Series $series
}
node "$Tools\resource-summary.mjs" "$Lab\cycles"
foreach ($p in "fast","limited","unstable") {
    node "$Tools\resource-summary.mjs" "$Lab\$p"
}
$env:MOVEX_BENCH_SOFTWARE = "1"
try {
    & "$Tools\profile.ps1" @Long -Mode profile -Group software -Revisions after
    node "$Tools\resource-summary.mjs" "$Lab\software"
} finally { Remove-Item Env:MOVEX_BENCH_SOFTWARE }
```

Режимы launch и controls используют Windows Graphics Capture только для собственного окна процесса. Считываются две строки текстуры без сохранения изображений. У ролика есть цветовые метки и 14 бит номера кадра. Для старта требуется кадр с индексом 0–3, следующий больший номер и продвижение time-pos при снятой паузе. Для перемотки допустимо расхождение в три кадра от цели. Метка кнопки обновляется из того же React-состояния в той же отрисовке. Ввод синтетический. Время QPC привязывается к performance.now() по наименьшему из 12 интервалов IPC. Время от входа в player_load до кадра целиком измеряется по шкале QPC. Привязка не измеряет время до физического свечения пикселей монитора.

При измерении ресурсов захват окна выключен. На шкале QPC совмещаются серверная отметка тестовой карточки, счётчики дерева процессов и наблюдения mpv. Дополнительный клиент mpv фиксирует переходы paused-for-cache. Сумма занятости GPU относится только к процессам дерева. Короткий режим profile использует 30 секунд. Для опробования пресета задать MOVEX_BENCH_PRESET и режим preset. Для проверки фиксированного порога тестовая сборка поддерживает MOVEX_BENCH_FIXED из диапазона 1–3. Каждой серии с иными настройками нужен собственный -Group.

Для cycles берётся ближайшее измерение к отметке 30 с после закрытия с допуском 1 с. Поля listeners и worker отражают число подписок React на player-state и наличие потока наблюдения сеанса. В исходной версии такой подписки и потока нет. Для ресурсов столбец uninterrupted проверяет выбор D3D11VA, разрешение, скорость и снятую паузу. При принудительном программном декодировании он будет false. Остановки по сети учитываются отдельно за весь интервал от начала наблюдения, включая прогрев.

smoke.tsx относится к ранней проверке позиции и не нужен для замера видимого кадра. preview.ps1 запускает обычную сборку с экспериментальными переключателями без инструментов стенда.
