//! Проекции воркспейса для видов плагинов и провайдеров поиска (ADR-0008, «Уточнено в P1.7
//! (планирование): навигатор», «Проекции `ViewCtx`»): чистый перевод зеркала ядра и ответа
//! `query.causes` в собственные типы `shellio-plugin-api`.
//!
//! Дерево — тот же `TreeView`, что отдаёт `query.tree` в области воркспейса. Другие воркспейсы
//! дают только строку сводки: имя, номер, число проектов и число причин внимания. Страницу
//! каталога вид запрашивает сам: [`page_query`] и [`page`] переводят его запрос в `query.catalog`
//! области воркспейса и ответ — в строки вида.

use std::collections::BTreeMap;
use std::path::PathBuf;

use shellio_core::{
    CatalogMatch, CatalogOrder, CatalogSection, CatalogView, Cause, CauseKind, CausesView,
    CommandValue, MemberState as CoreMemberState, PanelId, Project, ProjectId, Query, Reply,
    ReplyValue, Revision, Route, SetMember, State, TreeProject, TreeScope, TreeView, TreeWorkbench,
    WorkspaceId,
};
use shellio_keymap::{Context, Source};
use shellio_layout::Hideable;
use shellio_plugin_api::{
    Blocked, CatalogLine, CatalogPage, CauseKindView, CauseView, Composition, EditorRowView,
    KeySourceView, KeymapProjection, MemberState, PageMatch, PageOrder, PageRequest, PageSection,
    PageTotals, ProjectNode, Projections, Refused, Registry, RouteView, SettingsProjection,
    SlotKeyView, SlotKeysView, SlotView, ThemeView, WORKSPACE_NUMBERS, WorkbenchNode,
    WorkspaceBrief, ZonesProjection,
};
use shellio_plugin_view::Answer;
use shellio_settings::{Settings, Theme};

use crate::keymap_service::KeymapSnapshot;
use crate::scene;
use crate::targets::{self, EditorRow};

/// Данные, от которых зависит `query.catalog` воркспейса: записи его проектов вместе с убранными,
/// пути их корней и число рабочих областей каждого. Ключ шире ответа ядра: лишнее перечитывание
/// страницы безвредно, пропущенное — нет.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogKey(Vec<(Project, Vec<PathBuf>, u32)>);

/// Ключ каталога воркспейса `workspace` по состоянию `state`.
pub fn catalog_key(state: &State, workspace: WorkspaceId) -> CatalogKey {
    let mut rows: BTreeMap<ProjectId, (Project, Vec<PathBuf>, u32)> = state
        .projects
        .values()
        .filter(|project| project.workspace == workspace)
        .map(|project| (project.id, (project.clone(), Vec::new(), 0)))
        .collect();
    for root in state.roots.values() {
        if let Some((_, roots, _)) = rows.get_mut(&root.project) {
            roots.push(root.path.clone());
        }
    }
    for workbench in state.workbenches.values() {
        if let Some((_, _, count)) = rows.get_mut(&workbench.project) {
            *count += 1;
        }
    }
    CatalogKey(
        rows.into_values()
            .map(|(project, mut roots, count)| {
                roots.sort();
                (project, roots, count)
            })
            .collect(),
    )
}

/// Ревизии каталогов воркспейсов: ревизия ядра, на которой ключ каталога воркспейса менялся
/// последний раз. Дерево проекций не видит изменений раздела «Убранные» и времени открытия, а
/// страница каталога от них зависит: по этой ревизии вид узнаёт, что страницу пора читать заново.
#[derive(Debug, Default)]
pub struct CatalogStamps {
    held: BTreeMap<WorkspaceId, (CatalogKey, Revision)>,
}

