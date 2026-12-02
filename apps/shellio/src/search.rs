//! Провайдеры поиска хоста P1.7 (ADR-0008 и ADR-0010, «Уточнено в P1.7 (планирование):
//! навигатор»): проекты, рабочие области, воркспейсы, панели и команды. Они регистрируются в
//! реестре тем же способом, что провайдеры плагинов, и читают только [`SearchCtx`].
//!
//! Область: активный воркспейс отдаёт все свои проекты, включая вне списка, их рабочие области и
//! панели окна; другие воркспейсы — только названия для перехода.

use serde_json::{Value, json};
use shellio_keymap::GoCandidate;
use shellio_plugin_api::{
    HostSearch, Intent, KnownGroup, Manifest, Projections, Registry, SearchAction, SearchCtx,
    SearchGroup, SearchItem, SearchProvider, SearchResults, SearchRow, UiCommand,
};

use crate::palette_source::{self, Facts, SESSION_PLUGINS};
use crate::switcher::repos_word;

/// Значок строк проектов и воркспейсов (прототип `overlays.js:220`, `:222`).
const FOLDER_ICON: &str = "folder";
/// Значок строк рабочих областей (прототип `overlays.js:221`).
const BRANCH_ICON: &str = "branch";
/// Значок строк команд (прототип `overlays.js:189`–`:205`).
const COMMAND_ICON: &str = "cmd";

/// Ids провайдеров хоста: первая часть id строки выдачи.
pub const PROJECT: &str = "project";
pub const WORKBENCH: &str = "workbench";
pub const WORKSPACE: &str = "workspace";
pub const PANEL: &str = "panel";
pub const COMMAND: &str = "command";

