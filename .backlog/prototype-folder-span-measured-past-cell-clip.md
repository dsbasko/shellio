---
worth: yes
where: prototype/js/plugins/projects.js
added: 2026-12-01
---
# Паспорт мерит путь «Папка» строчным `span` за обрезкой ячейки

Ячейка таблицы обрезает путь многоточием (`.tbl td { overflow: hidden; text-overflow: ellipsis }`, `prototype/css/app.css:304`), но ключ `….folder.label` стоит на строчном `span` внутри `td` (`text(…, part('folder.label'), 'mono')`, `prototype/js/plugins/projects.js:97`). Кадр `span` — весь набор (до 424,8 при колонке 397), `truncated: false`, хотя на экране путь обрезан.

Продукт обрезает путь по месту ячейки (377, `truncated: true`) и так совпадает с видом. Запись окна задачи 24.6.1 даёт по 26 расхождений `frame` и `truncated` в `projects-center` и `projects-bulk`. Правка — обрезка на самом `span` (`display: block; overflow: hidden; text-overflow: ellipsis`) и пересъём паспортов каталога; это правка прототипа за владельцем.

Тот же разрыв в `navigator-list-empty` (Home, задача 30.1.6): `zone.center.part.1.body.table.row.1.folder.label` — паспорт 324 и `truncated: false` при ячейке 282, продукт 262 и `truncated: true`, во всех четырёх ячейках (`target/runs/20261128-navigator-panel/task-30.1.6/run-1/`). Пересъём после правки затрагивает и это состояние.

Тот же разрыв у `ws-move-block` и `project-forget` (задача 41.2, `target/e2e/conformance/20261202-165308-89967/`): `row.N.folder.label` паспорта до 410,4 с `truncated: false`, продукт 377 с `truncated: true`.
