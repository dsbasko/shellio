//! Проекции хоста для вида плагина и провайдера поиска (ADR-0008, «Уточнено в P1.7 (планирование):
//! навигатор», «Проекции `ViewCtx`»): дерево областей одного воркспейса с текущим убранным проектом,
//! маршрут, краткая сводка воркспейсов и причины проектов этого воркспейса.
//!
//! Типы собственные: `shellio-plugin-api` от ядра не зависит, id идут строкой проводной формы, как
//! в `args` намерения. Проекцию собирает хост по зеркалу ядра на его ревизии.

use std::path::PathBuf;

use serde_json::{Value, json};

/// Наибольший номер воркспейса с клавишей `Cmd-<n>`.
pub const WORKSPACE_NUMBERS: usize = 9;

/// Проекции одного воркспейса на ревизии ядра.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Projections {
    /// Ревизия ядра, по которой собраны проекции.
    pub revision: u64,
    /// Воркспейс проекций: воркспейс панели вида.
    pub workspace: String,
    /// Маршрут окна. `None` — окно в другом воркспейсе.
    pub route: Option<RouteView>,
    /// Проекты воркспейса в порядке `query.tree`: участники списка по позиции, затем проекты вне
    /// списка по имени. Убранных здесь нет.
    pub projects: Vec<ProjectNode>,
    /// Убранный проект открытой рабочей области: дерево его не содержит, а строка «Убран»
    /// навигатора и заголовок окна показывают, пока область открыта.
    pub removed_current: Option<ProjectNode>,
    /// Все неудалённые воркспейсы по порядку: только имя, номер, число проектов и число причин
    /// внимания.
    pub workspaces: Vec<WorkspaceBrief>,
    /// Причины проектов этого воркспейса. Связанные проекты — только id.
    pub causes: Vec<CauseView>,
    /// Ревизия каталога: ревизия ядра, на которой данные `query.catalog` этого воркспейса менялись
    /// последний раз, включая убранные проекты и время открытия, которых в дереве нет. Страница
    /// каталога старее неё устарела ([`crate::CatalogPage::is_stale`]): вид читает её заново.
    pub catalog: u64,
}

impl Projections {
    /// То же содержимое на другой ревизии: вид получает новую проекцию, только когда содержимое
    /// изменилось.
    #[must_use]
    pub fn same_data(&self, other: &Self) -> bool {
        let Self {
            revision: _,
            workspace,
            route,
            projects,
            removed_current,
            workspaces,
            causes,
            catalog,
        } = self;
        *workspace == other.workspace
            && *route == other.route
            && *projects == other.projects
            && *removed_current == other.removed_current
            && *workspaces == other.workspaces
            && *causes == other.causes
            && *catalog == other.catalog
    }

    /// Проект по id среди проектов дерева и текущего убранного.
    #[must_use]
    pub fn project(&self, id: &str) -> Option<&ProjectNode> {
        self.projects
            .iter()
            .chain(&self.removed_current)
            .find(|project| project.id == id)
    }

    /// Проект маршрута: открытый проект окна в этом воркспейсе.
    #[must_use]
    pub fn current(&self) -> Option<&ProjectNode> {
        match self.route.as_ref()? {
            RouteView::Home => None,
            RouteView::Workbench { project, .. } => self.project(project),
        }
    }
}

/// Маршрут окна в воркспейсе проекций.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RouteView {
    /// Home воркспейса: рабочая область не открыта.
    Home,
    /// Открыта рабочая область `workbench` проекта `project`.
    Workbench { project: String, workbench: String },
}

/// Проект дерева.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectNode {
    pub id: String,
    pub title: String,
    /// Позиция в списке воркспейса. `None` — проект вне списка.
    pub list_position: Option<u32>,
    /// Время последнего открытия в миллисекундах эпохи Unix.
    pub last_opened_at: Option<i64>,
    /// Пути корней по порядку `query.tree`.
    pub roots: Vec<PathBuf>,
    /// Рабочие области по порядку `query.tree`.
    pub workbenches: Vec<WorkbenchNode>,
}

/// Рабочая область проекта.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkbenchNode {
    pub id: String,
    pub title: String,
}

/// Строка сводки воркспейсов.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceBrief {
    pub id: String,
    pub title: String,
    /// Номер `Cmd-<n>`: место среди неудалённых воркспейсов, не дальше [`WORKSPACE_NUMBERS`].
    pub number: Option<u8>,
    /// Зарегистрированные проекты без убранных.
    pub projects: u32,
    /// Число причин внимания, без имён.
    pub attention: u32,
    /// Активный воркспейс окна.
    pub active: bool,
}

/// Вид причины. Значения те же, что у `query.causes`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CauseKindView {
    Assignment,
    ExternalWrite,
    AgentWaiting,
    RunFailed,
    LiveSession,
}

