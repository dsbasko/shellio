---
worth: yes
where: crates/shellio-appkit/src/crumb_bar.rs
added: 2026-12-04
---
# Ширина плашки строки крошек меряется с кернингом, а подпись рисуется без него

`crumb_bar::paint_chip` ставит подписи плашки строку `style::spaced_text(text, …, 0.0)`: атрибут `NSKernAttributeName` 0 выключает кернинг шрифта.
`crumb_bar::chip_typeset_width` меряет ширину по `style::typeset_width(field.stringValue(), font)` — строке без `NSKern`, то есть с кернингом, и она уже нарисованной.
Плашка получает ширину замера, поле подписи — её остаток, и подпись с парами кернинга обрезается (`NSLineBreakMode::ByClipping`) на последней букве.
Замечено на компоненте `Chip` (план `settings-panel`, задача 11), который брал тот же замер: в галерее «Готово» рисовалась «Готов», `ui.inspect` — `truncated: true` у `gallery.chip.ok.label` в обеих темах (`target/runs/20261203-settings-panel/task-11/inspect2-*.json`). `Chip::width` теперь меряет `attributedStringValue` поля; плашки строки крошек задача не трогала.