impl CatalogStamps {
    /// Ревизия каталога воркспейса `workspace` по состоянию `state` ревизии `revision`. Первый
    /// вызов для воркспейса и каждый вызов с изменившимся ключом дают `revision`.
    pub fn stamp(&mut self, state: &State, revision: Revision, workspace: WorkspaceId) -> Revision {
        let key = catalog_key(state, workspace);
        match self.held.get_mut(&workspace) {
            Some((held, at)) if *held == key => *at,
            Some(slot) => {
                *slot = (key, revision);
                revision
            }
            None => {
                self.held.insert(workspace, (key, revision));
                revision
            }
        }
    }
}

/// Проекции воркспейса `workspace` по состоянию `state` ревизии `revision` и причинам `causes`
/// области всех воркспейсов; `catalog` — ревизия его каталога из [`CatalogStamps`]. `None` —
/// воркспейса нет или он удалён.
pub fn build(
    state: &State,
    revision: Revision,
    causes: &CausesView,
    workspace: WorkspaceId,
    catalog: Revision,
) -> Option<Projections> {
    let tree = TreeView::build(state, TreeScope::Workspace(workspace)).ok()?;
    let projects = tree
        .workspaces
        .into_iter()
        .flat_map(|workspace| workspace.projects)
        .map(node)
        .collect();
    // Маршрут в область чужого воркспейса или в запись, которой нет, читается как Home: так же
    // его разбирает заголовок окна.
    let current = |route: Route| match route {
        Route::WorkspaceHome => None,
        Route::Workbench(workbench) => {
            let record = state.workbenches.get(&workbench)?;
            let project = state.projects.get(&record.project)?;
            (project.workspace == workspace).then_some((project, workbench))
        }
    };
    let place = tree.route.map(current);
    let route = place.map(|place| match place {
        Some((project, workbench)) => RouteView::Workbench {
            project: project.id.to_string(),
            workbench: workbench.to_string(),
        },
        None => RouteView::Home,
    });
    let removed_current = place
        .flatten()
        .map(|(project, _)| project)
        .filter(|project| project.is_removed())
        .map(|project| removed_node(state, project));
    let attention = |id: WorkspaceId| attention_of(state, causes, id);
    let workspaces = state
        .workspaces_in_order()
        .into_iter()
        .enumerate()
        .map(|(place, record)| WorkspaceBrief {
            id: record.id.to_string(),
            title: record.title.as_str().to_owned(),
            number: (place < WORKSPACE_NUMBERS)
                .then(|| u8::try_from(place + 1).ok())
                .flatten(),
            projects: count(
                state
                    .projects
                    .values()
                    .filter(|project| project.workspace == record.id && !project.is_removed()),
            ),
            attention: attention(record.id),
            active: state.window.active_workspace == Some(record.id),
        })
        .collect();
    let own = |cause: &&Cause| {
        state
            .projects
            .get(&cause.project)
            .is_some_and(|project| project.workspace == workspace)
    };
    Some(Projections {
        revision: revision.0,
        workspace: workspace.to_string(),
        route,
        projects,
        removed_current,
        workspaces,
        causes: causes.causes.iter().filter(own).map(cause).collect(),
        catalog: catalog.0,
    })
}

/// Число причин внимания (`agent_waiting`, `run_failed`) проектов воркспейса `workspace`. Число
/// считается по причинам и состоянию зеркала, а не берётся из агрегата ответа `query.causes`:
/// перенос проекта дельты `causes_changed` не даёт, и агрегат прежнего ответа отстал бы.
pub fn attention_of(state: &State, causes: &CausesView, workspace: WorkspaceId) -> u32 {
    count(causes.causes.iter().filter(|cause| {
        cause.kind.is_attention()
            && state
                .projects
                .get(&cause.project)
                .is_some_and(|project| project.workspace == workspace)
    }))
}

fn count<T>(items: impl Iterator<Item = T>) -> u32 {
    u32::try_from(items.count()).unwrap_or(u32::MAX)
}

fn node(project: TreeProject) -> ProjectNode {
    ProjectNode {
        id: project.id.to_string(),
        title: project.title.as_str().to_owned(),
        list_position: project.list_position,
        last_opened_at: project.last_opened_at.map(|at| at.0),
        roots: project.roots.into_iter().map(|root| root.path).collect(),
        workbenches: project.workbenches.into_iter().map(workbench).collect(),
    }
}

