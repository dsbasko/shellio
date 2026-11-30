---
worth: maybe
where: apps/shellio/tests/mode_race.rs
added: 2026-11-28
---
# `plain_second_launch_keeps_gallery_owner` однажды завис под полным `make check`

В прогоне `make check` 2026-11-28 (`target/task8/check7.log`) тест `plain_second_launch_keeps_gallery_owner` упал на `guard`: «ожидание теста зависло: Elapsed(())» после 30 с, в журнале нет ни одной строки его владельца, тест `gallery_second_launch_does_not_change_normal_owner` того же файла прошёл.
Отдельно файл проходит за 20 с, шесть прогонов подряд зелёные, следующий полный `make check` тоже зелёный; какое из ожиданий `race` истекло, журнал не говорит.
Каждый `race` занимает около 5 с при сроке ожидания 30 с: под параллельной нагрузкой полного прогона запас мал, но зависание (нет даже строки готовности владельца) на одну медлительность не похоже.

Повтор 2026-11-29 (`target/task12/check.log`, полный `make check`, код 2): по тому же `guard` (`mode_race.rs:285`, «ожидание теста зависло: Elapsed(())») упали оба теста файла, `gallery_second_launch_does_not_change_normal_owner` — после 60 с.
Код между прогонами не менялся, сразу после этого файл отдельно прошёл за 25,6 с (`cargo test --locked -p shellio --test mode_race`).
`cargo test` остановился на этом файле, пакеты после `shellio` в том прогоне не выполнялись.
Второй повтор в тот же день без нагрузки полного прогона (`target/task12/check-rest.log`, `cargo test --locked --no-fail-fast -p shellio …`): оба теста снова упали по тому же `guard` за 55,9 с — в общей последовательности тестов пакета `shellio` отказ воспроизводится, отдельно файл проходит.

Третий повтор 2026-11-29 вечером (задача 1 плана `navigator-panel`, правки только в документах): два полных `make check` подряд (`target/np-task1/check.log`, `check2.log`, код 2) и `cargo test --locked --no-fail-fast` (`target/np-task1/test-nff.log`) — оба теста файла падают по тому же `guard` за 70–77 с.
Отдельный прогон `cargo test --locked -p shellio --test mode_race` (`target/np-task1/mode-race-alone.log`) теперь тоже падает, за 51,4 с: параллельно шёл только хвост прогона `--no-fail-fast` (тесты `shellio-control` и `shellio-core`). Отказ перестал быть редким: четыре прогона из четырёх.
В рабочем дереве в это время лежат незакоммиченные правки владельца в `apps/shellio/src/key_router.rs`, `apps/shellio/src/window_ui.rs`, `crates/shellio-appkit/src/window.rs` и `crates/shellio-appkit/src/key_monitor.rs`: связь с ними не проверена.
В журнале владелец режима `normal` готов и обрабатывает оба запуска, после «завершение: запрос UI» строк нет, строки готовности владельца галереи нет ни в одном прогоне.
Рубеж `make check` плана `navigator-panel` из-за этого не зелёный с задачи 1, план передал разбор задаче 2.

Нужно назвать ожидание, на котором стоит тест (метка у каждого `guard`), и выяснить, откуда 5 с на один `race` у владельца галереи.

Разбор 2026-11-29 (задача 2 плана `navigator-panel`, `target/np-task2/`): ожидание названо снимком стеков `sample` (`mode-race-sample.txt`).
Тест стоит на `guard(entered)` (`mode_race.rs:258`), владелец — в `KeymapService::start`, который ждал постановку наблюдения FSEvents: `notify::fsevent::FsEventWatcher::watch` → `FSEventStreamStart` → `f2d_register_rpc`, запрос к `fseventsd`.
Перед ним в очереди запросы снятия наблюдения прошлого владельца того же процесса (`FSEventStreamStop`, `FSEventsGetCurrentEventId`, `FSEventsPurgeEventsForDeviceUpToEventId`). Без нагрузки постановка занимает 0,9–3,3 с — отсюда секунды на один `race`; под потоком файловых событий полного прогона — дольше срока 30 с.
С незакоммиченными правками владельца отказ не связан: на том же дереве файл отдельно прошёл три раза (9,3–11,0 с).
Правка в рабочем дереве (`apps/shellio/src/keymap_service.rs`, копия `keymap-async-watch.diff`): старт службы постановку не ждёт, поток наблюдения после постановки сверяет цель заново и ставит перечитывание файла.
Открыто: один необъяснённый отказ `watcher_applies_an_edit_in_a_directory_created_after_start` из восьми прогонов тестов модуля с правкой (первая правка файла не применена за 30 с, прогон сразу после сборки). Исход полного `make check` с правкой — в плане, задача 2.
Отдельное наблюдение из того же снимка: снятие наблюдения в `notify` вызывает `FSEventsPurgeEventsForDeviceUpToEventId`; вредно ли это для продукта, не проверено.
