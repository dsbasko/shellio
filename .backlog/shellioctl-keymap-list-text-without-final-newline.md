---
worth: yes
where: apps/shellioctl/src/output.rs
added: 2026-12-04
---
# `shellioctl keymap list` печатает текст без последнего перевода строки

`keymap_text` (`apps/shellioctl/src/output.rs`) собирает строки `lines.join("\n")` и возвращает их без завершающего `\n`, а `write_stdout` пишет текст как есть: вывод `keymap list` и `keymap reload` без `--json` кончается посреди строки, приглашение оболочки встаёт сразу за последней строкой таблицы.
Тест `keymap_text_lists_rows_and_diagnostics` закрепляет это ожидание: его эталон кончается без `\n`.
Соседние тексты кончаются переводом строки: «снимок: ревизия N\n», `settings_text` того же файла (план `settings-panel`, задача 6).
Правка — `\n` в конце `keymap_text` и в эталоне теста; сценарии, которые сравнивают вывод `keymap list` построчно, проверить на лишнюю пустую строку.
