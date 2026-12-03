---
worth: yes
where: crates/shellio-appkit/src/overview.rs, crates/shellio-appkit/src/components/tree_list/view.rs
added: 2026-12-02
---
# Обзор и дерево теряют ширину постоянной полосы прокрутки из настройки системы

У `NSScrollView` обзора (`OverviewView::new`, `overview.rs:1603`) и дерева (`TreeList`, `tree_list/view.rs:411`) стиль полосы не задан, поэтому AppKit берёт его из настройки системы: при постоянном стиле (например, режим «автоматически» с подключённой мышью) полоса занимает около 17 точек. Обзор раскладывается по `scroll.contentSize()` (`OverviewDoc::place`), дерево — по ширине `NSOutlineView` в клипе: когда содержимое выше места, обе поверхности сужаются на ширину полосы против паспорта.

Тот же дефект в `FactSheet` дал `projects-bottom` ширину фактов 237 против 254 (задача 32.2 плана `navigator-panel`) и исправлен накладной полосой перед каждой раскладкой, как `VirtualList::keep_overlay_scroller`. Здесь нужно то же самое, и сверка состояний с переполненным обзором или деревом при подключённой мыши.