impl CauseKindView {
    /// Причина внимания, а не препятствие.
    #[must_use]
    pub const fn is_attention(self) -> bool {
        match self {
            Self::AgentWaiting | Self::RunFailed => true,
            Self::Assignment | Self::ExternalWrite | Self::LiveSession => false,
        }
    }
}

/// Причина проекта воркспейса.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CauseView {
    pub id: String,
    pub kind: CauseKindView,
    pub project: String,
    pub title: String,
    /// Связанные проекты по id: они могут лежать в другом воркспейсе, имён здесь нет.
    pub related: Vec<String>,
}

/// Полное имя параметра выбора оформления в `settings.toml` и в `args` намерения `settings.set`.
pub const SETTING_THEME: &str = "appearance.theme";
/// Полное имя параметра «Показывать внимание других воркспейсов».
pub const SETTING_CROSS_ATTENTION: &str = "workspaces.cross_attention";

/// Выбор оформления действующих настроек.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ThemeView {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeView {
    /// Значение параметра [`SETTING_THEME`]: то же, что в файле и в `config set`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
}

/// Проекция значений настроек (ADR-0008, «Уточнено в P1.8 (планирование): настройки»): снимок
/// службы настроек. Одна на приложение, обновляется по снимку службы; без снимка — умолчания.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SettingsProjection {
    /// Версия снимка службы в пределах процесса владельца.
    pub version: u64,
    pub theme: ThemeView,
    pub cross_attention: bool,
}

impl SettingsProjection {
    /// `args` намерения `settings.set` для параметра `key` со значением `value` — значением TOML
    /// параметра.
    #[must_use]
    pub fn set_args(key: &str, value: Value) -> Value {
        json!({ "key": key, "value": value })
    }
}

/// Проекция видимости зон рабочей области панели (ADR-0008, «Уточнено в P1.8 (планирование):
/// настройки»): то, что переключает действие `layout.toggle.*` с той же целью. Обновляется по
/// событию раскладки и следует за переносом панели. У тела без рабочей области (Home) — все зоны
/// скрыты.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ZonesProjection {
    /// Левая зона: цель `layout.toggle.navigator`.
    pub left: bool,
    /// Цель `layout.toggle.right`.
    pub right: bool,
    /// Цель `layout.toggle.bottom`.
    pub bottom: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_set_args_carry_the_key_and_the_toml_value() {
        assert_eq!(
            SettingsProjection::set_args(SETTING_CROSS_ATTENTION, json!(true)),
            json!({"key": "workspaces.cross_attention", "value": true})
        );
        let names: Vec<&str> = [ThemeView::System, ThemeView::Light, ThemeView::Dark]
            .into_iter()
            .map(ThemeView::as_str)
            .collect();
        assert_eq!(names, ["system", "light", "dark"]);
        assert_eq!(
            SettingsProjection::default(),
            SettingsProjection {
                version: 0,
                theme: ThemeView::System,
                cross_attention: false,
            }
        );
    }

    fn node(id: &str) -> ProjectNode {
        ProjectNode {
            id: id.to_owned(),
            title: id.to_uppercase(),
            list_position: None,
            last_opened_at: None,
            roots: Vec::new(),
            workbenches: Vec::new(),
        }
    }

    #[test]
    fn current_is_found_among_tree_and_removed() {
        let mut projections = Projections {
            projects: vec![node("p1")],
            removed_current: Some(node("p2")),
            route: Some(RouteView::Workbench {
                project: "p2".to_owned(),
                workbench: "w1".to_owned(),
            }),
            ..Projections::default()
        };
        assert_eq!(projections.current().map(|p| p.id.as_str()), Some("p2"));
        assert_eq!(projections.project("p1").map(|p| p.id.as_str()), Some("p1"));
        assert!(projections.project("p3").is_none());

        projections.route = Some(RouteView::Home);
        assert!(projections.current().is_none());
        projections.route = None;
        assert!(projections.current().is_none());
    }

    #[test]
    fn same_data_ignores_only_the_revision() {
        let base = Projections {
            revision: 1,
            projects: vec![node("p1")],
            ..Projections::default()
        };
        let later = Projections {
            revision: 2,
            ..base.clone()
        };
        assert!(base.same_data(&later));
        assert_ne!(base, later);
        let renamed = Projections {
            projects: vec![ProjectNode {
                title: "другое".to_owned(),
                ..node("p1")
            }],
            ..later.clone()
        };
        assert!(!later.same_data(&renamed));
    }

    #[test]
    fn attention_kinds_are_the_two_signals() {
        let attention: Vec<CauseKindView> = [
            CauseKindView::Assignment,
            CauseKindView::ExternalWrite,
            CauseKindView::AgentWaiting,
            CauseKindView::RunFailed,
            CauseKindView::LiveSession,
        ]
        .into_iter()
        .filter(|kind| kind.is_attention())
        .collect();
        assert_eq!(
            attention,
            [CauseKindView::AgentWaiting, CauseKindView::RunFailed]
        );
    }
}
