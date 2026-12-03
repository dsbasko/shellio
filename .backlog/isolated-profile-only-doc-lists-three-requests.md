---
worth: yes
where: crates/shellio-control/src/error.rs:289
added: 2026-12-03
---
# Описание `isolated_profile_only` называет три запроса из семи

Комментарий `ControlError::isolated_profile_only` говорит: «Запрос `ui.cell`, `ui.window.size` или `ui.latency` владельцу без явного `SHELLIO_STATE_DIR`».
Тот же отказ `owner::admit_ui` (`apps/shellio/src/owner.rs`) даёт ещё `ui.move_lock`, `ui.drop`, `ui.notifications.hold` и `ui.prefs`; комментарий отстал с плана `project-catalog`.

Нужно назвать все служебные запросы или сослаться на `admit_ui` как на единственный список.
