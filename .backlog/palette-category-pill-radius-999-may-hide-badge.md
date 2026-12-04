---
worth: yes
where: crates/shellio-appkit/src/command_palette/view.rs
added: 2026-12-04
---
# Плашка категории палитры ставит слою радиус 999 с обрезкой по краю

`command_palette/view.rs:880` ставит плашке категории `layer::set_radius(&category, theme.metrics.radius.pill)` — 999 при высоте 20; `set_radius` включает `masksToBounds`.
В плане `settings-panel` (задача 21) тот же радиус у `Chip` стёр плашки целиком: на снимке `target/e2e/conformance/20261204-230017-30111/conform-settings-appearance/light-normal/2.png` нет ни подложек, ни подписей, а сверка дала `pass`, потому что радиус и кадры читает `ui.inspect`, а не снимок.
С приведением `.min(CHIP_HEIGHT / 2)` плашки видны (`target/e2e/conformance/20261204-230553-39478/`).
Плашку категории палитры на снимке в среде задачи 21 не смотрели: `conform-palette-*` в этой среде кончаются ошибкой исполнения «чужое окно над областью снимка».
Нужно посмотреть снимок палитры с категорией (`palette-tab-narrowed`) и при пропаже плашки привести радиус, а расхождение 999 против 10 решать вместе с радиусом `Chip` (съёмщик `cdp.rs` сводит к половине стороны только проценты, но не пиксели).
