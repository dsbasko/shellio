---
worth: maybe
where: conformance/registry.toml
added: 2026-11-27
---
# Исключение значков демо-плагинов больше ничего не снимает

С P1.6 демо-плагины рисуют значки набора `P` `list` и `field`, и вкладки `demo-*` сверяются по имени и маске без исключения.
Исключение `fields = ["icon_name", "icon_mask"]` на `*.tabs.tab.*.icon` плагинов `demo-*` осталось только потому, что на реальном реестре стоят тесты оракула `icon_name_exception_keeps_the_size_judged` и `plugin_scope_narrows_a_key_exception` в `crates/shellio-e2e/tests/conform.rs`.

Нужно перевести эти тесты на собственный реестр с исключением и убрать исключение из `conformance/registry.toml` и списка исключений ADR-0037.
