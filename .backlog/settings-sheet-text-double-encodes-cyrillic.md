---
worth: yes
where: scripts/e2e/settings.sh
added: 2026-12-06
---
# `sheet_text` в `settings.sh` дважды кодирует кириллицу

`SHEET_TEXT_PERL` ставит `binmode STDOUT, ":utf8"`, но исходник perl без `use utf8`: подписи «цель», «аккорды», «ошибка», «ожидание» — байты UTF-8, и вывод кодирует их второй раз.
В причинах `rec_wait` состав sheet читается как «ÑÐµÐ»Ñ mode.navigation, Ð°ÐºÐºÐ¾ÑÐ´Ñ []», а текст ошибки из JSON при этом выводится верно (пример — `target/runs/20261203-keymap-editor/task-26.1/dev-run1.log`).

Нужно добавить `use utf8;` в начало `SHEET_TEXT_PERL`, как в `KEYS_EXPECT_PERL`, или убрать `binmode`.
