//! Компоненты ADR-0002 поверх безопасного слоя. Каждый разделён на чистую часть (состояние,
//! разница состояний в список операций, намерения), которую тестирует `make check`, и вид на
//! главном потоке, который применяет операции к AppKit. Доменное состояние в `NSView` не хранится.

pub(crate) mod menu;
pub(crate) mod tab_strip;
pub(crate) mod text_area;
pub(crate) mod text_field;
pub(crate) mod tree_list;
pub(crate) mod virtual_list;