fn workbench(workbench: TreeWorkbench) -> WorkbenchNode {
    WorkbenchNode {
        id: workbench.id.to_string(),
        title: workbench.title.as_str().to_owned(),
    }
}

/// Убранный проект в форме строки дерева: `query.tree` его не отдаёт. Корни и области — в порядке
/// `query.tree`.
fn removed_node(state: &State, project: &Project) -> ProjectNode {
    let mut roots: Vec<_> = state
        .roots
        .values()
        .filter(|root| root.project == project.id)
        .collect();
    roots.sort_by(|a, b| (&a.path, a.id).cmp(&(&b.path, b.id)));
    ProjectNode {
        id: project.id.to_string(),
        title: project.title.as_str().to_owned(),
        list_position: project.list_position,
        last_opened_at: project.last_opened_at.map(|at| at.0),
        roots: roots.into_iter().map(|root| root.path.clone()).collect(),
        workbenches: state
            .workbenches_in_order(project.id)
            .into_iter()
            .map(|workbench| WorkbenchNode {
                id: workbench.id.to_string(),
                title: workbench.title.as_str().to_owned(),
            })
            .collect(),
    }
}

/// Проекция значений настроек по снимку службы настроек.
pub fn settings(settings: &Settings) -> SettingsProjection {
    SettingsProjection {
        version: settings.version(),
        theme: match settings.theme() {
            Theme::System => ThemeView::System,
            Theme::Light => ThemeView::Light,
            Theme::Dark => ThemeView::Dark,
        },
        cross_attention: settings.cross_attention(),
    }
}

/// Проекция строк редактора клавиш по снимку службы keymap: каталог общей таблицы целей и реестра
/// плагинов ([`targets::catalog`]) в типах контракта.
pub fn keymap(registry: &Registry, snapshot: &KeymapSnapshot) -> KeymapProjection {
    KeymapProjection {
        version: snapshot.view.version,
        rows: targets::catalog(registry, &snapshot.keymap)
            .into_iter()
            .map(editor_row)
            .collect(),
    }
}

/// Строка каталога в типах контракта. Слоты — только `global`, `navigation`, `input`: контекст
/// панели каталог в слоты не берёт.
fn editor_row(row: EditorRow) -> EditorRowView {
    let slots = row
        .slots
        .into_iter()
        .filter_map(|slot| {
            let view = match slot.context {
                Context::Global => SlotView::Global,
                Context::Navigation => SlotView::Navigation,
                Context::Input => SlotView::Input,
                Context::Panel(_) => return None,
            };
            Some(SlotKeysView {
                slot: view,
                keys: slot
                    .keys
                    .into_iter()
                    .map(|key| SlotKeyView {
                        sequence: key.sequence,
                        source: match key.source {
                            Source::Default => KeySourceView::Default,
                            Source::File => KeySourceView::File,
                        },
                    })
                    .collect(),
            })
        })
        .collect();
    EditorRowView {
        action: row.target.action,
        args: row.target.args,
        title: row.title,
        group: row.group.map(str::to_owned),
        icon: row.icon,
        slots,
    }
}

/// Видимость зон рабочей области панели `panel` по раскладке зеркала: то, что переключит
/// `layout.toggle.*` с той же целью. Без записи панели или раскладки её области — все зоны скрыты.
pub fn zones(state: &State, panel: PanelId) -> ZonesProjection {
    let Some(layout) = state
        .panels
        .get(&panel)
        .and_then(|record| state.layouts.get(&record.workbench))
    else {
        return ZonesProjection::default();
    };
    ZonesProjection {
        left: scene::layout_shown(layout, Hideable::Navigator),
        right: scene::layout_shown(layout, Hideable::Right),
        bottom: scene::layout_shown(layout, Hideable::Bottom),
    }
}

