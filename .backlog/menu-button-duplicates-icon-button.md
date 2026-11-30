---
worth: maybe
where: crates/shellio-appkit/src/components/menu.rs
added: 2026-11-30
---
# Кнопка меню «…» повторяет общую кнопку-значок

`MenuButtonView` (`crates/shellio-appkit/src/components/menu.rs`, класс `ShellioMenuButton`) — `NSButton` без рамки с одной картинкой, AX-именем и подсказкой, как общий контрол `IconButton` (`crates/shellio-appkit/src/icon_button.rs`), на который переведены кнопки полосы вкладок и строк дерева.
Увиденные отличия: кнопка меню не переопределяет `acceptsFirstResponder` и `canBecomeKeyView`, не задаёт `setImageScaling` и AX-help, подсказкой ставит своё AX-имя.

Нужно решить, переводить ли её на `IconButton` (правило «один элемент управления переиспользуется»): имя класса и счётчик `ShellioMenuButton` сменятся, фокус клавиатуры кнопки меню должен остаться прежним, проверка — сырые чтения `ui.inspect` кнопки меню в `appkit.sh` до и после.
