//! Чистый контракт плагина shellio без AppKit (ADR-0008): plugin id, манифест, кардинальность,
//! модель панели и её стёртая обёртка, представление, реестр и проверка представления по фикстурам
//! раскладки.

#![forbid(unsafe_code)]

mod catalog;
pub mod contract;
#[cfg(test)]
mod fake;
mod id;
mod intent;
mod manifest;
mod model;
mod preview;
mod projection;
mod registry;
mod search;

pub use catalog::{
    CatalogContext, CatalogLine, CatalogPage, PAGE_LIMIT, PageMatch, PageOrder, PageRequest,
    PageSection, PageTotals,
};
pub use contract::{SizeVariants, VariantTable};
pub use id::{PluginId, PluginIdError};
pub use intent::{AddTab, Intent};
pub use manifest::{Cardinality, CommandSpec, KeyDefault, Manifest, PluginInfo, ZoneSet};
pub use model::{
    DynModel, PanelModel, Presentation, Reach, Refusal, Region, STATE_LIMIT, Step, Via,
};
pub use preview::{Blocked, Composition, MemberState, Refused};
pub use projection::{
    CauseKindView, CauseView, EditorRowView, KeySourceView, KeymapProjection, ProjectNode,
    Projections, RouteView, SETTING_CROSS_ATTENTION, SETTING_THEME, SettingsProjection,
    SlotKeyView, SlotKeysView, SlotView, ThemeView, WORKSPACE_NUMBERS, WorkbenchNode,
    WorkspaceBrief, ZonesProjection,
};
pub use registry::{
    Entry, HOST_NAMES_IN_PLUGIN_NAMESPACES, HOST_NAMESPACES, Plugin, Registry, RegistryError,
    TITLE_MAX_CHARS,
};
pub use search::{
    CommandView, GroupSpec, HostSearch, KnownGroup, PanelView, RejectReason, Rejected,
    SearchAction, SearchCtx, SearchGroup, SearchItem, SearchProvider, SearchResults, SearchRow,
    SearchSection, UiCommand,
};