/// Значение успешного запроса тела: состав, если ядро ответило на намерение с `preview`.
pub fn answer(reply: &Reply) -> Answer {
    match &reply.value {
        ReplyValue::Command(value) => composition(value).map_or(Answer::Done, Answer::Composition),
        _ => Answer::Done,
    }
}

/// Состав `preview` ответа ядра в типах контракта; другой ответ состава не несёт.
pub fn composition(value: &CommandValue) -> Option<Composition> {
    let ids = |projects: &[ProjectId]| projects.iter().map(ToString::to_string).collect();
    let refused = |members: &[SetMember]| {
        members
            .iter()
            .map(|member| Refused {
                project: member.project.to_string(),
                state: match member.state {
                    CoreMemberState::Missing => MemberState::Missing,
                    CoreMemberState::Unchanged => MemberState::Unchanged,
                    CoreMemberState::NameTaken => MemberState::NameTaken,
                    CoreMemberState::NotRemoved => MemberState::NotRemoved,
                },
            })
            .collect()
    };
    match value {
        CommandValue::Composition { ready, refused: no } => Some(Composition::Set {
            ready: ids(ready),
            refused: refused(no),
        }),
        CommandValue::ForgetPreview {
            free,
            blocked,
            refused: no,
        } => Some(Composition::Forget {
            free: ids(free),
            blocked: blocked
                .iter()
                .map(|blocked| Blocked {
                    project: blocked.project.to_string(),
                    causes: blocked.causes.iter().map(cause).collect(),
                })
                .collect(),
            refused: refused(no),
        }),
        CommandValue::MovePreview {
            moving,
            obstacles,
            conflicts,
        } => Some(Composition::Move {
            moving: ids(moving),
            obstacles: obstacles.iter().map(cause).collect(),
            conflicts: ids(conflicts),
        }),
        _ => None,
    }
}

fn cause(cause: &Cause) -> CauseView {
    CauseView {
        id: cause.id.clone(),
        kind: match cause.kind {
            CauseKind::Assignment => CauseKindView::Assignment,
            CauseKind::ExternalWrite => CauseKindView::ExternalWrite,
            CauseKind::AgentWaiting => CauseKindView::AgentWaiting,
            CauseKind::RunFailed => CauseKindView::RunFailed,
            CauseKind::LiveSession => CauseKindView::LiveSession,
        },
        project: cause.project.to_string(),
        title: cause.title.clone(),
        related: cause.related.iter().map(ToString::to_string).collect(),
    }
}

/// Раздел каталога ядра в разделе страницы вида.
#[must_use]
pub const fn page_section(section: CatalogSection) -> PageSection {
    match section {
        CatalogSection::All => PageSection::All,
        CatalogSection::Listed => PageSection::Listed,
        CatalogSection::Removed => PageSection::Removed,
    }
}

/// Чтение страницы каталога воркспейса `workspace`: тот же `query.catalog`, что шлёт CLI, в области
/// этого воркспейса. Снимок порядка выбора вид не называет: его держит поповер выбора хоста.
pub fn page_query(workspace: WorkspaceId, request: &PageRequest) -> Query {
    Query::Catalog {
        scope: TreeScope::Workspace(workspace),
        workspace,
        section: match request.section {
            PageSection::All => CatalogSection::All,
            PageSection::Listed => CatalogSection::Listed,
            PageSection::Removed => CatalogSection::Removed,
        },
        order: match request.order {
            PageOrder::Name => CatalogOrder::Name,
            PageOrder::Opened => CatalogOrder::Opened,
            PageOrder::List => CatalogOrder::List,
            PageOrder::Picker => CatalogOrder::Picker,
        },
        search: request.query.clone(),
        matching: match request.matching {
            PageMatch::Substring => CatalogMatch::Substring,
            PageMatch::Score => CatalogMatch::Score,
        },
        snapshot: None,
        offset: request.offset,
        limit: request.limit,
    }
}

