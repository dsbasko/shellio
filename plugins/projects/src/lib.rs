//! Каталог «Все проекты» (ADR-0025, ADR-0008; план `navigator-panel`, правило «Каталог `projects`»):
//! манифест, модель панели без данных, состояние просмотра каталога и массовые действия. Состояние
//! просмотра не привязано к панели: тем же типом пользуется Home без рабочей области.

#![forbid(unsafe_code)]

pub mod browse;
pub mod bulk;
pub mod face;
pub mod model;
pub mod screen;
pub mod sheet;
pub mod view;

use shellio_plugin_api::Entry;

/// Чистая запись регистрации: модель и таблица вариантов.
#[must_use]
pub fn entry() -> Entry {
    Entry::new(model::Model, model::VARIANTS)
}
