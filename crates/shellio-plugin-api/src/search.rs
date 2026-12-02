//! Провайдер поиска (ADR-0008, «Уточнено в P1.7 (планирование): навигатор»): тип со снимком строк,
//! собственный тип запроса действия строки и сборка выдачи всех провайдеров реестра по группам.

use std::collections::BTreeSet;
use std::fmt;

use serde_json::Value;

use crate::intent::Intent;
use crate::projection::Projections;

/// Что провайдер видит при снимке: уже собранные проекции активного воркспейса на главном потоке
/// и то, чего в проекциях нет, — открытые панели рабочей области и команды хоста в момент
/// открытия палитры. Ревизия ядра — `projections.revision`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SearchCtx<'a> {
    pub projections: &'a Projections,
    /// Открытые панели рабочей области окна в порядке создания. На Home их нет.
    pub panels: &'a [PanelView],
    /// Команды хоста с названием в порядке выдачи.
    pub commands: &'a [CommandView],
}

impl<'a> SearchCtx<'a> {
    /// Снимок без панелей и команд.
    #[must_use]
    pub fn new(projections: &'a Projections) -> Self {
        Self {
            projections,
            panels: &[],
            commands: &[],
        }
    }
}

/// Открытая панель с хромом: навигатора здесь нет.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PanelView {
    /// Id панели проводной формы.
    pub id: String,
    pub plugin: String,
    pub title: String,
    /// Подпись места: «слева», «справа», «центр», «низ».
    pub place: String,
    /// Значок плагина панели.
    pub icon: String,
}

/// Команда хоста с названием: строка палитры, которую исполняет UI-команда закрытого списка.
#[derive(Clone, Debug, PartialEq)]
pub struct CommandView {
    /// Устойчивый местный id строки.
    pub id: String,
    pub title: String,
    pub detail: String,
    pub command: UiCommand,
    pub args: Option<Value>,
}

/// UI-команда хоста из закрытого списка: имя совпадает с именем действия keymap, исполняет её
/// тот же обработчик, что клавишу.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum UiCommand {
    ModeToggle,
    AppearanceCycle,
    AppearanceDark,
    AppearanceLight,
    ToggleNavigator,
    ToggleBottom,
    ToggleSide,
    LayoutSplit,
    PartNext,
    PanelClose,
    LayoutOnly,
    LayoutEqual,
    LayoutZoom,
    PanelSelect,
    AppQuit,
}

impl UiCommand {
    pub const ALL: [Self; 15] = [
        Self::ModeToggle,
        Self::AppearanceCycle,
        Self::AppearanceDark,
        Self::AppearanceLight,
        Self::ToggleNavigator,
        Self::ToggleBottom,
        Self::ToggleSide,
        Self::LayoutSplit,
        Self::PartNext,
        Self::PanelClose,
        Self::LayoutOnly,
        Self::LayoutEqual,
        Self::LayoutZoom,
        Self::PanelSelect,
        Self::AppQuit,
    ];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::ModeToggle => "mode.toggle",
            Self::AppearanceCycle => "ui.appearance.cycle",
            Self::AppearanceDark => "ui.appearance.dark",
            Self::AppearanceLight => "ui.appearance.light",
            Self::ToggleNavigator => "layout.toggle.navigator",
            Self::ToggleBottom => "layout.toggle.bottom",
            Self::ToggleSide => "layout.toggle.side",
            Self::LayoutSplit => "layout.split",
            Self::PartNext => "panel.move_part.next",
            Self::PanelClose => "panel.close",
            Self::LayoutOnly => "layout.only",
            Self::LayoutEqual => "layout.equal",
            Self::LayoutZoom => "layout.zoom",
            Self::PanelSelect => "panel.select",
            Self::AppQuit => "app.quit",
        }
    }

    /// UI-команда по имени. `None` — имени в закрытом списке нет.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|command| command.name() == name)
    }
}

/// Известная группа выдачи в порядке прототипа.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum KnownGroup {
    Sessions,
    Projects,
    Commands,
    Workbenches,
    Workspaces,
    Panels,
    Files,
    Reviews,
}

