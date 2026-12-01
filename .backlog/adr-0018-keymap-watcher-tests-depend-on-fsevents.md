---
worth: yes
where: docs/adr/0018-storage-and-config.md
added: 2026-11-26
---
# ADR-0018: «тесты не зависят от наблюдения за файлом», а два теста `make check` ждут FSEvents

Раздел «Уточнено в P1.6», пункт «Тесты»: «От наблюдения за файлом тесты не зависят: `keymap.reload` применяет файл синхронно».
`watcher_applies_an_edit_in_a_directory_created_after_start` и `watcher_applies_an_edit_under_a_symlinked_path` (`apps/shellio/src/keymap_service.rs`, `watcher_follows`) запускают службу с наблюдением, `keymap.reload` не зовут и ждут версию, которую публикует только FSEvents, с крайним сроком `WATCH_GUARD` 30 с.
Оба входят в `make check` и CI: машина, которая не доставит событие, уронит их по сроку.

Нужно записать в ADR-0018, что эти два теста зависят от FSEvents с крайним сроком 30 с, либо вынести их из `make check`.

Повтор 2026-11-29 (план `navigator-panel`, задача 2): после правки `2152868f` (старт службы keymap не ждёт постановку наблюдения) тесты `watcher_applies_an_edit_in_a_directory_created_after_start` и `watcher_applies_an_edit_under_a_symlinked_path` не дождались первой правки за 30 с `WATCH_GUARD`, когда рядом шёл полный `make check`: 6 прогонов из 6 собранным бинарём тестов `shellio` и 2 из 2 отдельным процессом (`target/np-task2/keymap-under-load.log`, `keymap-watch-cwd.log`).
Внутри самого `make check` того же прогона оба прошли (`target/np-task2/check-3.log:2567`–`:2568`).
Редакция до правки под той же нагрузкой не запускалась: связь с правкой не установлена, постановка FSEvents под потоком файловых событий длится дольше 30 с и до неё (снимок стеков `target/np-task2/mode-race-sample.txt`).
Повтор 2026-11-30 (план `navigator-panel`, задача 2): одиночный `make check` упал на этих двух тестах без параллельной нагрузки (`target/np-task2/check-6.log`), отдельно они идут 9,6 с, сразу после сборки — 30,15 с.
`WATCH_GUARD` поднят с 30 с до 300 с: зависимость от FSEvents осталась, срок только ограничивает зависание.
Повтор 2026-12-01 (план `navigator-panel`, задача 27): рубеж `make check-fast` упал на одном из двух тестов 4 раза из 5 по сроку 300 с (`target/runs/20261128-navigator-panel/task-27/check-fast*.log`); отдельно оба прошли за 262 с, на HEAD без правки задачи — за 269 с (`watcher-alone.log`, `watcher-head.log`), а следующий отдельный прогон упал по сроку (`watcher-probe.log`): первая запись файла не применяется до 300 с, `fseventsd` при этом простаивает.
Остальные тесты пакетов рубежа с `--skip keymap_service::tests::watcher_` проходят (`test-no-fail-fast-skip-watcher.log`, код 0): рубеж задачи блокируется только этими тестами.
Следующий прогон того же рубежа без правок (`check-fast-5.log`) прошёл: оба теста — `ok`, `shellio --lib` за 225 с; исход зависит от того, успеет ли FSEvents до срока.