/// Провайдеры хоста в порядке регистрации. Строки «Открыть: <плагин>» провайдер панелей берёт из
/// манифестов `plugins` продуктового списка.
#[must_use]
pub fn providers(plugins: &[&'static Manifest]) -> Vec<HostSearch> {
    vec![
        HostSearch::new(PROJECT, Projects),
        HostSearch::new(WORKBENCH, Workbenches),
        HostSearch::new(WORKSPACE, Workspaces),
        HostSearch::new(
            PANEL,
            Panels {
                plugins: plugins.to_vec(),
            },
        ),
        HostSearch::new(COMMAND, Commands),
    ]
}

/// Проекты активного воркспейса: участники списка и вне списка, убранных нет.
struct Projects;

impl SearchProvider for Projects {
    fn snapshot(&self, ctx: &SearchCtx<'_>) -> Vec<SearchItem> {
        ctx.projections
            .projects
            .iter()
            .map(|project| SearchItem {
                group: SearchGroup::Known(KnownGroup::Projects),
                id: project.id.clone(),
                title: project.title.clone(),
                detail: format!(
                    "{}{}",
                    repos_word(project.roots.len()),
                    if project.list_position.is_some() {
                        ""
                    } else {
                        ", вне списка"
                    }
                ),
                icon: FOLDER_ICON.to_owned(),
                action: SearchAction::Core {
                    intent: Intent::ProjectOpen,
                    args: json!({ "project": project.id }),
                },
            })
            .collect()
    }
}

/// Рабочие области проектов активного воркспейса. Подпись — проект: ветки у продукта P1.7 нет.
struct Workbenches;

impl SearchProvider for Workbenches {
    fn snapshot(&self, ctx: &SearchCtx<'_>) -> Vec<SearchItem> {
        ctx.projections
            .projects
            .iter()
            .flat_map(|project| {
                project.workbenches.iter().map(|workbench| SearchItem {
                    group: SearchGroup::Known(KnownGroup::Workbenches),
                    id: workbench.id.clone(),
                    title: workbench.title.clone(),
                    detail: project.title.clone(),
                    icon: BRANCH_ICON.to_owned(),
                    action: SearchAction::Core {
                        intent: Intent::WorkbenchOpen,
                        args: json!({ "workbench": workbench.id }),
                    },
                })
            })
            .collect()
    }
}

/// Другие воркспейсы: только название для перехода.
struct Workspaces;

impl SearchProvider for Workspaces {
    fn snapshot(&self, ctx: &SearchCtx<'_>) -> Vec<SearchItem> {
        ctx.projections
            .workspaces
            .iter()
            .filter(|workspace| workspace.id != ctx.projections.workspace)
            .map(|workspace| SearchItem {
                group: SearchGroup::Known(KnownGroup::Workspaces),
                id: workspace.id.clone(),
                title: workspace.title.clone(),
                detail: "перейти в воркспейс".to_owned(),
                icon: FOLDER_ICON.to_owned(),
                action: SearchAction::Core {
                    intent: Intent::WorkspaceFocus,
                    args: json!({ "workspace": workspace.id }),
                },
            })
            .collect()
    }
}

/// Открытые панели окна без панелей с сессией, затем «Открыть: <плагин>» по реестру.
struct Panels {
    plugins: Vec<&'static Manifest>,
}

impl SearchProvider for Panels {
    fn snapshot(&self, ctx: &SearchCtx<'_>) -> Vec<SearchItem> {
        let open = ctx
            .panels
            .iter()
            .filter(|panel| !SESSION_PLUGINS.contains(&panel.plugin.as_str()))
            .map(|panel| SearchItem {
                group: SearchGroup::Known(KnownGroup::Panels),
                id: panel.id.clone(),
                title: panel.title.clone(),
                detail: format!("панель · {}", panel.place),
                icon: panel.icon.clone(),
                action: SearchAction::Ui {
                    command: UiCommand::PanelSelect,
                    args: Some(json!({ "panel": panel.id })),
                },
            });
        let plugins = self.plugins.iter().map(|manifest| SearchItem {
            group: SearchGroup::Known(KnownGroup::Panels),
            id: format!("open.{}", manifest.id),
            title: format!("Открыть: {}", manifest.title),
            detail: String::new(),
            icon: manifest.icon.to_owned(),
            action: SearchAction::OpenPanel {
                plugin: manifest.id.to_owned(),
                args: None,
            },
        });
        open.chain(plugins).collect()
    }
}

/// Команды хоста с названием в порядке выдачи.
struct Commands;

impl SearchProvider for Commands {
    fn snapshot(&self, ctx: &SearchCtx<'_>) -> Vec<SearchItem> {
        ctx.commands
            .iter()
            .map(|command| SearchItem {
                group: SearchGroup::Known(KnownGroup::Commands),
                id: command.id.clone(),
                title: command.title.clone(),
                detail: command.detail.clone(),
                icon: COMMAND_ICON.to_owned(),
                action: SearchAction::Ui {
                    command: command.command,
                    args: command.args.clone(),
                },
            })
            .collect()
    }
}

/// Выдача всех провайдеров реестра по проекциям активного воркспейса `projections` и по сцене
/// палитры `facts`: панели и команды хоста собираются в момент открытия.
pub fn results(
    registry: &Registry,
    projections: &shellio_plugin_api::Projections,
    facts: &Facts<'_>,
) -> SearchResults {
    let panels = palette_source::search_panels(facts);
    let commands = palette_source::search_commands(facts);
    registry.search(&SearchCtx {
        projections,
        panels: &panels,
        commands: &commands,
    })
}

/// Сколько недавно открытых проектов палитра показывает в «Всё» без запроса (прототип
/// `overlays.js:219`).
const NEAR_PROJECTS: usize = 5;

/// Id категории палитры группы выдачи: у известных — id прототипа (`overlays.js:136`), у новых —
/// их стабильный id.
fn category_id(section: &str) -> &str {
    match KnownGroup::ALL
        .into_iter()
        .find(|group| group.id() == section)
    {
        Some(KnownGroup::Sessions) => "sess",
        Some(KnownGroup::Projects) => "prj",
        Some(KnownGroup::Commands) => shellio_keymap::PALETTE_COMMANDS,
        Some(KnownGroup::Workbenches) => "proj",
        Some(KnownGroup::Workspaces) => "ws",
        Some(KnownGroup::Panels) => shellio_keymap::PALETTE_PANELS,
        Some(KnownGroup::Files) => "file",
        Some(KnownGroup::Reviews) => "mr",
        None => section,
    }
}

/// Действие keymap и аргументы строки выдачи: тот же обработчик, что клавиша. `Core` — имя
/// намерения, `Ui` — имя UI-команды, `OpenPanel` — `panel.open.<плагин>` с контекстом.
pub fn row_action(action: &SearchAction) -> (String, Option<Value>) {
    match action {
        SearchAction::Core { intent, args } => (intent.name().to_owned(), Some(args.clone())),
        SearchAction::Ui { command, args } => (command.name().to_owned(), args.clone()),
        SearchAction::OpenPanel { plugin, args } => (format!("panel.open.{plugin}"), args.clone()),
    }
}

/// Строки, которые «Всё» без запроса не показывает (прототип `near` и `QUIET`, `overlays.js:219`,
/// `:222`, `:230`): проекты, кроме пяти недавно открытых, другие воркспейсы, файлы, ревью и новые
/// группы провайдеров. Запрос и категория группы их находят.
fn quiet_rows(
    results: &SearchResults,
    projections: &Projections,
) -> std::collections::HashSet<String> {
    let mut recent: Vec<(i64, &str)> = projections
        .projects
        .iter()
        .filter_map(|project| Some((project.last_opened_at?, project.id.as_str())))
        .collect();
    recent.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    let near: std::collections::HashSet<String> = recent
        .into_iter()
        .take(NEAR_PROJECTS)
        .map(|(_, id)| format!("{PROJECT}:{id}"))
        .collect();
    let loud = [
        KnownGroup::Sessions,
        KnownGroup::Commands,
        KnownGroup::Workbenches,
        KnownGroup::Panels,
    ];
    results
        .sections
        .iter()
        .flat_map(|section| {
            let projects = section.id == KnownGroup::Projects.id();
            let quiet = !projects && loud.iter().all(|group| group.id() != section.id);
            section
                .rows
                .iter()
                .filter(|row| {
                    if projects {
                        !near.contains(&row.id)
                    } else {
                        quiet
                    }
                })
                .map(|row| row.id.clone())
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Источник палитры из выдачи провайдеров `results`: группы выдачи в её порядке, строки с id
/// пространства провайдера. Строки команд хоста берут подпись клавиши у списков P1.6 `lists`
/// по своему местному id; действия панели с фокусом идут в «Команды» после закреплённых, как
/// `own` прототипа (`overlays.js:205`): они не строки провайдера.
pub fn palette_source(
    results: &SearchResults,
    projections: &Projections,
    lists: palette_source::Lists,
) -> shellio_keymap::PaletteSource {
    let quiet = quiet_rows(results, projections);
    let pinned: Vec<&str> = lists.pinned.iter().map(|row| row.id.as_str()).collect();
    let keyed = |local: &str| {
        lists
            .pinned
            .iter()
            .chain(&lists.commands)
            .find(|candidate| candidate.id == local)
    };
    let sections = results
        .sections
        .iter()
        .map(|section| {
            let mut rows: Vec<shellio_keymap::Candidate> = section
                .rows
                .iter()
                .map(|row| {
                    let (action, args) = row_action(&row.action);
                    let local = (row.provider == COMMAND)
                        .then(|| row.id.strip_prefix(&format!("{COMMAND}:")))
                        .flatten();
                    let key = local.and_then(keyed);
                    shellio_keymap::Candidate {
                        id: row.id.clone(),
                        icon: row.icon.clone(),
                        title: row.title.clone(),
                        detail: row.detail.clone(),
                        action,
                        args: args.map_or(shellio_keymap::Args::None, shellio_keymap::Args::Fixed),
                        key_action: key.and_then(|key| key.key_action.clone()),
                        usual: key.and_then(|key| key.usual.clone()),
                        quiet: quiet.contains(&row.id),
                    }
                })
                .collect();
            if section.id == KnownGroup::Commands.id() {
                let head = rows
                    .iter()
                    .take_while(|row| {
                        row.id
                            .strip_prefix(&format!("{COMMAND}:"))
                            .is_some_and(|local| pinned.contains(&local))
                    })
                    .count();
                rows.splice(head..head, lists.panel.iter().cloned());
            }
            shellio_keymap::Section {
                group: shellio_keymap::Group::new(category_id(&section.id), &section.title),
                rows,
            }
        })
        .collect();
    shellio_keymap::PaletteSource {
        sections,
        split_axis: lists.split_axis,
        contexts: lists.contexts,
    }
}

/// Рабочие области, в которые ведёт `:go`: строки группы «Рабочие области» с действием
/// `workbench.open` в выдаче провайдеров по проекциям активного воркспейса `projections`, в её
/// порядке. Подпись строки области — имя её проекта. Id кандидата — id области проводной формы,
/// тот, что принимает `:go <id>`.
pub fn go_candidates(registry: &Registry, projections: &Projections) -> Vec<GoCandidate> {
    let results = registry.search(&SearchCtx::new(projections));
    let Some(section) = results.section(KnownGroup::Workbenches.id()) else {
        return Vec::new();
    };
    section
        .rows
        .iter()
        .filter_map(|row| match &row.action {
            SearchAction::Core {
                intent: Intent::WorkbenchOpen,
                args,
            } => Some(GoCandidate {
                id: args.get("workbench")?.as_str()?.to_owned(),
                title: row.title.clone(),
                project: row.detail.clone(),
            }),
            _ => None,
        })
        .collect()
}

/// Действие keymap и его аргументы, которыми `:go` открывает область `candidate`.
pub fn go_action(candidate: &GoCandidate) -> (&'static str, Value) {
    (
        Intent::WorkbenchOpen.name(),
        json!({ "workbench": candidate.id }),
    )
}

/// Строка устарела: её нет в выдаче по свежему снимку.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stale {
    pub message: String,
}

/// Проверка строки перед исполнением: id и область заново по свежей выдаче `fresh`. Строка
/// исполняется, только если в свежей выдаче есть строка с тем же id и тем же действием.
pub fn recheck(fresh: &SearchResults, row: &SearchRow) -> Result<SearchAction, Stale> {
    match fresh.row(&row.id) {
        Some(now) if now.action == row.action => Ok(now.action.clone()),
        _ => Err(Stale {
            message: format!("«{}» больше нет: строка поиска устарела", row.title),
        }),
    }
}

/// Исход строки палитры перед исполнением.
#[derive(Clone, Debug, PartialEq)]
pub enum PaletteRun {
    /// Строка провайдера прошла проверку: действие keymap и аргументы по свежей выдаче.
    Run(String, Option<Value>),
    /// Строка провайдера устарела: сообщение строки статуса, действия нет.
    Stale(String),
    /// Не строка провайдера (действие панели с фокусом): исполняется как есть.
    Own,
}

/// Проверка строки палитры `id` перед исполнением: строка выдачи `shown`, по которой палитра была
/// открыта, сверяется со свежей выдачей `fresh` ([`recheck`]).
pub fn palette_run(shown: &SearchResults, fresh: &SearchResults, id: &str) -> PaletteRun {
    let Some(row) = shown.row(id) else {
        return PaletteRun::Own;
    };
    match recheck(fresh, row) {
        Ok(action) => {
            let (name, args) = row_action(&action);
            PaletteRun::Run(name, args)
        }
        Err(stale) => PaletteRun::Stale(stale.message),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::Instant;

    use shellio_core::{
        CausesView, Project, ProjectId, ProjectRoot, Revision, RootKey, RootKind, State, Title,
        UnixMillis, Workbench, WorkbenchId, Workspace, WorkspaceId,
    };
    use shellio_keymap::Mode;
    use shellio_plugin_api::{GroupSpec, Projections};

    use super::*;
    use crate::key_actions::catalog_command;

    fn ws(n: u32) -> WorkspaceId {
        format!("00000000-0000-0000-0000-{n:012}").parse().unwrap()
    }

    fn pr(n: u32) -> ProjectId {
        format!("00000000-0000-0000-0001-{n:012}").parse().unwrap()
    }

    fn wb(n: u32) -> WorkbenchId {
        format!("00000000-0000-0000-0003-{n:012}").parse().unwrap()
    }

    fn wire(id: impl std::fmt::Display) -> String {
        id.to_string()
    }

    fn workspace(n: u32, title: &str) -> Workspace {
        Workspace {
            id: ws(n),
            title: Title::new(title).unwrap(),
            position: n,
            last_workbench: None,
            deleted_at: None,
        }
    }

    fn project(n: u32, workspace: u32, title: &str, listed: Option<u32>) -> Project {
        Project {
            id: pr(n),
            workspace: ws(workspace),
            title: Title::new(title).unwrap(),
            list_position: listed,
            removed_at: None,
            last_opened_at: None,
            last_workbench: None,
        }
    }

    fn add_root(state: &mut State, n: u32, project: u32) {
        let path = format!("/src/r{n}");
        let root = ProjectRoot {
            id: format!("00000000-0000-0000-0002-{n:012}").parse().unwrap(),
            project: pr(project),
            path: PathBuf::from(&path),
            kind: RootKind::Folder,
            key: RootKey::new(&path),
        };
        state.roots.insert(root.id, root);
    }

    fn add_workbench(state: &mut State, n: u32, project: u32, title: &str) {
        let workbench = Workbench {
            id: wb(n),
            project: pr(project),
            title: Title::new(title).unwrap(),
            position: n,
        };
        state.workbenches.insert(workbench.id, workbench);
    }

    /// «Работа»: `shellio` в списке с двумя корнями и областью `main`, `notes` вне списка, убранный
    /// `old` со своей областью. «Личное»: `home` с областью `home-main`.
    fn world() -> State {
        let mut state = State::default();
        for workspace in [workspace(1, "Работа"), workspace(2, "Личное")] {
            state.workspaces.insert(workspace.id, workspace);
        }
        let mut old = project(3, 1, "old", None);
        old.removed_at = Some(UnixMillis(1));
        for project in [
            project(1, 1, "shellio", Some(0)),
            project(2, 1, "notes", None),
            old,
            project(4, 2, "home", Some(0)),
        ] {
            state.projects.insert(project.id, project);
        }
        add_root(&mut state, 1, 1);
        add_root(&mut state, 2, 1);
        add_root(&mut state, 3, 2);
        add_workbench(&mut state, 1, 1, "main");
        add_workbench(&mut state, 3, 3, "old-main");
        add_workbench(&mut state, 4, 4, "home-main");
        state.window.active_workspace = Some(ws(1));
        state
    }

    fn projections(state: &State, revision: u64) -> Projections {
        let causes = CausesView {
            causes: Vec::new(),
            attention: Vec::new(),
        };
        crate::projections::build(
            state,
            Revision(revision),
            &causes,
            ws(1),
            Revision(revision),
        )
        .unwrap()
    }

    fn search(registry: &Registry, projections: &Projections) -> SearchResults {
        results(
            registry,
            projections,
            &Facts {
                scene: None,
                registry,
                panel: None,
                mode: Mode::Navigation,
                dark: false,
                resolve: &|_| None,
            },
        )
    }

    fn ids(results: &SearchResults, section: &str) -> Vec<String> {
        results
            .section(section)
            .map(|section| section.rows.iter().map(|row| row.id.clone()).collect())
            .unwrap_or_default()
    }

    fn sections(results: &SearchResults) -> Vec<&str> {
        results.sections.iter().map(|s| s.id.as_str()).collect()
    }

    /// Палитра из выдачи провайдеров: группы в порядке прототипа под id его категорий, клавиши
    /// закреплённых строк, действия панели после закреплённых, тихие строки «Всё» без запроса,
    /// порядок групп по лучшему совпадению и `Tab` по непустым категориям.
    #[test]
    fn palette_takes_the_groups_of_the_providers() {
        use shellio_keymap::{Args, Candidate, Category, Keymap, Palette};

        let registry = crate::plugins::registry().unwrap();
        let mut state = world();
        state.projects.get_mut(&pr(1)).unwrap().last_opened_at = Some(UnixMillis(10));
        let projections = projections(&state, 5);
        let facts = Facts {
            scene: None,
            registry: &registry,
            panel: None,
            mode: Mode::Navigation,
            dark: false,
            resolve: &|_| None,
        };
        let results = results(&registry, &projections, &facts);
        let mut lists = palette_source::lists(&facts);
        lists.panel = vec![Candidate {
            id: "demo-native.set".to_owned(),
            icon: "cmd".to_owned(),
            title: "Применить поле".to_owned(),
            detail: "в панели «Демо: поле»".to_owned(),
            action: "demo-native.set".to_owned(),
            args: Args::View(Some(json!({"value": "черновик"}))),
            key_action: None,
            usual: None,
            quiet: false,
        }];
        let source = palette_source(&results, &projections, lists);
        let groups: Vec<(&str, &str)> = source
            .sections
            .iter()
            .map(|section| (section.group.id.as_str(), section.group.title.as_str()))
            .collect();
        assert_eq!(
            groups,
            [
                ("prj", "Проекты"),
                ("cmd", "Команды"),
                ("proj", "Рабочие области"),
                ("ws", "Воркспейсы"),
                ("panel", "Панели"),
                ("demo", "Демо"),
            ]
        );
        let keymap = Keymap::defaults(&[]).unwrap();
        let mut palette = Palette::new(&source, &keymap, "", Category::All);
        let shown = |palette: &Palette| -> Vec<(String, Vec<String>)> {
            palette
                .view()
                .groups
                .iter()
                .map(|group| {
                    let rows = group
                        .rows
                        .iter()
                        .map(|&index| palette.rows()[index].id.clone())
                        .collect();
                    (group.group.id.clone(), rows)
                })
                .collect()
        };
        let view = shown(&palette);
        // Без запроса: недавно открытый `shellio`, без `notes`, воркспейсов и «Демо».
        assert_eq!(
            view.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(),
            ["prj", "cmd", "proj", "panel"]
        );
        assert_eq!(view[0].1, [format!("project:{}", wire(pr(1)))]);
        // Закреплённые строки с прежней клавишей, затем действие панели, затем остальные.
        let commands = &view[1].1;
        assert_eq!(commands[0], "command:mode.toggle");
        assert_eq!(commands[1], "command:ui.appearance.cycle");
        assert_eq!(commands[2], "demo-native.set");
        let key = |id: &str| {
            palette
                .rows()
                .iter()
                .find(|row| row.id == id)
                .and_then(|row| row.keys.clone())
        };
        assert_eq!(key("command:mode.toggle").as_deref(), Some("Ctrl-\\"));
        assert_eq!(
            key("command:ui.appearance.cycle").as_deref(),
            Some("Cmd-Alt-t")
        );
        let theme = palette
            .rows()
            .iter()
            .find(|row| row.id == "command:ui.appearance.cycle")
            .unwrap();
        assert_eq!(theme.action, "ui.appearance.dark");
        let open = |id: &str| {
            let row = palette.rows().iter().find(|row| row.id == id).unwrap();
            (row.action.clone(), row.args.clone())
        };
        assert_eq!(
            open(&format!("project:{}", wire(pr(2)))),
            (
                Intent::ProjectOpen.name().to_owned(),
                Some(json!({"project": wire(pr(2))}))
            )
        );
        let demo = palette
            .rows()
            .iter()
            .find(|row| row.group == "demo")
            .unwrap();
        assert_eq!(demo.action, "panel.open.demo-list");
        assert!(
            demo.args
                .as_ref()
                .is_some_and(|args| args.get("key").is_some())
        );

        // `Tab` без запроса: «Всё» и все непустые группы, в том числе группы тихих строк.
        let names: Vec<String> = palette
            .categories()
            .iter()
            .map(|category| category.name().to_owned())
            .collect();
        assert_eq!(names, ["all", "prj", "cmd", "proj", "ws", "panel", "demo"]);

        // Запрос находит тихие строки; группы по лучшему совпадению.
        palette.set_query("Личное");
        assert_eq!(shown(&palette)[0].0, "ws");
        palette.set_query("notes");
        assert_eq!(
            shown(&palette)[0],
            ("prj".to_owned(), vec![format!("project:{}", wire(pr(2)))])
        );
        palette.set_query("shellio");
        let order: Vec<String> = shown(&palette).into_iter().map(|(id, _)| id).collect();
        assert_eq!(order[..2], ["prj", "proj"]);
        // «Выйти из shellio» — команда с совпадением; «Воркспейсы» без совпадения пропущены.
        palette.next_category();
        assert_eq!(palette.category().name(), "prj");
        palette.next_category();
        assert_eq!(palette.category().name(), "cmd");
        palette.next_category();
        assert_eq!(palette.category().name(), "proj");
        palette.next_category();
        assert_eq!(*palette.category(), Category::All);
    }

    #[test]
    fn host_providers_are_registered_with_the_product_registry() {
        let registry = crate::plugins::registry().unwrap();
        assert_eq!(
            registry.providers().collect::<Vec<_>>(),
            [PROJECT, WORKBENCH, WORKSPACE, PANEL, COMMAND, "demo-list"]
        );
    }

    /// Активный воркспейс отдаёт все свои проекты, включая вне списка, и их области; другой —
    /// только название. Убранного проекта и его области нет. Палитра на Home: панелей окна нет,
    /// команды есть.
    #[test]
    fn scope_is_the_active_workspace_and_names_of_the_others() {
        let registry = crate::plugins::registry().unwrap();
        let state = world();
        let results = search(&registry, &projections(&state, 5));
        assert!(results.rejected.is_empty(), "{:?}", results.rejected);
        assert_eq!(
            sections(&results),
            [
                "projects",
                "commands",
                "workbenches",
                "workspaces",
                "panels",
                "demo"
            ]
        );

        let projects = results.section("projects").unwrap();
        let rows: Vec<(&str, &str)> = projects
            .rows
            .iter()
            .map(|row| (row.title.as_str(), row.detail.as_str()))
            .collect();
        assert_eq!(
            rows,
            [
                ("shellio", "2 репозитория"),
                ("notes", "1 репозиторий, вне списка")
            ]
        );
        assert_eq!(
            projects.rows[1].action,
            SearchAction::Core {
                intent: Intent::ProjectOpen,
                args: json!({ "project": wire(pr(2)) }),
            }
        );
        assert!(projects.rows.iter().all(|row| row.icon == "folder"));

        let workbenches = results.section("workbenches").unwrap();
        assert_eq!(
            ids(&results, "workbenches"),
            [format!("workbench:{}", wire(wb(1)))]
        );
        assert_eq!(workbenches.rows[0].title, "main");
        assert_eq!(workbenches.rows[0].detail, "shellio");

        let workspaces = results.section("workspaces").unwrap();
        assert_eq!(
            ids(&results, "workspaces"),
            [format!("workspace:{}", wire(ws(2)))]
        );
        assert_eq!(workspaces.rows[0].title, "Личное");
        assert_eq!(workspaces.rows[0].detail, "перейти в воркспейс");
        let everything = format!("{results:?}");
        for foreign in ["home", "old"] {
            assert!(
                !everything.contains(&format!("title: \"{foreign}")),
                "строки «{foreign}» нет"
            );
        }

        // Home: панелей окна нет, есть только «Открыть: <плагин>».
        let panels = results.section("panels").unwrap();
        assert!(
            panels
                .rows
                .iter()
                .all(|row| row.title.starts_with("Открыть: "))
        );
        assert_eq!(panels.rows.len(), registry.len());
        let commands = results.section("commands").unwrap();
        assert!(!commands.rows.is_empty());
        assert!(
            commands
                .rows
                .iter()
                .all(|row| matches!(row.action, SearchAction::Ui { .. }))
        );
    }

    /// Действие ядра каждой строки хоста проходит тот же переводчик, что намерение вида.
    #[test]
    fn core_actions_of_host_rows_are_commands_of_their_intent() {
        let registry = crate::plugins::registry().unwrap();
        let results = search(&registry, &projections(&world(), 5));
        let mut intents = Vec::new();
        for row in results.sections.iter().flat_map(|section| &section.rows) {
            if let SearchAction::Core { intent, args } = &row.action {
                let command = catalog_command(intent.name(), args).unwrap();
                assert_eq!(command.name(), intent.name());
                intents.push(*intent);
            }
        }
        intents.dedup();
        assert_eq!(
            intents,
            [
                Intent::ProjectOpen,
                Intent::WorkbenchOpen,
                Intent::WorkspaceFocus
            ]
        );
    }

    /// `:go` выбирает среди областей провайдера активного воркспейса: убранного проекта и чужого
    /// воркспейса нет. Неоднозначное имя называет варианты с id, и каждый id из сообщения
    /// открывает свою область тем же действием `workbench.open`, что клавиша и CLI.
    #[test]
    fn go_opens_a_workbench_of_the_provider_and_lists_an_ambiguous_name() {
        use shellio_keymap::{Go, go_ambiguous_message, resolve_go};

        use crate::key_actions::{KeyAction, recognize};

        let registry = crate::plugins::registry().unwrap();
        let mut state = world();
        for project in [
            project(5, 1, "feature", Some(1)),
            project(6, 1, "a", Some(2)),
            project(7, 1, "a/b", Some(3)),
        ] {
            state.projects.insert(project.id, project);
        }
        add_workbench(&mut state, 2, 2, "main");
        add_workbench(&mut state, 5, 1, "feature/sso");
        add_workbench(&mut state, 6, 5, "sso");
        add_workbench(&mut state, 7, 6, "b/c");
        add_workbench(&mut state, 8, 7, "c");
        let candidates = go_candidates(&registry, &projections(&state, 5));
        let named: Vec<(&str, &str)> = candidates
            .iter()
            .map(|c| (c.project.as_str(), c.title.as_str()))
            .collect();
        assert_eq!(
            named,
            [
                ("shellio", "main"),
                ("shellio", "feature/sso"),
                ("feature", "sso"),
                ("a", "b/c"),
                ("a/b", "c"),
                ("notes", "main"),
            ]
        );

        let opened = |text: &str| match resolve_go(text, &candidates) {
            Go::Open(candidate) => {
                let (name, args) = go_action(candidate);
                match recognize(&registry, name, Some(&args)) {
                    Some(Ok(KeyAction::Catalog(Some(command)))) => Some(command),
                    other => panic!("{text}: {other:?}"),
                }
            }
            Go::Ambiguous(_) | Go::Missing => None,
        };
        let open = |n| Some(shellio_core::Command::WorkbenchOpen { workbench: wb(n) });
        assert_eq!(opened("feature/sso"), open(5));
        assert_eq!(opened("shellio/main"), open(1));
        assert_eq!(opened(&wire(wb(2))), open(2));
        for gone in ["old-main", "home-main", "old/old-main"] {
            assert_eq!(resolve_go(gone, &candidates), Go::Missing, "{gone}");
        }

        for (text, want) in [("main", [1, 2]), ("a/b/c", [7, 8])] {
            let Go::Ambiguous(found) = resolve_go(text, &candidates) else {
                panic!("{text}");
            };
            let ids: Vec<String> = found.iter().map(|c| c.id.clone()).collect();
            assert_eq!(ids, want.map(|n| wire(wb(n))), "{text}");
            let message = go_ambiguous_message(text, &found);
            for (id, n) in ids.iter().zip(want) {
                assert!(message.contains(id.as_str()), "{message}");
                assert_eq!(opened(id), open(n), "{id}");
            }
        }
    }

    /// Строка, которой нет в свежей выдаче или у которой другое действие, даёт сообщение без
    /// действия.
    #[test]
    fn stale_row_gives_a_message_and_no_action() {
        let registry = crate::plugins::registry().unwrap();
        let mut state = world();
        let before = search(&registry, &projections(&state, 5));
        let notes = before
            .row(&format!("project:{}", wire(pr(2))))
            .unwrap()
            .clone();
        let shellio = before
            .row(&format!("project:{}", wire(pr(1))))
            .unwrap()
            .clone();

        if let Some(project) = state.projects.get_mut(&pr(2)) {
            project.removed_at = Some(UnixMillis(2));
        }
        let after = search(&registry, &projections(&state, 6));
        assert_eq!(
            recheck(&after, &notes),
            Err(Stale {
                message: "«notes» больше нет: строка поиска устарела".to_owned()
            })
        );
        assert_eq!(recheck(&after, &shellio), Ok(shellio.action.clone()));

        // Тот же id с другим действием тоже устарел.
        let forged = SearchRow {
            action: SearchAction::Core {
                intent: Intent::ProjectRemove,
                args: json!({ "project": wire(pr(1)) }),
            },
            ..shellio
        };
        assert!(recheck(&after, &forged).is_err());
    }

    /// Строка палитры перед исполнением: строка провайдера сверяется со свежей выдачей, действие
    /// панели с фокусом не строка провайдера и идёт как есть.
    #[test]
    fn palette_row_is_checked_against_the_fresh_results() {
        let registry = crate::plugins::registry().unwrap();
        let mut state = world();
        let shown = search(&registry, &projections(&state, 5));
        if let Some(project) = state.projects.get_mut(&pr(2)) {
            project.removed_at = Some(UnixMillis(2));
        }
        let fresh = search(&registry, &projections(&state, 6));

        let shellio = format!("project:{}", wire(pr(1)));
        assert_eq!(
            palette_run(&shown, &fresh, &shellio),
            PaletteRun::Run(
                "project.open".to_owned(),
                Some(json!({ "project": wire(pr(1)) }))
            )
        );
        assert_eq!(
            palette_run(&shown, &fresh, &format!("project:{}", wire(pr(2)))),
            PaletteRun::Stale("«notes» больше нет: строка поиска устарела".to_owned())
        );
        assert_eq!(
            palette_run(&shown, &fresh, "command:mode.toggle"),
            PaletteRun::Run("mode.toggle".to_owned(), None)
        );
        assert_eq!(
            palette_run(&shown, &fresh, "demo-native.set"),
            PaletteRun::Own
        );
    }

    /// Провайдер нового плагина объединяет строки с хостом в известной группе и с демо-плагином
    /// в новой группе «Демо», а пространство id держит одинаковые местные id раздельно.
    #[test]
    fn new_group_follows_the_known_and_merges_rows_of_providers() {
        use shellio_core::test_support::TestPlugin;

        const DEMO: GroupSpec = GroupSpec {
            id: "demo",
            title: "Демо",
        };
        struct Alpha;

        impl SearchProvider for Alpha {
            fn groups(&self) -> &'static [GroupSpec] {
                &[DEMO]
            }

            fn snapshot(&self, ctx: &SearchCtx<'_>) -> Vec<SearchItem> {
                let item = |group, id: &str| SearchItem {
                    group,
                    id: id.to_owned(),
                    title: id.to_owned(),
                    detail: String::new(),
                    icon: "cmd".to_owned(),
                    action: SearchAction::OpenPanel {
                        plugin: "alpha".to_owned(),
                        args: None,
                    },
                };
                let first = ctx.projections.projects[0].id.as_str();
                vec![
                    item(SearchGroup::Known(KnownGroup::Projects), first),
                    item(SearchGroup::New("demo"), "a"),
                ]
            }
        }

        let entries = crate::plugins::registrations()
            .into_iter()
            .map(|registration| registration.entry)
            .chain([TestPlugin::new("alpha").entry().with_search(Alpha)])
            .collect();
        let registry = crate::plugins::product_registry(entries).unwrap();
        let results = search(&registry, &projections(&world(), 5));
        assert!(results.rejected.is_empty());
        assert_eq!(sections(&results).last(), Some(&"demo"));

        let shellio = wire(pr(1));
        assert_eq!(
            ids(&results, "projects"),
            [
                format!("project:{shellio}"),
                format!("project:{}", wire(pr(2))),
                format!("alpha:{shellio}"),
            ]
        );
        let demo = ids(&results, "demo");
        assert_eq!(demo.len(), 9);
        assert_eq!(demo[0], "demo-list:a");
        assert_eq!(demo[8], "alpha:a");
    }

    /// Строки «Демо» сцен сверки — строки провайдера продукта: id, название и порядок, подпись и
    /// значок — название и значок плагина в каталоге сцены.
    #[test]
    fn scene_search_rows_are_the_rows_of_the_product_providers() {
        use shellio_conformance::scene::Scene;

        let entries = crate::plugins::registrations()
            .into_iter()
            .map(|registration| registration.entry)
            .collect();
        let registry = crate::plugins::product_registry(entries).unwrap();
        let results = search(&registry, &Projections::default());
        for (place, text) in [
            (
                "p15.json",
                include_str!("../../../conformance/scenes/p15.json"),
            ),
            (
                "p17.json",
                include_str!("../../../conformance/scenes/p17.json"),
            ),
        ] {
            let scene = Scene::parse(place, text).unwrap();
            let mut named = Vec::new();
            for plugin in &scene.catalog {
                for row in &plugin.search {
                    named.push((
                        format!("{}:{}", plugin.id, row.id),
                        row.title.clone(),
                        plugin.title.clone(),
                        plugin.icon.clone(),
                    ));
                }
            }
            let product: Vec<_> = results
                .section("demo")
                .map(|section| {
                    section
                        .rows
                        .iter()
                        .map(|row| {
                            (
                                row.id.clone(),
                                row.title.clone(),
                                row.detail.clone(),
                                row.icon.clone(),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            assert_eq!(named, product, "{place}");
        }
    }

    /// Команды хоста — закреплённые и действия с названием палитры без повторов, каждая — UI-команда
    /// закрытого списка; панели окна без навигатора и без панелей с сессией.
    #[test]
    fn panels_and_commands_come_from_the_scene_of_the_palette() {
        use shellio_core::{Panel, PanelId, PluginId, layout_metrics};
        use shellio_keymap::{Category, Keymap, Palette};
        use shellio_layout::{Part, SHARE_TOTAL};

        use crate::scene::Scene;
        use crate::scene::tests::{SMALL, fixture, id, layout_mut, registry};

        let registry = registry();
        let mut fixture = fixture();
        let field: PanelId = id(20);
        fixture.state.panels.insert(
            field,
            Panel {
                id: field,
                workbench: fixture.workbench,
                plugin: PluginId::new("demo-native").unwrap(),
                title: Title::new("Демо: поле").unwrap(),
                created_at: UnixMillis(0),
            },
        );
        layout_mut(&mut fixture)
            .zones
            .center
            .parts
            .push(Part::single(field, SHARE_TOTAL));
        let scene = Scene::of(&fixture.state, &registry, SMALL, layout_metrics());
        let facts = Facts {
            scene: Some(&scene),
            registry: &registry,
            panel: Some(fixture.terminal),
            mode: Mode::Navigation,
            dark: false,
            resolve: &|_| None,
        };

        let commands = palette_source::search_commands(&facts);
        let command_ids: Vec<&str> = commands.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(
            command_ids,
            [
                "mode.toggle",
                "ui.appearance.cycle",
                "layout.toggle.navigator",
                "layout.toggle.bottom",
                "layout.toggle.side",
                "layout.split.row",
                "panel.move_part.next",
                "panel.close",
                "layout.only",
                "layout.equal",
                "layout.zoom",
                "app.quit",
            ]
        );
        assert_eq!(commands[1].command, UiCommand::AppearanceDark);
        assert_eq!(commands[5].command, UiCommand::LayoutSplit);
        assert_eq!(commands[5].args, Some(json!({"axis": "row"})));

        // Каждое действие палитры P1.6 с названием — UI-команда закрытого списка.
        let lists = palette_source::lists(&facts);
        for candidate in lists.pinned.iter().chain(&lists.commands) {
            assert!(
                UiCommand::from_name(&candidate.action).is_some(),
                "{}",
                candidate.action
            );
        }

        let panels = palette_source::search_panels(&facts);
        let places: Vec<(&str, &str)> = panels
            .iter()
            .map(|panel| (panel.plugin.as_str(), panel.place.as_str()))
            .collect();
        assert_eq!(places, [("terminal", "центр"), ("demo-native", "центр")]);

        let projections = Projections::default();
        let results = results(&registry, &projections, &facts);
        let open: Vec<&SearchRow> = results.section("panels").unwrap().rows.iter().collect();
        assert_eq!(open[0].title, "Демо: поле");
        assert_eq!(open[0].detail, "панель · центр");
        assert_eq!(
            open[0].action,
            SearchAction::Ui {
                command: UiCommand::PanelSelect,
                args: Some(json!({ "panel": wire(field) })),
            }
        );
        assert!(
            open[1..]
                .iter()
                .all(|row| row.title.starts_with("Открыть: "))
        );

        // Рецепт `palette-tab-narrowed` в мире с проектами, областями и воркспейсами: «скрыть»
        // совпадает только с командами сцены, `Tab` сужает до них.
        let world = self::projections(&world(), 5);
        let results = self::results(&registry, &world, &facts);
        let source = palette_source(&results, &world, lists);
        let keymap = Keymap::defaults(&[]).unwrap();
        let mut palette = Palette::new(&source, &keymap, "скрыть", Category::All);
        let names: Vec<String> = palette
            .categories()
            .iter()
            .map(|category| category.name().to_owned())
            .collect();
        assert_eq!(names, ["all", "cmd"]);
        palette.next_category();
        assert_eq!(palette.category().name(), "cmd");
    }

    /// Мир `ws-300`: 45 зарегистрированных проектов, 4 в списке, один убранный и 300 вне списка.
    fn ws_300() -> State {
        let mut state = world();
        state
            .projects
            .retain(|_, project| project.workspace != ws(1));
        state
            .workbenches
            .retain(|_, workbench| workbench.project == pr(4));
        state.roots.clear();
        for n in 0..346 {
            let id = 100 + n;
            let mut one = project(id, 1, &format!("p{n:03}"), (n < 4).then_some(n));
            if n == 345 {
                one.removed_at = Some(UnixMillis(1));
            }
            state.projects.insert(one.id, one);
            add_root(&mut state, id, id);
            if n % 9 == 0 {
                add_workbench(&mut state, id, id, "main");
            }
        }
        state
    }

    /// Выдача мира `ws-300` несёт все 345 проектов. Цена пересборки проекций, ключа каталога и
    /// выдачи печатается для журнала: время не проверяется.
    #[test]
    fn world_of_345_projects_gives_every_project_and_prints_the_cost() {
        let registry = crate::plugins::registry().unwrap();
        let state = ws_300();
        let built = projections(&state, 7);
        assert_eq!(built.projects.len(), 345);
        let results = search(&registry, &built);
        assert_eq!(results.section("projects").unwrap().rows.len(), 345);
        assert_eq!(results.section("workbenches").unwrap().rows.len(), 39);

        const ROUNDS: u32 = 50;
        let time = |work: &dyn Fn()| {
            let start = Instant::now();
            for _ in 0..ROUNDS {
                work();
            }
            start.elapsed() / ROUNDS
        };
        let build = time(&|| drop(projections(&state, 7)));
        let key = time(&|| drop(crate::projections::catalog_key(&state, ws(1))));
        let snapshot = time(&|| drop(search(&registry, &built)));
        eprintln!(
            "ws-300: projections::build {build:?}, catalog_key {key:?}, registry.search {snapshot:?} \
             (среднее из {ROUNDS})"
        );
    }
}
