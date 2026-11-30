---
worth: maybe
where: crates/shellio-plugin-api/src/registry.rs
added: 2026-11-29
---
# Пространства `catalog` и `causes` не закрыты для id плагинов

Служебные запросы P1.7 `catalog.snapshot_open`, `catalog.snapshot_close`, `causes.set` и `causes.clear` объявлены в `crates/shellio-control/src/wire.rs`.
В `HOST_NAMESPACES` (`crates/shellio-plugin-api/src/registry.rs`) пространств `catalog` и `causes` нет, а тест ядра `host_names_stay_in_namespaces_closed_to_plugins` (`crates/shellio-core/src/command.rs`) файл `wire.rs` не читает.
Плагин с id `catalog` или `causes` поэтому может объявить действие с именем служебного запроса хоста, и реестр его примет.

Нужно добавить оба пространства в `HOST_NAMESPACES` и `wire.rs` в источники теста, либо записать в ADR-0008, что имена видов запроса провода под правило не подпадают.
