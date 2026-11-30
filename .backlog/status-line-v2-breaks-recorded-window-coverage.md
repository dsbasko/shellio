---
worth: yes
where: crates/shellio-e2e/tests/conform.rs, crates/shellio-e2e/tests/fixtures/conform/p15-light-normal.inspect.json, crates/shellio-appkit/src/status_line.rs
added: 2026-11-30
---
# Строка статуса v2 прототипа роняет тест записи окна `p15`

Коммит `412016b7` («show status line v2 in the prototype») убрал подсказки клавиш из строки статуса прототипа и сократил плашку режима; паспорта сняты заново задачей 8.1 плана `navigator-panel`.
Тест `coverage_subcommand_passes_the_recorded_p15_window` (`crates/shellio-e2e/tests/conform.rs:1853`) судит запись окна P1.6 против паспорта `layout-all-zones` и находит узлы `status.hint.*` без элементов паспорта: `make check-fast PKGS="shellio-e2e"` и `make check` — код 2 (прогон `target/runs/20261128-navigator-panel/task8-1/check-fast-3.log`).
Других отказов нет; во всех перенятых паспортах сверх штампа меняются только элементы `status.*` (`elements-diff-2.txt` там же), сверка `conform-*` по строке статуса расходится во всех состояниях.

Коммит называет расхождение решением владельца: прототип опережает продукт, пока продукт не приведён к новой строке.

Нужно: план строки статуса v2 в продукте (плашка «НАВИ»/«ВВОД» 56, без подсказок, чипы лимитов, блок «Статусы», режим удержания от сна) и новая запись окна `p15` для теста; до него — решение, держать ли рубежи красными или временно записать расхождение строки статуса исключением реестра.