impl KnownGroup {
    pub const ALL: [Self; 8] = [
        Self::Sessions,
        Self::Projects,
        Self::Commands,
        Self::Workbenches,
        Self::Workspaces,
        Self::Panels,
        Self::Files,
        Self::Reviews,
    ];

    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Sessions => "sessions",
            Self::Projects => "projects",
            Self::Commands => "commands",
            Self::Workbenches => "workbenches",
            Self::Workspaces => "workspaces",
            Self::Panels => "panels",
            Self::Files => "files",
            Self::Reviews => "reviews",
        }
    }

    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::Sessions => "Сессии",
            Self::Projects => "Проекты",
            Self::Commands => "Команды",
            Self::Workbenches => "Рабочие области",
            Self::Workspaces => "Воркспейсы",
            Self::Panels => "Панели",
            Self::Files => "Файлы",
            Self::Reviews => "Ревью",
        }
    }
}

/// Новая группа провайдера: стабильный id и подпись. В выдаче стоит после известных.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupSpec {
    pub id: &'static str,
    pub title: &'static str,
}

/// Группа строки: известная или новая по id из [`SearchProvider::groups`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchGroup {
    Known(KnownGroup),
    New(&'static str),
}

/// Действие строки: запрос, который хост переводит в команду ядра.
#[derive(Clone, Debug, PartialEq)]
pub enum SearchAction {
    /// Намерение закрытого списка: `args` — поля его команды объектом JSON. Хост переводит его
    /// тем же путём, что намерение вида, и сам выбирает область.
    Core { intent: Intent, args: Value },
    /// UI-команда хоста из закрытого списка с аргументами её действия keymap.
    Ui {
        command: UiCommand,
        args: Option<Value>,
    },
    /// Открыть панель плагина `plugin` с контекстом `args`.
    OpenPanel { plugin: String, args: Option<Value> },
}

/// Строка провайдера. `id` местный: пространство `<провайдер>:<id>` добавляет сборка выдачи.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchItem {
    pub group: SearchGroup,
    pub id: String,
    pub title: String,
    pub detail: String,
    /// Имя значка набора прототипа, как у манифеста.
    pub icon: String,
    pub action: SearchAction,
}

/// Провайдер поиска. Снимок зовётся на главном потоке из готовых проекций, без ввода-вывода.
pub trait SearchProvider: Send + Sync + 'static {
    /// Новые группы провайдера. Строка с новой группой вне этого списка в выдачу не попадает.
    fn groups(&self) -> &'static [GroupSpec] {
        &[]
    }

    fn snapshot(&self, ctx: &SearchCtx<'_>) -> Vec<SearchItem>;
}

/// Провайдер хоста: регистрируется в реестре вместе с записями плагинов под собственным id.
pub struct HostSearch {
    pub(crate) id: &'static str,
    pub(crate) provider: Box<dyn SearchProvider>,
}

impl HostSearch {
    pub fn new(id: &'static str, provider: impl SearchProvider) -> Self {
        Self {
            id,
            provider: Box::new(provider),
        }
    }
}

impl fmt::Debug for HostSearch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostSearch")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// Зарегистрированный провайдер: id — id плагина или имя провайдера хоста.
pub(crate) struct Registered {
    pub(crate) id: String,
    pub(crate) provider: Box<dyn SearchProvider>,
}

impl fmt::Debug for Registered {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Registered")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// Строка выдачи: id в пространстве `<провайдер>:<id>`.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchRow {
    pub id: String,
    pub provider: String,
    pub title: String,
    pub detail: String,
    pub icon: String,
    pub action: SearchAction,
}

/// Непустая группа выдачи со строками всех её провайдеров в порядке регистрации.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchSection {
    pub id: String,
    pub title: String,
    pub rows: Vec<SearchRow>,
}

/// Почему строка провайдера не вошла в выдачу.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RejectReason {
    /// Местный id пустой.
    EmptyId,
    /// Местный id уже встречался в снимке этого провайдера.
    DuplicateId,
    /// Новая группа строки не объявлена провайдером.
    UnknownGroup,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rejected {
    pub provider: String,
    pub id: String,
    pub reason: RejectReason,
}

/// Выдача провайдеров: известные группы в порядке прототипа, затем новые в порядке регистрации.
/// Пустых групп нет.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SearchResults {
    pub sections: Vec<SearchSection>,
    /// Отброшенные строки: хост пишет их в диагностику.
    pub rejected: Vec<Rejected>,
}

impl SearchResults {
    #[must_use]
    pub fn section(&self, id: &str) -> Option<&SearchSection> {
        self.sections.iter().find(|section| section.id == id)
    }

    /// Строка по id пространства `<провайдер>:<id>`.
    #[must_use]
    pub fn row(&self, id: &str) -> Option<&SearchRow> {
        self.sections
            .iter()
            .flat_map(|section| &section.rows)
            .find(|row| row.id == id)
    }
}

