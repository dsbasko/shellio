---
worth: maybe
where: apps/shellio/src/settings_service.rs
added: 2026-12-05
---
# Сообщение о ссылке `settings.toml` в никуда называет прежние настройки, а действуют умолчания

Если `settings.toml` — символическая ссылка, цели которой нет, служба читает его как отсутствие файла с диагностикой: `load` в ветке `Read::BrokenLink` делает `current.apply(None).rejected(reason)` (`apps/shellio/src/settings_service.rs:382`). Значения сбрасываются к умолчаниям, это правило плана `settings-panel` («Файл-ссылка»).
Диагностика при этом получает вид `Unreadable`, и `Diagnostic::message` (`crates/shellio-settings/src/lib.rs:232`) печатает «settings.toml не прочитан: ссылка ведёт в никуда — действуют прежние настройки». Наблюдалось на бандле задачи 25 плана `settings-panel`: `target/e2e/settings/20261205-003535-70116/write-refused/dangling-reload.stdout` — `appearance.theme` `system` и `workspaces.cross_attention` `false` с источником `default` рядом с этим сообщением.
Пользователь, у которого до этого действовала тёмная тема из файла, видит светлое окно и текст о прежних настройках.

Нужно решить, какой текст у этой диагностики: отдельный вид для ссылки в никуда с хвостом «— действуют значения по умолчанию» или общий `Unreadable` с хвостом по тому, что служба на самом деле применила. `docs/ux.md` («Пограничные пути») передаёт текущий текст как есть.
