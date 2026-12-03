---
worth: maybe
where: scripts/e2e/conformance.sh
added: 2026-12-02
---
# Escape после снимка не закрыл sheet переноса в одной ячейке

Сверка трёх состояний задачи 41.2 плана `navigator-panel` (`target/e2e/conformance/20261202-165308-89967/conform-ws-move-block/dark-high/`): после снимка `surface_close` отправил Escape (`keys.log`), за 3000 мс состав окна не вернулся — sheet переноса остался (`surface-closed.stdout`). В трёх других ячейках и во всех ячейках `project-forget` Escape закрыл sheet. Владелец клавишу не получил: поколение `ui.inspect` 29 до и после Escape, первый ответчик — `sheet` (в `dark-normal` поколение 23 → 24, sheet закрыт). Это мера: событие System Events не дошло до окна. Один случай; ошибка исполнения пункта роняет `conformance.sh` кодом 1 и останавливает `make e2e` до `keyboard.sh`. Нужен повтор Escape до срока при неизменном поколении или проверка переднего плана перед ним.
