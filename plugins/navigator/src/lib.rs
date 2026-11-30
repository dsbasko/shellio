//! Навигатор (ADR-0008, «Уточнено в P1.5 (планирование)»; план `navigator-panel`): манифест с
//! действиями строки проекта, модель без данных и тело с деревом проектов и рабочих областей.

#![forbid(unsafe_code)]

pub mod ask;
pub mod face;
pub mod fetch;
pub mod lists;
pub mod model;
pub mod moves;
pub mod outline;
pub mod screen;
pub mod tree;
pub mod view;
pub mod zones;

use shellio_plugin_api::Entry;

/// Чистая запись регистрации: модель и таблица вариантов.
#[must_use]
pub fn entry() -> Entry {
    Entry::new(model::Model, model::VARIANTS)
}
