---
worth: later
where: prototype/js/conformance.js:195
added: 2026-12-03
---
# Поле сцены `commands_absent` никто не читает

`conformance.js:195` кладёт `scene.commands_absent` в `sceneInputs.commandsAbsent`, но ни один файл `prototype/js` это значение не читает, и ни одна сцена в `conformance/scenes/` поле не задаёт. Тип и проверка остаются в `crates/shellio-conformance/src/scene.rs:465`–`:468` и `:537`, а ADR-0037 («Возможности версии») называет поле действующим образцом для `capabilities_absent`.

Мир сцены описывают таблицы прототипа (`LEADER_P16`, `COMMANDS_P16`). Когда у поля пропал читатель, не проверено.

Не решено: убрать поле из типа, прототипа и ADR или вернуть ему читателя.
