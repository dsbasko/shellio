---
worth: yes
where: scripts/e2e/keyboard.sh, scripts/e2e/navigator.sh, scripts/e2e/appkit.sh, scripts/e2e/layout.sh
added: 2026-12-03
---
# Пункты со щелчками `CGEvent` не проверяют чужое окно поверх своего

Сценарии шлют щелчки и перетаскивания `CGEvent` по координатам экрана, но перед ними не проверяют, что точку не накрывает чужое окно. Такая проверка есть только у снимка композиции `conformance.sh` (оракул `pair`, «чужое окно … над областью снимка»), в `keyboard.sh` строки «чужое окно» нет.

2026-12-03 (план `status-line-v2`, задача 9) у процесса `/opt/homebrew/bin/dndmode --watch` (запущен 2026-12-02 11:26) было окно 68608 на весь экран 2560×1440, слой 2147483628, alpha 1. В этом прогоне упали все пункты со щелчками `CGEvent` в четырёх сценариях: `palette-open`, `palette-shadow-click` и `exit-chord-cancel` в `keyboard.sh`, `workspace-popover` и `home` в `navigator.sh`, `list-click-label` в `appkit.sh`, `move-drag`, `move-drag-body` и `resize-drag` в `layout.sh` (за ними ошибка исполнения `only-bottom`). Пункты с AXPress прошли. Четыре состояния палитры `conformance.sh` в том же прогоне получили ошибку исполнения от этого окна. Задача 37 плана `navigator-panel` 2026-12-02 в 12:33 прошла все эти пункты в той же среде: внешний экран, AeroSpace, копии сценариев. Вывод «окно перехватывает щелчки» не доказан: проба попадания `NSWindow.windowNumber(at:)` из `swift` вне приложения вернула 0.

Сейчас такой исход — `fail` пункта, неотличимый от отказа продукта. Правка — общая проверка перед щелчком: окна экрана над точкой щелчка (CGWindowListCopyWindowInfo, как у `pair`). Чужое окно над точкой даёт ошибку исполнения «условие пункта» с владельцем окна, а не `fail`.
