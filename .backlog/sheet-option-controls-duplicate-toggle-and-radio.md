---
worth: yes
where: crates/shellio-appkit/src/sheet_rows.rs
added: 2026-12-04
---
# Выбор тела sheet рисует переключатель и радио своим кодом рядом с `Toggle` и `Radio`

План `settings-panel`, задача 11, добавил компоненты `Toggle` (`crates/shellio-appkit/src/toggle.rs`) и `Radio` (`crates/shellio-appkit/src/radio.rs`) по правилам `.toggle` и `.radio` прототипа.
Выбор `.opt` тела sheet (`crates/shellio-appkit/src/sheet_rows.rs`, `OptionControl`, константы `RADIO`, `TOGGLE`, `KNOB`, покраска в `apply_theme` и кадр ручки в раскладке) рисует те же два контрола своими видами `radio` и `knob`: размеры, линии, цвета и сдвиг ручки повторены, а переход переключателя и AX-значение там свои (переход отсутствует).
Правило проекта о переиспользовании контрола («Интерфейс»): один элемент управления переиспользуется, а не создаётся заново.
Задача 11 выбор sheet не переводила: файла нет в её списке, а перенятые паспорта `opt.N.radio` и `opt.4.toggle.knob` меняться не должны. Перевод — отдельная правка с прогоном сверки sheet-состояний.
