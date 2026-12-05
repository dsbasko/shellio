---
worth: maybe
where: crates/shellio-appkit/src/components/tree_list/view.rs
added: 2026-12-05
---
# Наведение строки дерева может остаться на виде, сдвинутом под неподвижным указателем

`TreeRow` ставит наведение только событиями `mouseEntered:`/`mouseExited:` и сбрасывает его в `outlineView:didAddRowView:forRow:` (`tree_list/view.rs:1457`); область слежения добавляется один раз без `AssumeInside`.
Свёртка и перезагрузка узлов (`collapseItem_collapseChildren`, `reloadItem_reloadChildren`, `tree_list/view.rs:484`–`509`) сдвигают уже показанные виды строк, а для сдвинутого вида `didAddRowView` не зовётся.
У `VirtualList` тот же сдвиг под неподвижным указателем унёс наведение на соседнюю строку, и увод указателя за окно его не снял: выход не пришёл (задача 23.1 плана `keymap-editor`, журнал, `target/e2e/conformance/20261205-204013-6030/`); там исправлено сверкой наведения после замены набора и в `updateTrackingAreas` с `AssumeInside`.
У дерева живьём не воспроизводилось: проверить свёрткой узла навигатора под указателем, при подтверждении — тот же приём, что у `ListRow::retrack`.
