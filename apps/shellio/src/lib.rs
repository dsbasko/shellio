//! Продуктовый процесс shellio без AppKit: владелец профиля, второй запуск и аргументы запуска
//! (ADR-0006). UI подключается портом [`owner::Ui`]: бинарь `shellio` даёт его из
//! `shellio-appkit`, `shellio-owner-fixture` — без UI. Список регистраций плагинов — [`plugins`], чистая часть адаптера
//! окна — [`scene`], [`bodies`] и [`receipts`], служба таблицы клавиш — [`keymap_service`], общее наблюдение файла конфигурации — [`config_watch`], служба настроек — [`settings_service`], чистая часть
//! маршрутизатора клавиш — [`key_router`], перевод действий таблицы в исполнение — [`key_actions`],
//! оконная модель записи сочетания — [`key_record`],
//! правило точек истории переходов — [`history`], поставщик причин из фикстуры профиля —
//! [`causes_fixture`], причины окна — [`causes_cache`], проекции воркспейса для видов и провайдеров
//! поиска — [`projections`], карточка и обработчики действий пустой рабочей области —
//! [`empty_workbench`], пути хоста `WorkspaceHome` — [`home`], формы каталога — [`catalog_form`],
//! внимание других воркспейсов — [`attention`].

#![forbid(unsafe_code)]

pub mod attention;
pub mod bodies;
pub mod calibration;
pub mod catalog_form;
pub mod causes_cache;
pub mod causes_fixture;
pub mod config_watch;
pub mod empty_workbench;
pub mod gallery;
pub mod hint_targets;
pub mod history;
pub mod home;
pub mod input_sink;
pub mod intents;
pub mod key_actions;
pub mod key_record;
pub mod key_router;
pub mod keymap_service;
pub mod launch;
pub mod move_sheet;
pub mod notifications;
pub mod owner;
pub mod palette_latency;
pub mod palette_source;
pub mod plugins;
pub mod project_picker;
pub mod projections;
pub mod receipts;
pub mod restore_sheet;
pub mod scene;
pub mod search;
pub mod settings_service;
pub mod switcher;
pub mod targets;
pub mod which_titles;
pub mod workbench_form;
pub mod workspace_form;
pub mod workspace_popover;