/// Страница для вида по ответу `query.catalog` ревизии `revision` на запрос `request`.
pub fn page(revision: Revision, request: PageRequest, view: &CatalogView) -> CatalogPage {
    CatalogPage {
        revision: revision.0,
        workspace: view.workspace.to_string(),
        request,
        rows: view
            .rows
            .iter()
            .map(|row| CatalogLine {
                id: row.id.to_string(),
                title: row.title.as_str().to_owned(),
                roots: row.roots.clone(),
                listed: row.listed,
                position: row.position,
                removed: row.removed,
                last_opened_at: row.last_opened_at.map(|at| at.0),
                workbenches: row.workbenches,
            })
            .collect(),
        totals: PageTotals {
            listed: view.totals.listed,
            registered: view.totals.registered,
            removed: view.totals.removed,
            found: view.totals.found,
        },
    }
}

#[cfg(test)]
mod tests {
    use shellio_core::{Blocked as CoreBlocked, OpenOutcome, PanelId, WorkbenchId};

    use super::*;
    use crate::scene::tests::id;

    fn pid(n: u8) -> ProjectId {
        id(n)
    }

    fn core_cause(project: ProjectId) -> Cause {
        Cause {
            id: "c1".to_owned(),
            kind: CauseKind::ExternalWrite,
            project,
            title: "MR !318".to_owned(),
            related: vec![pid(9)],
        }
    }

    #[test]
    fn previews_of_the_core_become_compositions_of_the_contract() {
        let (a, b, c) = (pid(1), pid(2), pid(3));
        let member = |project, state| SetMember { project, state };
        let set = CommandValue::Composition {
            ready: vec![a],
            refused: vec![
                member(b, CoreMemberState::Missing),
                member(c, CoreMemberState::NameTaken),
            ],
        };
        assert_eq!(
            composition(&set),
            Some(Composition::Set {
                ready: vec![a.to_string()],
                refused: vec![
                    Refused {
                        project: b.to_string(),
                        state: MemberState::Missing,
                    },
                    Refused {
                        project: c.to_string(),
                        state: MemberState::NameTaken,
                    },
                ],
            })
        );

        let forget = CommandValue::ForgetPreview {
            free: vec![a],
            blocked: vec![CoreBlocked {
                project: b,
                causes: vec![core_cause(b)],
            }],
            refused: vec![
                member(c, CoreMemberState::NotRemoved),
                member(pid(4), CoreMemberState::Unchanged),
            ],
        };
        let Some(Composition::Forget {
            free,
            blocked,
            refused,
        }) = composition(&forget)
        else {
            panic!("состав «Забыть»");
        };
        assert_eq!(free, [a.to_string()]);
        assert_eq!(blocked.len(), 1);
        assert_eq!(blocked[0].project, b.to_string());
        assert_eq!(blocked[0].causes, [cause(&core_cause(b))]);
        assert_eq!(blocked[0].causes[0].kind, CauseKindView::ExternalWrite);
        assert_eq!(blocked[0].causes[0].related, [pid(9).to_string()]);
        assert_eq!(
            refused.iter().map(|no| no.state).collect::<Vec<_>>(),
            [MemberState::NotRemoved, MemberState::Unchanged]
        );

        let moving = CommandValue::MovePreview {
            moving: vec![a, b],
            obstacles: vec![core_cause(a)],
            conflicts: vec![b],
        };
        assert_eq!(
            composition(&moving),
            Some(Composition::Move {
                moving: vec![a.to_string(), b.to_string()],
                obstacles: vec![cause(&core_cause(a))],
                conflicts: vec![b.to_string()],
            })
        );
    }

