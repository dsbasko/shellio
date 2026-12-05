---
worth: yes
where: scripts/e2e/conformance.sh, scripts/e2e/keyboard.sh, scripts/e2e/navigator.sh, scripts/e2e/appkit.sh, scripts/e2e/layout.sh
added: 2026-12-04
---
# Формальный рубеж `status-line-v2` не прогнан на встроенном экране

Задачи 9, 14, 19 и 21 плана `status-line-v2` шли в одной среде: AeroSpace запущен (pid 46478), экран — только внешний «Redmi 27 NU» (масштаб 2, 60 Гц), поверх экрана окно процесса `/opt/homebrew/bin/dndmode --watch` (pid 87411). `make e2e` останавливается на предусловии AeroSpace после `single-instance.sh`, сценарии судились копиями без проверки оконного менеджера.

Что в этой среде не судилось и остаётся за формальным прогоном на встроенном экране без AeroSpace и без окна `dndmode` поверх экрана (условия плана `navigation-keymap`, раздел «Предусловия»):

- 317 пиксельных ключей `conformance.sh` класса внешнего экрана — тёмный тон `::after` частей и масок `dark-high`, вуаль sheet светлых ячеек (`add-scan-results`, `root-taken`, `workbench-new`, `workspace-edit`), `hints-full` `chrome.zones.right.icon`; ни одного из них нет в базе встроенного экрана `target/e2e/conformance/20261203-034907-24285/`. Список — `target/runs/20261203-status-line-v2/task-21/cur.keys` без четырёх ключей линии `workbench-switcher`.
- `conform-palette-groups`, `conform-palette-tab-narrowed`, `conform-palette-no-results`, `conform-palette-providers` — ошибка исполнения «чужое окно … над областью снимка», в их числе маска `palette.group.5.row.1.icon` правила «Видимая часть».
- Щелчки и перетаскивания `CGEvent`: `palette-open`, `palette-shadow-click`, `exit-chord-cancel` (`keyboard.sh`), `workspace-popover`, `home` (`navigator.sh`), `list-click-label` (`appkit.sh`), `move-drag`, `move-drag-body`, `resize-drag` и остаток `layout.sh`.
- `palette-latency` и `palette-latency-345` — `not_run` на экране 60 Гц.
- Тёмный тон снимков вне сверки на внешнем экране (медиана #111415 против #101011): `snapshot-dark`, `contrast-cells`, `appearance-live` (`appkit.sh`), `demo-snapshot` (`plugins.sh`), `layout-snapshot` (`layout.sh`).
- `tabstrip-regimes` (`.backlog/tabstrip-regimes-menu-deadline-includes-ax-walk.md`) и `key-latency-60` (`.backlog/key-latency-item-has-no-witness-of-desktop-state.md`) в `appkit.sh`: в базе P1.7 `appkit.sh` — код 0.

Сделать: прогнать `scripts/e2e/with-latin-input.sh make e2e` в условиях плана и сравнить с базой P1.7. Перенятый `fail` сверки линии `workbench-switcher` снят задачей 11 плана `keymap-editor` (правило «Мера под наложением» ADR-0037), в `keyboard.sh` ожидаемый — `palette-latency` (`.backlog/palette-close-latency-over-budget.md`); любой другой не-`pass` — новый отказ.
