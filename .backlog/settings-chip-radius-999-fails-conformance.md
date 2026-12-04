---
worth: yes
where: crates/shellio-appkit/src/chip.rs, crates/shellio-conformance/src/cdp.rs
added: 2026-12-04
---
# `conform-settings-appearance` падает на радиусе `Chip`: 999 паспорта против 10 продукта

Паспорта `settings-appearance` и `settings-right` (тот же блок предпросмотра в правой зоне, задача 23) хранят у `chip.1`…`chip.3` радиус 999 — вычисленный стиль `--r-pill` прототипа; продукт рисует плашку высотой 20 с радиусом 10 (`chip.rs:174`, `pill.min(CHIP_HEIGHT / 2)`), на экране оба — полукруг.
Два варианта слоя в продукте расхождение не устранили: радиус 999 стирает подложку и с обрезкой по краю (`layer::set_radius`, задача 21, `target/e2e/conformance/20261204-230017-30111/`), и без неё (`layer::set_corner`, задача 21.1, `target/e2e/conformance/20261204-231335-45345/` — `pass` сверки при пустых плашках, видны только подписи).
Сверка этого не видит: радиус и кадры читает `ui.inspect`, заливку плашки по снимку не судит.
Решение за владельцем: свести пиксельный радиус к половине меньшей стороны в съёмщике `cdp.rs`, как уже сделано для процентов, и переснять паспорта `settings-appearance`, `settings-right` и `palette-tab-narrowed`; исполнителю плана пересъём ради прохождения пункта запрещён.
Связано с `palette-category-pill-radius-999-may-hide-badge.md`.
