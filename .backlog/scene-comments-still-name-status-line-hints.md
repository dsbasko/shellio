---
worth: yes
where: crates/shellio-conformance/src/scene.rs
added: 2026-12-03
---
# Комментарии сцены сверки всё ещё говорят о подсказках строки статуса

После ADR-0043 подсказок клавиш в строке статуса нет, но три комментария их называют:

- `crates/shellio-conformance/src/scene.rs:456`, поле `Scene::commands_absent`: «подсказки строки статуса их не называют»;
- `prototype/js/conformance.js:192`, `St.sceneInputs`: «по ним общая отрисовка строки статуса считает подсказки»;
- `prototype/js/conformance.js:296`: «оно замещает подсказки строки статуса».

Правка только текста комментариев. Комментарий в `prototype/` входит в штамп паспорта, поэтому правка `conformance.js` идёт с полным `make passports` (меняются только штампы).