/// Новые группы провайдеров в порядке первой регистрации.
pub(crate) fn new_groups(providers: &[Registered]) -> Vec<GroupSpec> {
    let mut groups = Vec::<GroupSpec>::new();
    for spec in providers
        .iter()
        .flat_map(|registered| registered.provider.groups())
    {
        if !groups.iter().any(|known| known.id == spec.id) {
            groups.push(*spec);
        }
    }
    groups
}

pub(crate) fn collect(providers: &[Registered], ctx: &SearchCtx<'_>) -> SearchResults {
    let known = KnownGroup::ALL.len();
    let new = new_groups(providers);
    let mut sections = KnownGroup::ALL
        .iter()
        .map(|group| (group.id(), group.title()))
        .chain(new.iter().map(|spec| (spec.id, spec.title)))
        .map(|(id, title)| SearchSection {
            id: id.to_owned(),
            title: title.to_owned(),
            rows: Vec::new(),
        })
        .collect::<Vec<_>>();
    let mut rejected = Vec::new();

    for Registered { id, provider } in providers {
        let declared = provider.groups();
        let mut seen = BTreeSet::new();
        for item in provider.snapshot(ctx) {
            let mut reject = |reason| {
                rejected.push(Rejected {
                    provider: id.clone(),
                    id: item.id.clone(),
                    reason,
                });
            };
            if item.id.is_empty() {
                reject(RejectReason::EmptyId);
                continue;
            }
            let slot = match item.group {
                SearchGroup::Known(group) => KnownGroup::ALL.iter().position(|&one| one == group),
                SearchGroup::New(group) => declared
                    .iter()
                    .any(|spec| spec.id == group)
                    .then(|| new.iter().position(|spec| spec.id == group))
                    .flatten()
                    .map(|index| known + index),
            };
            let Some(slot) = slot else {
                reject(RejectReason::UnknownGroup);
                continue;
            };
            if !seen.insert(item.id.clone()) {
                reject(RejectReason::DuplicateId);
                continue;
            }
            sections[slot].rows.push(SearchRow {
                id: format!("{id}:{}", item.id),
                provider: id.clone(),
                title: item.title,
                detail: item.detail,
                icon: item.icon,
                action: item.action,
            });
        }
    }

    sections.retain(|section| !section.rows.is_empty());
    SearchResults { sections, rejected }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::fake::{Fake, VARIANTS, manifest_with};
    use crate::id::PluginIdError;
    use crate::registry::{Entry, Registry, RegistryError};

    /// Выдача реестра по проекциям ревизии 7.
    fn search(registry: &Registry) -> SearchResults {
        let projections = Projections {
            revision: 7,
            ..Projections::default()
        };
        registry.search(&SearchCtx::new(&projections))
    }

    const DEMO: GroupSpec = GroupSpec {
        id: "demo",
        title: "Демо",
    };

    struct Rows {
        groups: &'static [GroupSpec],
        rows: Vec<(SearchGroup, &'static str)>,
    }

    impl SearchProvider for Rows {
        fn groups(&self) -> &'static [GroupSpec] {
            self.groups
        }

        fn snapshot(&self, ctx: &SearchCtx<'_>) -> Vec<SearchItem> {
            self.rows
                .iter()
                .map(|&(group, id)| SearchItem {
                    group,
                    id: id.to_owned(),
                    title: format!("{id} r{}", ctx.projections.revision),
                    detail: String::new(),
                    icon: "cmd".to_owned(),
                    action: SearchAction::OpenPanel {
                        plugin: "fake".to_owned(),
                        args: Some(json!({"row": id})),
                    },
                })
                .collect()
        }
    }

    fn rows(groups: &'static [GroupSpec], rows: &[(SearchGroup, &'static str)]) -> Rows {
        Rows {
            groups,
            rows: rows.to_vec(),
        }
    }

    fn plugin(id: &'static str) -> Entry {
        Entry::new(
            Fake::with_manifest(manifest_with(|manifest| {
                manifest.id = id;
                manifest.commands = &[];
                manifest.keymap = &[];
            })),
            VARIANTS,
        )
    }

    fn ids(section: &SearchSection) -> Vec<&str> {
        section.rows.iter().map(|row| row.id.as_str()).collect()
    }

    const PROJECTS: SearchGroup = SearchGroup::Known(KnownGroup::Projects);
    const PANELS: SearchGroup = SearchGroup::Known(KnownGroup::Panels);

    #[test]
    fn known_groups_follow_the_prototype_order() {
        let ids: Vec<&str> = KnownGroup::ALL.iter().map(|group| group.id()).collect();
        assert_eq!(
            ids,
            [
                "sessions",
                "projects",
                "commands",
                "workbenches",
                "workspaces",
                "panels",
                "files",
                "reviews"
            ]
        );
        let titles: Vec<&str> = KnownGroup::ALL.iter().map(|group| group.title()).collect();
        assert_eq!(
            titles,
            [
                "Сессии",
                "Проекты",
                "Команды",
                "Рабочие области",
                "Воркспейсы",
                "Панели",
                "Файлы",
                "Ревью"
            ]
        );
    }

    #[test]
    fn ui_commands_are_a_closed_list_of_keymap_names() {
        let names: BTreeSet<&str> = UiCommand::ALL
            .iter()
            .map(|command| command.name())
            .collect();
        assert_eq!(names.len(), UiCommand::ALL.len(), "имена не повторяются");
        for command in UiCommand::ALL {
            assert_eq!(UiCommand::from_name(command.name()), Some(command));
        }
        assert_eq!(UiCommand::from_name("panel.open.terminal"), None);
        assert_eq!(UiCommand::from_name("project.open"), None);
        let projections = Projections::default();
        let ctx = SearchCtx::new(&projections);
        assert!(ctx.panels.is_empty() && ctx.commands.is_empty());
    }

    /// Новый провайдер добавляется одной регистрацией вместе с плагином: реестр без провайдеров
    /// хоста отдаёт его строки в его новой группе.
    #[test]
    fn plugin_entry_registers_its_provider() {
        let registry = Registry::build(vec![
            plugin("terminal"),
            plugin("notes").with_search(rows(&[DEMO], &[(SearchGroup::New("demo"), "first")])),
        ])
        .unwrap();
        assert_eq!(registry.providers().collect::<Vec<_>>(), ["notes"]);
        assert_eq!(registry.search_groups(), [DEMO]);

        let results = search(&registry);
        assert!(results.rejected.is_empty());
        assert_eq!(results.sections.len(), 1);
        let demo = results.section("demo").unwrap();
        assert_eq!(demo.title, "Демо");
        let row = results.row("notes:first").unwrap();
        assert_eq!(demo.rows, std::slice::from_ref(row));
        assert_eq!(row.provider, "notes");
        assert_eq!(row.title, "first r7");
        assert_eq!(
            row.action,
            SearchAction::OpenPanel {
                plugin: "fake".to_owned(),
                args: Some(json!({"row": "first"})),
            }
        );

        let none = Registry::build(vec![plugin("terminal")]).unwrap();
        assert_eq!(none.providers().count(), 0);
        assert_eq!(search(&none), SearchResults::default());
    }

    #[test]
    fn groups_merge_providers_in_order_and_hide_empty() {
        let registry = Registry::build_with(
            vec![
                plugin("notes").with_search(rows(
                    &[DEMO],
                    &[
                        (SearchGroup::New("demo"), "a"),
                        (PROJECTS, "p"),
                        (SearchGroup::New("demo"), "b"),
                    ],
                )),
                plugin("tasks").with_search(rows(
                    &[
                        GroupSpec {
                            id: "tasks",
                            title: "Задачи",
                        },
                        DEMO,
                    ],
                    &[(SearchGroup::New("demo"), "a"), (PANELS, "x")],
                )),
            ],
            vec![
                HostSearch::new("project", rows(&[], &[(PROJECTS, "1"), (PROJECTS, "2")])),
                HostSearch::new("panel", rows(&[], &[(PANELS, "1")])),
            ],
        )
        .unwrap();
        assert_eq!(
            registry.providers().collect::<Vec<_>>(),
            ["project", "panel", "notes", "tasks"]
        );

        let results = search(&registry);
        assert!(results.rejected.is_empty());
        let order: Vec<&str> = results.sections.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(
            order,
            ["projects", "panels", "demo"],
            "пустая «Задачи» скрыта"
        );
        assert_eq!(
            ids(results.section("projects").unwrap()),
            ["project:1", "project:2", "notes:p"]
        );
        assert_eq!(
            ids(results.section("panels").unwrap()),
            ["panel:1", "tasks:x"]
        );
        assert_eq!(
            ids(results.section("demo").unwrap()),
            ["notes:a", "notes:b", "tasks:a"],
            "одинаковый местный id разных провайдеров не совпадает"
        );
    }

    #[test]
    fn rows_outside_the_contract_are_rejected() {
        let registry = Registry::build(vec![
            plugin("notes").with_search(rows(
                &[DEMO],
                &[
                    (PROJECTS, "p"),
                    (PROJECTS, ""),
                    (SearchGroup::New("other"), "o"),
                    (PANELS, "p"),
                ],
            )),
            plugin("tasks").with_search(rows(&[], &[(SearchGroup::New("demo"), "foreign")])),
        ])
        .unwrap();
        let results = search(&registry);
        assert_eq!(ids(&results.sections[0]), ["notes:p"]);
        assert_eq!(results.sections.len(), 1);
        let rejected = |provider: &str, id: &str, reason| Rejected {
            provider: provider.to_owned(),
            id: id.to_owned(),
            reason,
        };
        assert_eq!(
            results.rejected,
            [
                rejected("notes", "", RejectReason::EmptyId),
                rejected("notes", "o", RejectReason::UnknownGroup),
                rejected("notes", "p", RejectReason::DuplicateId),
                rejected("tasks", "foreign", RejectReason::UnknownGroup),
            ],
            "группа другого провайдера без своего объявления не принимается"
        );
    }

    #[test]
    fn provider_ids_are_unique_plugin_ids() {
        let empty = || rows(&[], &[]);
        assert_eq!(
            Registry::build_with(
                vec![plugin("project").with_search(empty())],
                vec![HostSearch::new("project", empty())]
            )
            .unwrap_err(),
            RegistryError::DuplicateProvider {
                provider: "project".to_owned()
            }
        );
        assert_eq!(
            Registry::build_with(
                Vec::new(),
                vec![
                    HostSearch::new("panel", empty()),
                    HostSearch::new("panel", empty())
                ]
            )
            .unwrap_err(),
            RegistryError::DuplicateProvider {
                provider: "panel".to_owned()
            }
        );
        assert_eq!(
            Registry::build_with(Vec::new(), vec![HostSearch::new("Bad Id", empty())]).unwrap_err(),
            RegistryError::ProviderId {
                provider: "Bad Id".to_owned(),
                error: PluginIdError::InvalidChar { ch: 'B' },
            }
        );
        Registry::build_with(
            vec![plugin("project")],
            vec![HostSearch::new("project", empty())],
        )
        .unwrap();
    }

    #[test]
    fn new_group_is_declared_once_with_one_title() {
        let refused = |first: &'static [GroupSpec], second: &'static [GroupSpec]| {
            Registry::build(vec![
                plugin("notes").with_search(rows(first, &[])),
                plugin("tasks").with_search(rows(second, &[])),
            ])
            .unwrap_err()
        };
        let id = |provider: &str, group: &str| RegistryError::SearchGroupId {
            provider: provider.to_owned(),
            group: group.to_owned(),
        };
        let title = |provider: &str, group: &str| RegistryError::SearchGroupTitle {
            provider: provider.to_owned(),
            group: group.to_owned(),
        };
        const fn group(id: &'static str, title: &'static str) -> GroupSpec {
            GroupSpec { id, title }
        }

        const KNOWN: &[GroupSpec] = &[group("projects", "Мои проекты")];
        const BAD: &[GroupSpec] = &[group("Демо", "Демо")];
        const TWICE: &[GroupSpec] = &[DEMO, DEMO];
        const EMPTY: &[GroupSpec] = &[group("demo", " ")];
        const PADDED: &[GroupSpec] = &[group("demo", "Демо ")];
        const OTHER: &[GroupSpec] = &[group("demo", "Демонстрация")];
        assert_eq!(refused(KNOWN, &[]), id("notes", "projects"));
        assert_eq!(refused(BAD, &[]), id("notes", "Демо"));
        assert_eq!(refused(&[], TWICE), id("tasks", "demo"));
        assert_eq!(refused(EMPTY, &[]), title("notes", "demo"));
        assert_eq!(refused(PADDED, &[]), title("notes", "demo"));
        assert_eq!(refused(&[DEMO], OTHER), title("tasks", "demo"));

        let shared = Registry::build(vec![
            plugin("notes").with_search(rows(&[DEMO], &[])),
            plugin("tasks").with_search(rows(&[DEMO], &[])),
        ])
        .unwrap();
        assert_eq!(shared.search_groups(), [DEMO]);
    }

    #[test]
    fn registry_with_providers_is_shared_between_threads() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Registry>();
        assert_send_sync::<HostSearch>();
    }
}