    /// Строки редактора следуют снимку службы keymap: правка файла меняет клавиши и источник
    /// строки и версию проекции, порядок и состав строк — те же, что у каталога.
    #[test]
    fn keymap_rows_follow_the_snapshot() {
        use shellio_keymap::{ActionError, Keymap};

        let registry = crate::plugins::registry().unwrap();
        let any = |_: &Context,
                   _: &str,
                   _: Option<&serde_json::Value>|
         -> Result<(), ActionError> { Ok(()) };
        let defaults = Keymap::defaults(&[]).unwrap();
        let edited = defaults
            .apply(
                Some("[navigation]\n\"Ctrl-w z\" = false\n[input]\n\"Cmd-y\" = \"layout.zoom\"\n"),
                &[],
                &any,
            )
            .unwrap();
        let before = keymap(&registry, &KeymapSnapshot::of(defaults.clone()));
        let after = keymap(&registry, &KeymapSnapshot::of(edited.clone()));

        let catalog = targets::catalog(&registry, &defaults);
        assert_eq!(before.rows.len(), catalog.len());
        for (view, row) in before.rows.iter().zip(&catalog) {
            assert_eq!(view.action, row.target.action);
            assert_eq!(view.args, row.target.args);
            assert_eq!(view.title, row.title);
            assert_eq!(view.group.as_deref(), row.group);
            assert_eq!(view.unbound(), row.unbound());
            let slots: Vec<&str> = view.slots.iter().map(|slot| slot.slot.as_str()).collect();
            assert_eq!(slots, ["global", "navigation", "input"]);
        }
        assert_eq!(before.version, defaults.version());
        assert_eq!(after.version, edited.version());

        let zoom = |projection: &KeymapProjection| {
            projection
                .row("layout.zoom", None)
                .unwrap()
                .slots
                .iter()
                .flat_map(|slot| {
                    slot.keys
                        .iter()
                        .map(move |key| (slot.slot, key.sequence.clone(), key.source))
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            zoom(&before),
            [(
                SlotView::Navigation,
                "Ctrl-w z".to_owned(),
                KeySourceView::Default
            )]
        );
        assert_eq!(
            zoom(&after),
            [(SlotView::Input, "Cmd-y".to_owned(), KeySourceView::File)]
        );
        assert_ne!(before, after);
        // Остальные строки снимок не тронул.
        assert_eq!(
            before.row("palette.open", None),
            after.row("palette.open", None)
        );
    }

    /// Запрос состояния сверки `settings-keys-search` по таблице умолчаний даёт те же строки, что
    /// паспорт прототипа: пять переключателей зон по порядку таблицы, две последние без клавиш.
    #[test]
    fn search_state_query_narrows_the_defaults_like_the_passport() {
        let registry = crate::plugins::registry().unwrap();
        let projection = keymap(
            &registry,
            &KeymapSnapshot::of(shellio_keymap::Keymap::defaults(&[]).unwrap()),
        );
        let found: Vec<(&str, bool)> = projection
            .rows
            .iter()
            .filter(|row| plugin_settings::model::key_matches(row, "", "layout.toggle"))
            .map(|row| (row.action.as_str(), row.unbound()))
            .collect();
        assert_eq!(
            found,
            [
                ("layout.toggle.navigator", false),
                ("layout.toggle.bottom", false),
                ("layout.toggle.side", false),
                ("layout.toggle.plate", true),
                ("layout.toggle.right", true),
            ]
        );
    }

    #[test]
    fn replies_without_a_preview_answer_done() {
        let removed = CommandValue::Removed {
            removed: vec![pid(1)],
        };
        assert_eq!(composition(&removed), None);
        let opened = Reply {
            revision: Revision(3),
            value: ReplyValue::Command(CommandValue::Opened {
                panel: id::<PanelId>(5),
                workbench: id::<WorkbenchId>(6),
                outcome: OpenOutcome::Created,
            }),
        };
        assert_eq!(answer(&opened), Answer::Done);
        let preview = Reply {
            revision: Revision(4),
            value: ReplyValue::Command(CommandValue::Composition {
                ready: vec![pid(1)],
                refused: Vec::new(),
            }),
        };
        assert!(matches!(answer(&preview), Answer::Composition(_)));
    }
}
