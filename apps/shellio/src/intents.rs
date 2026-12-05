//! Намерения вида и строк поиска (ADR-0008, «Намерения `PanelSink`»): перевод намерения в команду
//! ядра тем же разбором, что у клавиш и CLI, привязка к воркспейсу-источнику и выбор области.
//!
//! Область всех воркспейсов получают только перенос, переход в другой воркспейс и
//! `workspace.order`, и только после проверки явной цели по зеркалу. Остальные намерения идут в
//! области воркспейса панели: цель вне него ядро отвергает как несуществующую.
//!
//! Изменение параметра, переключение зоны и переключатель «Проект и рабочая область» — действия
//! keymap: намерение разбирается тем же разбором имени и `args`, что привязка клавиши, и уходит
//! тому же обработчику окна. Так же идут запись сочетания и снятие привязки цели редактора клавиш:
//! `args` разбирает тело одноимённого запроса `keymap.record` или `keymap.unbind`.

use serde_json::Value;
use shellio_core::{Command, PanelId, State, TreeScope, UiCommand, WorkbenchId, WorkspaceId};
use shellio_plugin_api::{Intent, Refusal};

use crate::key_actions::{
    KEYMAP_UNBIND, SettingsAction, catalog_command, keymap_edit, keymap_record, settings_set,
};
use crate::restore_sheet::{RestorePrompt, Then};

/// Область команды намерения.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntentScope {
    /// Воркспейс панели в момент вызова.
    Source,
    /// Все воркспейсы: назначенное намерение после проверки цели.
    All,
}

/// Намерение, которое исполняет окно, а не команда ядра.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostIntent {
    ProjectsManage,
    /// Выбор «Проекты в списке» (`project.picker`).
    ProjectPicker,
    /// Форма добавления каталога на вкладке из `args` (`project.add_form`).
    ProjectAddForm,
    /// Форма новой рабочей области в проекте с фокусом (`workbench.new`).
    WorkbenchNew,
    Notify,
    /// Sheet переноса окна (`project.move` без воркспейса цели): цель выбирает пользователь.
    MoveSheet,
    /// «Вернуть и открыть» окна: `project.open` или `workbench.open` убранного проекта.
    Restore(RestorePrompt),
    /// `settings.set`: служба настроек, тот же путь, что у привязки клавиши.
    Settings(SettingsAction),
    /// Действие интерфейса `layout.toggle.*` или `workbench.switcher`: единый обработчик
    /// `UiCommand`. `workbench` — рабочая область панели: переключение зоны действует, только пока
    /// она показана окном. `None` — намерение пришло не от панели.
    Ui {
        command: UiCommand,
        workbench: Option<WorkbenchId>,
    },
    /// `keymap.record`: sheet «Записать сочетание» окна. Цель — тело запроса в `args`, разбор
    /// [`keymap_record`] прошёл до окна.
    KeymapRecord,
    /// `keymap.unbind`: тот же обработчик службы keymap, что у запроса и клавиши. Цель — тело
    /// запроса в `args`, разбор [`keymap_edit`] прошёл до окна.
    KeymapUnbind,
}

impl HostIntent {
    pub const fn name(self) -> &'static str {
        match self {
            HostIntent::ProjectsManage => Intent::ProjectsManage.name(),
            HostIntent::ProjectPicker => Intent::ProjectPicker.name(),
            HostIntent::ProjectAddForm => Intent::ProjectAddForm.name(),
            HostIntent::WorkbenchNew => Intent::WorkbenchNew.name(),
            HostIntent::Notify => Intent::Notify.name(),
            HostIntent::MoveSheet => Intent::ProjectMove.name(),
            HostIntent::Restore(prompt) => match prompt.then() {
                Then::Project => Intent::ProjectOpen.name(),
                Then::Workbench(_) => Intent::WorkbenchOpen.name(),
            },
            HostIntent::Settings(_) => Intent::SettingsSet.name(),
            HostIntent::Ui { command, .. } => command.keymap_name(),
            HostIntent::KeymapRecord => Intent::KeymapRecord.name(),
            HostIntent::KeymapUnbind => Intent::KeymapUnbind.name(),
        }
    }
}

/// Отказ оконного намерения, у которого ещё нет обработчика.
pub fn unavailable(intent: HostIntent) -> Refusal {
    Refusal::new(
        "name",
        "unavailable",
        format!("Действие «{}» пока недоступно", intent.name()),
    )
}

/// Путь намерения.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lane {
    Core(IntentScope),
    Host(HostIntent),
    /// Действие keymap: оконное намерение по имени и `args` ([`action_intent`]).
    Action,
}

/// Путь и область намерения. Список закрыт: новое намерение не собирается без строки здесь.
pub const fn lane(intent: Intent) -> Lane {
    match intent {
        Intent::ProjectMove | Intent::WorkspaceFocus | Intent::WorkspaceOrder => {
            Lane::Core(IntentScope::All)
        }
        Intent::FolderOpen
        | Intent::ProjectAdd
        | Intent::ProjectForget
        | Intent::ProjectHide
        | Intent::ProjectOpen
        | Intent::ProjectOrder
        | Intent::ProjectRemove
        | Intent::ProjectRename
        | Intent::ProjectRestore
        | Intent::ProjectScan
        | Intent::ProjectShow
        | Intent::WorkbenchCreate
        | Intent::WorkbenchOpen
        | Intent::WorkbenchRename
        | Intent::WorkspaceDelete
        | Intent::WorkspaceRename => Lane::Core(IntentScope::Source),
        Intent::ProjectsManage => Lane::Host(HostIntent::ProjectsManage),
        Intent::ProjectPicker => Lane::Host(HostIntent::ProjectPicker),
        Intent::ProjectAddForm => Lane::Host(HostIntent::ProjectAddForm),
        Intent::WorkbenchNew => Lane::Host(HostIntent::WorkbenchNew),
        Intent::Notify => Lane::Host(HostIntent::Notify),
        Intent::SettingsSet
        | Intent::LayoutToggleNavigator
        | Intent::LayoutToggleRight
        | Intent::LayoutToggleBottom
        | Intent::WorkbenchSwitcher
        | Intent::KeymapRecord
        | Intent::KeymapUnbind => Lane::Action,
    }
}

/// Оконное намерение действия keymap `intent` с `args` — тот же разбор, что у привязки клавиши:
/// `settings.set` — [`settings_set`], `keymap.record` — [`keymap_record`], `keymap.unbind` —
/// [`keymap_edit`], `layout.toggle.*` и `workbench.switcher` — действие интерфейса без аргументов
/// (`args` — `null` или пустая таблица). `bench` — рабочая область панели.
pub fn action_intent(
    intent: Intent,
    args: &Value,
    bench: Option<WorkbenchId>,
) -> Result<HostIntent, Refusal> {
    let invalid = |message: String| Refusal::new("args", "invalid_args", message);
    match intent {
        Intent::SettingsSet => {
            return settings_set(Some(args))
                .map(HostIntent::Settings)
                .map_err(invalid);
        }
        Intent::KeymapRecord => {
            return keymap_record(Some(args))
                .map(|_| HostIntent::KeymapRecord)
                .map_err(invalid);
        }
        Intent::KeymapUnbind => {
            return keymap_edit(KEYMAP_UNBIND, Some(args))
                .map(|_| HostIntent::KeymapUnbind)
                .map_err(invalid);
        }
        _ => {}
    }
    let empty = args.is_null() || args.as_object().is_some_and(serde_json::Map::is_empty);
    if !empty {
        return Err(invalid("действие не принимает аргументы".to_owned()));
    }
    UiCommand::from_keymap_name(intent.name())
        .map(|command| HostIntent::Ui {
            command,
            workbench: bench,
        })
        .ok_or_else(|| invalid(format!("«{}» — не действие интерфейса", intent.name())))
}

/// Куда уходит запрос тела.
#[derive(Clone, Debug, PartialEq)]
pub enum Routed {
    /// Команда ядра в области `scope`.
    Core { command: Command, scope: TreeScope },
    /// Действие окна в воркспейсе-источнике `source`.
    Host {
        intent: HostIntent,
        source: WorkspaceId,
        args: Value,
    },
}

impl Routed {
    /// Команда своей панели и открытие панели: область всех воркспейсов, как у остальных команд
    /// интерфейса.
    pub const fn interface(command: Command) -> Self {
        Self::Core {
            command,
            scope: TreeScope::All,
        }
    }
}

/// Воркспейс панели `panel` по зеркалу: неудалённый воркспейс её рабочей области.
pub fn source_of(state: Option<&State>, panel: PanelId) -> Option<WorkspaceId> {
    let state = state?;
    let record = state.panels.get(&panel)?;
    let workspace = state.workbench_workspace(record.workbench)?;
    state
        .live_workspace(workspace)
        .map(|workspace| workspace.id)
}

/// Намерение `intent` панели `panel` с полями `args`. Без зеркала, записи панели или её воркспейса
/// намерение не исполняется: привязать его не к чему.
pub fn route(
    state: Option<&State>,
    panel: PanelId,
    intent: Intent,
    args: Value,
) -> Result<Routed, Refusal> {
    let Some((state, source)) = state.zip(source_of(state, panel)) else {
        return Err(Refusal::new(
            "",
            "no_source",
            "Панель не привязана к воркспейсу",
        ));
    };
    let bench = state.panels.get(&panel).map(|record| record.workbench);
    route_in(state, source, bench, intent, args)
}

/// Намерение `intent` с полями `args`, привязанное к воркспейсу-источнику `source`: панели или
/// Home ([`crate::home::route`]). `bench` — рабочая область панели, у Home её нет.
pub fn route_in(
    state: &State,
    source: WorkspaceId,
    bench: Option<WorkbenchId>,
    intent: Intent,
    args: Value,
) -> Result<Routed, Refusal> {
    // Перенос без цели (`m` навигатора, пункт меню) открывает sheet переноса окна: цель, состав и
    // препятствия показывает sheet, команду с целью подаёт он же.
    let lane = match lane(intent) {
        Lane::Core(_) if intent == Intent::ProjectMove && args.get("workspace").is_none() => {
            Lane::Host(HostIntent::MoveSheet)
        }
        lane => lane,
    };
    let scope = match lane {
        Lane::Host(intent) => {
            return Ok(Routed::Host {
                intent,
                source,
                args,
            });
        }
        Lane::Action => {
            return Ok(Routed::Host {
                intent: action_intent(intent, &args, bench)?,
                source,
                args,
            });
        }
        Lane::Core(scope) => scope,
    };
    let command = catalog_command(intent.name(), &args)
        .map_err(|message| Refusal::new("args", "invalid_args", message))?;
    // Открытие убранного проекта сначала предлагает вернуть его: sheet окна, а не отказ ядра.
    if let Some(prompt) = RestorePrompt::wanted(state, &command) {
        return Ok(Routed::Host {
            intent: HostIntent::Restore(prompt),
            source,
            args,
        });
    }
    let scope = match scope {
        IntentScope::Source => TreeScope::Workspace(source),
        IntentScope::All => {
            check_target(state, source, &command)?;
            TreeScope::All
        }
    };
    Ok(Routed::Core { command, scope })
}

/// Явная цель назначенного намерения до области всех воркспейсов: переносимые проекты — из
/// воркспейса-источника, воркспейс цели жив. Актор проверяет цель заново на своём снимке.
fn check_target(state: &State, source: WorkspaceId, command: &Command) -> Result<(), Refusal> {
    let live = |workspace: WorkspaceId| match state.live_workspace(workspace) {
        Some(_) => Ok(()),
        None => Err(not_found("workspace", workspace.to_string())),
    };
    match command {
        Command::ProjectMove {
            projects,
            workspace,
            ..
        } => {
            for project in projects {
                let own = state
                    .projects
                    .get(project)
                    .is_some_and(|record| record.workspace == source);
                if !own {
                    return Err(not_found("projects", project.to_string()));
                }
            }
            live(*workspace)
        }
        Command::WindowFocusWorkspace { workspace } | Command::WorkspaceOrder { workspace, .. } => {
            live(*workspace)
        }
        // Область всех воркспейсов назначена только трём командам выше.
        _ => Err(Refusal::new(
            "name",
            "scope_not_designated",
            "Команде не назначена область всех воркспейсов",
        )),
    }
}

fn not_found(field: &str, id: String) -> Refusal {
    Refusal::new(field, "not_found", "Запись не найдена").with_detail("id", id)
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use shellio_core::{ProjectId, Title, WorkbenchId};

    use super::*;
    use crate::key_actions::CATALOG_ACTIONS;
    use crate::scene::tests::{Fixture, fixture, id};

    const SOURCE: u8 = 1;
    const OTHER: u8 = 0x51;
    const FOREIGN_PROJECT: u8 = 0x52;
    const DELETED: u8 = 0x53;

    /// Второй воркспейс с проектом и удалённый воркспейс рядом с воркспейсом фикстуры.
    fn world() -> Fixture {
        let mut fixture = fixture();
        let state = &mut fixture.state;
        for (n, title, deleted_at) in [
            (OTHER, "Личное", None),
            (DELETED, "Архив", Some(shellio_core::UnixMillis(1))),
        ] {
            let workspace: WorkspaceId = id(n);
            state.workspaces.insert(
                workspace,
                shellio_core::Workspace {
                    id: workspace,
                    title: Title::new(title).unwrap(),
                    position: u32::from(n),
                    last_workbench: None,
                    deleted_at,
                },
            );
        }
        let project: ProjectId = id(FOREIGN_PROJECT);
        state.projects.insert(
            project,
            shellio_core::Project {
                id: project,
                workspace: id(OTHER),
                title: Title::new("чужой").unwrap(),
                list_position: Some(0),
                removed_at: None,
                last_opened_at: None,
                last_workbench: None,
            },
        );
        fixture
    }

    fn uuid(n: u8) -> String {
        id::<WorkspaceId>(n).to_string()
    }

    /// Поля команды каждого намерения ядра: цель — записи воркспейса-источника.
    fn args_of(intent: Intent) -> Value {
        let (workspace, project, workbench) = (uuid(SOURCE), uuid(2), uuid(3));
        match intent {
            Intent::FolderOpen => json!({"path": "/tmp/repo"}),
            Intent::ProjectAdd => json!({"workspace": workspace, "roots": ["/tmp/repo"]}),
            Intent::ProjectScan => json!({"workspace": workspace, "path": "/tmp"}),
            Intent::ProjectForget
            | Intent::ProjectHide
            | Intent::ProjectRemove
            | Intent::ProjectRestore
            | Intent::ProjectShow => json!({"projects": [project]}),
            Intent::ProjectMove => json!({"projects": [project], "workspace": uuid(OTHER)}),
            Intent::ProjectOpen => json!({"project": project}),
            Intent::ProjectOrder => json!({"project": project, "to": 1}),
            Intent::ProjectRename | Intent::WorkbenchCreate => {
                json!({"project": project, "title": "имя"})
            }
            Intent::WorkspaceFocus => json!({"workspace": uuid(OTHER)}),
            Intent::WorkbenchOpen => json!({"workbench": workbench}),
            Intent::WorkbenchRename => json!({"workbench": workbench, "title": "имя"}),
            Intent::WorkspaceDelete => json!({"workspace": workspace}),
            Intent::WorkspaceOrder => json!({"workspace": workspace, "to": 1}),
            Intent::WorkspaceRename => json!({"workspace": workspace, "title": "имя"}),
            Intent::ProjectsManage | Intent::ProjectPicker | Intent::WorkbenchNew => json!({}),
            Intent::ProjectAddForm => json!({"tab": "scan"}),
            Intent::Notify => json!({"title": "Готово", "tone": "ok"}),
            Intent::SettingsSet => json!({"key": "workspaces.cross_attention", "value": true}),
            Intent::LayoutToggleNavigator
            | Intent::LayoutToggleRight
            | Intent::LayoutToggleBottom
            | Intent::WorkbenchSwitcher => json!({}),
            Intent::KeymapRecord | Intent::KeymapUnbind => {
                json!({"action": "layout.split", "args": {"axis": "row"}})
            }
        }
    }

    /// Команда, которую из тех же имени и полей собирает сокет CLI.
    fn wire(intent: Intent, args: &Value) -> Command {
        let mut fields = args.as_object().unwrap().clone();
        fields.insert("cmd".into(), json!(intent.name()));
        serde_json::from_value(Value::Object(fields)).unwrap()
    }

    #[test]
    fn all_scope_goes_only_to_the_designated_intents() {
        let all: Vec<_> = Intent::ALL
            .into_iter()
            .filter(|intent| lane(*intent) == Lane::Core(IntentScope::All))
            .collect();
        assert_eq!(
            all,
            [
                Intent::ProjectMove,
                Intent::WorkspaceFocus,
                Intent::WorkspaceOrder
            ]
        );
    }

    #[test]
    fn closed_list_is_the_catalog_without_untargeted_commands() {
        let core: Vec<_> = Intent::ALL
            .into_iter()
            .filter(|intent| matches!(lane(*intent), Lane::Core(_)))
            .map(Intent::name)
            .collect();
        for name in &core {
            assert!(CATALOG_ACTIONS.contains(name), "{name}");
        }
        let outside: Vec<_> = CATALOG_ACTIONS
            .into_iter()
            .filter(|name| !core.contains(name))
            .collect();
        // Команды без цели живут только в области всех воркспейсов, а она им не назначена.
        assert_eq!(outside, ["workspace.create", "workspace.restore"]);
        for intent in [
            Intent::ProjectsManage,
            Intent::ProjectPicker,
            Intent::ProjectAddForm,
            Intent::WorkbenchNew,
            Intent::Notify,
        ] {
            assert!(matches!(lane(intent), Lane::Host(_)));
            assert!(!CATALOG_ACTIONS.contains(&intent.name()));
        }
        let actions: Vec<_> = Intent::ALL
            .into_iter()
            .filter(|intent| lane(*intent) == Lane::Action)
            .collect();
        assert_eq!(
            actions,
            [
                Intent::SettingsSet,
                Intent::LayoutToggleNavigator,
                Intent::LayoutToggleRight,
                Intent::LayoutToggleBottom,
                Intent::WorkbenchSwitcher,
                Intent::KeymapRecord,
                Intent::KeymapUnbind,
            ]
        );
        for intent in actions {
            assert!(!CATALOG_ACTIONS.contains(&intent.name()));
        }
    }

    /// Намерения панели «Настройки» — действия keymap: тот же разбор имени и `args`, что у привязки
    /// клавиши, и тот же разбор значения, что у `settings.set` CLI. Одно действие — один
    /// обработчик окна.
    #[test]
    fn settings_intents_take_the_handler_of_the_key_and_the_cli() {
        use shellio_core::ToggleTarget;

        use crate::key_actions::{KeyAction, recognize};
        use crate::settings_service::parse_set;

        let world = world();
        let registry = crate::plugins::registry().unwrap();
        let routed =
            |intent: Intent, args: Value| route(Some(&world.state), world.terminal, intent, args);
        let bench = world.state.panels[&world.terminal].workbench;

        for (key, value) in [
            ("workspaces.cross_attention", json!(true)),
            ("appearance.theme", json!("light")),
            ("appearance.theme", json!("system")),
        ] {
            let args = shellio_plugin_api::SettingsProjection::set_args(key, value.clone());
            let Ok(Routed::Host {
                intent: HostIntent::Settings(action),
                source,
                ..
            }) = routed(Intent::SettingsSet, args.clone())
            else {
                panic!("{key}: ожидалось оконное намерение настроек");
            };
            assert_eq!(source, id(SOURCE));
            let key_path = recognize(&registry, "settings.set", Some(&args));
            assert_eq!(key_path, Some(Ok(KeyAction::Settings(action))), "{key}");
            let (cli_key, cli_value) = parse_set(key, &value).unwrap();
            assert_eq!(action, SettingsAction::Set(cli_key, cli_value), "{key}");
        }

        for (intent, command) in [
            (
                Intent::LayoutToggleNavigator,
                UiCommand::LayoutToggle(ToggleTarget::Navigator),
            ),
            (
                Intent::LayoutToggleRight,
                UiCommand::LayoutToggle(ToggleTarget::Right),
            ),
            (
                Intent::LayoutToggleBottom,
                UiCommand::LayoutToggle(ToggleTarget::Bottom),
            ),
            (Intent::WorkbenchSwitcher, UiCommand::WorkbenchSwitcher),
        ] {
            for args in [json!({}), Value::Null] {
                assert_eq!(
                    routed(intent, args.clone()),
                    Ok(Routed::Host {
                        intent: HostIntent::Ui {
                            command,
                            workbench: Some(bench),
                        },
                        source: id(SOURCE),
                        args,
                    })
                );
            }
            let key_path = recognize(&registry, intent.name(), None);
            assert_eq!(key_path, Some(Ok(KeyAction::Ui(command))));
            assert_eq!(
                HostIntent::Ui {
                    command,
                    workbench: None
                }
                .name(),
                intent.name()
            );
            // У Home рабочей области нет: переключению зоны не на что действовать.
            assert_eq!(
                route_in(&world.state, id(SOURCE), None, intent, json!({})),
                Ok(Routed::Host {
                    intent: HostIntent::Ui {
                        command,
                        workbench: None,
                    },
                    source: id(SOURCE),
                    args: json!({}),
                })
            );
        }
    }

    /// Намерения строк редактора клавиш: `args` — тело строки проекции, разбор — тот же, что у
    /// привязки клавиши и у запроса провода. Снятие уходит тому же обработчику службы keymap, что
    /// клавиша `keymap.unbind` и CLI `shellioctl keymap unbind`.
    #[test]
    fn keymap_intents_take_the_handler_of_the_key_and_the_cli() {
        use shellio_control::{KeymapEdit, KeymapRecord, KeymapRequest, KeymapUnbind};

        use crate::key_actions::{KeyAction, keymap_edit, keymap_record, recognize};
        use crate::keymap_service::KeymapChange;

        let world = world();
        let registry = crate::plugins::registry().unwrap();
        let snapshot = crate::keymap_service::KeymapSnapshot::of(
            shellio_keymap::Keymap::defaults(&[]).unwrap(),
        );
        let rows = crate::projections::keymap(&registry, &snapshot);
        let routed =
            |intent: Intent, args: Value| route(Some(&world.state), world.terminal, intent, args);
        for (action, args) in [
            ("layout.split", Some(json!({"axis": "stack"}))),
            ("layout.zoom", None),
            ("panel.open.settings", None),
        ] {
            let row = rows.row(action, args.as_ref()).unwrap();
            let body = row.target_args();

            assert_eq!(
                routed(Intent::KeymapUnbind, body.clone()),
                Ok(Routed::Host {
                    intent: HostIntent::KeymapUnbind,
                    source: id(SOURCE),
                    args: body.clone(),
                })
            );
            // Окно разбирает `args` тем же разбором: клавиша, провод и намерение дают одно
            // изменение службе.
            let edit = keymap_edit(KEYMAP_UNBIND, Some(&body)).unwrap();
            let unbind = KeymapUnbind {
                action: action.to_owned(),
                args: args.clone(),
            };
            assert_eq!(edit, KeymapEdit::Unbind(unbind.clone()));
            assert_eq!(
                recognize(&registry, "keymap.unbind", Some(&body)),
                Some(Ok(KeyAction::Keymap(edit.clone())))
            );
            let frame = json!({"id": 1, "keymap": {"keymap.unbind": body}});
            let request = shellio_control::Request::parse(frame.to_string().as_bytes()).unwrap();
            assert_eq!(
                request.body,
                shellio_control::RequestBody::Keymap(KeymapRequest::Edit(edit.clone()))
            );
            assert_eq!(
                KeymapChange::of(edit),
                KeymapChange::of(KeymapEdit::Unbind(unbind))
            );

            assert_eq!(
                routed(Intent::KeymapRecord, body.clone()),
                Ok(Routed::Host {
                    intent: HostIntent::KeymapRecord,
                    source: id(SOURCE),
                    args: body.clone(),
                })
            );
            let record = KeymapRecord {
                action: action.to_owned(),
                args,
            };
            assert_eq!(keymap_record(Some(&body)), Ok(record.clone()));
            assert_eq!(
                recognize(&registry, "keymap.record", Some(&body)),
                Some(Ok(KeyAction::Record(record)))
            );
        }
        assert_eq!(HostIntent::KeymapUnbind.name(), Intent::KeymapUnbind.name());
        assert_eq!(HostIntent::KeymapRecord.name(), Intent::KeymapRecord.name());
        // У Home тоже нет рабочей области: снятие от неё не зависит.
        assert!(matches!(
            route_in(
                &world.state,
                id(SOURCE),
                None,
                Intent::KeymapUnbind,
                json!({"action": "layout.zoom"})
            ),
            Ok(Routed::Host {
                intent: HostIntent::KeymapUnbind,
                ..
            })
        ));
    }

    #[test]
    fn settings_intents_refuse_wrong_fields_before_the_window() {
        let world = world();
        let reason = |intent: Intent, args: Value| {
            route(Some(&world.state), world.navigator, intent, args)
                .map_err(|refusal| (refusal.field, refusal.reason))
        };
        let invalid = Err(("args".to_owned(), "invalid_args".to_owned()));
        for args in [
            json!({"key": "appearance.sepia", "value": "dark"}),
            json!({"key": "appearance.theme", "value": "sepia"}),
            json!({"key": "workspaces.cross_attention", "value": "yes"}),
            json!({"key": "appearance.theme"}),
            json!({"key": "appearance.theme", "value": "dark", "extra": 1}),
            json!([]),
        ] {
            assert_eq!(reason(Intent::SettingsSet, args.clone()), invalid, "{args}");
        }
        for intent in [Intent::LayoutToggleRight, Intent::WorkbenchSwitcher] {
            assert_eq!(reason(intent, json!({"zone": "right"})), invalid);
            assert_eq!(reason(intent, json!(1)), invalid);
        }
        for intent in [Intent::KeymapRecord, Intent::KeymapUnbind] {
            for args in [
                json!({}),
                json!({"args": {"axis": "row"}}),
                json!({"action": "layout.zoom", "sequence": "Cmd-y"}),
                json!({"action": 1}),
                json!("layout.zoom"),
                Value::Null,
            ] {
                assert_eq!(reason(intent, args.clone()), invalid, "{intent:?} {args}");
            }
        }
    }

    #[test]
    fn intent_becomes_the_command_of_the_cli_in_its_scope() {
        let world = world();
        let source: WorkspaceId = id(SOURCE);
        for intent in Intent::ALL {
            let Lane::Core(scope) = lane(intent) else {
                continue;
            };
            let args = args_of(intent);
            let routed = route(Some(&world.state), world.navigator, intent, args.clone());
            let Ok(Routed::Core {
                command,
                scope: chosen,
            }) = routed
            else {
                panic!("{}: {routed:?}", intent.name());
            };
            assert_eq!(command, wire(intent, &args), "{}", intent.name());
            assert_eq!(command.name(), intent.name());
            let expected = match scope {
                IntentScope::Source => TreeScope::Workspace(source),
                IntentScope::All => TreeScope::All,
            };
            assert_eq!(chosen, expected, "{}", intent.name());
        }
    }

    /// Строки навигатора по проекциям хоста: каждое намерение строки — команда CLI в области
    /// воркспейса панели. Плагин от ядра не зависит и разбор своих полей проверить не может.
    #[test]
    fn navigator_rows_ask_commands_of_their_workspace() {
        use plugin_navigator::ask::{self, Ask, Rename, RowKeyAction};
        use plugin_navigator::tree::{Hits, ListState, RowKey};
        use shellio_core::{CausesView, Revision, UnixMillis};

        const SECOND: u8 = 0x61;
        const OUTSIDE: u8 = 0x62;
        let mut world = world();
        let source: WorkspaceId = id(SOURCE);
        for (n, title, list_position) in [(SECOND, "второй", Some(4)), (OUTSIDE, "снаружи", None)]
        {
            let project: ProjectId = id(n);
            world.state.projects.insert(
                project,
                shellio_core::Project {
                    id: project,
                    workspace: source,
                    title: Title::new(title).unwrap(),
                    list_position,
                    removed_at: None,
                    last_opened_at: None,
                    last_workbench: None,
                },
            );
        }
        let causes = CausesView {
            causes: Vec::new(),
            attention: Vec::new(),
        };
        let build = |state: &State| {
            crate::projections::build(state, Revision(1), &causes, source, Revision(1)).unwrap()
        };
        let mut asked = Vec::new();
        let mut check = |state: &State, ask: Ask| {
            let routed = route(Some(state), world.navigator, ask.intent, ask.args.clone());
            let Ok(Routed::Core { command, scope }) = routed else {
                panic!("{}: {routed:?}", ask.intent.name());
            };
            assert_eq!(command, wire(ask.intent, &ask.args));
            assert_eq!(scope, TreeScope::Workspace(source));
            asked.push((command.name(), ask.args));
        };
        let (current, workbench) = (uuid(2), uuid(3));

        let projections = build(&world.state);
        let mut list = ListState::default();
        list.sync(&projections);
        let rows = list.rows(&projections, None);
        list.set_cursor(RowKey::Workbench(workbench.clone()));
        let open = ask::key_ask(&mut list, &rows, &projections, RowKeyAction::Open).unwrap();
        check(&world.state, open);
        list.set_cursor(RowKey::Project(current.clone()));
        for key in [
            RowKeyAction::Open,
            RowKeyAction::ToggleListed,
            RowKeyAction::OrderDown,
            RowKeyAction::Remove,
        ] {
            let ask = ask::key_ask(&mut list, &rows, &projections, key).unwrap();
            check(&world.state, ask);
        }
        let Rename::Ask(rename) = ask::rename(list.project_at(&rows).unwrap(), " имя ") else {
            panic!("имя изменилось");
        };
        check(&world.state, rename);

        // Проект вне списка виден под фильтром.
        list.set_filter("сна");
        list.sync(&projections);
        let hits = Hits {
            query: "сна".into(),
            revision: 1,
            listed: Vec::new(),
            outside: vec![uuid(OUTSIDE)],
            outside_total: 1,
        };
        let rows = list.rows(&projections, Some(&hits));
        let show = ask::key_ask(&mut list, &rows, &projections, RowKeyAction::ToggleListed);
        check(&world.state, show.unwrap());

        // Убранный текущий проект остаётся строкой, пока открыта его область.
        let project: ProjectId = id(2);
        world.state.projects.get_mut(&project).unwrap().removed_at = Some(UnixMillis(1));
        let projections = build(&world.state);
        let mut list = ListState::default();
        list.sync(&projections);
        let rows = list.rows(&projections, None);
        list.set_cursor(RowKey::Project(current.clone()));
        let restore = ask::key_ask(&mut list, &rows, &projections, RowKeyAction::Restore);
        check(&world.state, restore.unwrap());
        assert_eq!(
            ask::restore_current(&projections).map(|ask| ask.args),
            Some(json!({"projects": [current]}))
        );

        assert_eq!(
            asked,
            [
                ("workbench.open", json!({"workbench": workbench})),
                ("project.open", json!({"project": current})),
                ("project.hide", json!({"projects": [current]})),
                ("project.order", json!({"project": current, "to": 2})),
                ("project.remove", json!({"projects": [current]})),
                (
                    "project.rename",
                    json!({"project": current, "title": "имя"})
                ),
                ("project.show", json!({"projects": [uuid(OUTSIDE)]})),
                ("project.restore", json!({"projects": [current]})),
            ]
        );
    }

    /// Открытие убранного проекта или его области из интерфейса — «Вернуть и открыть» окна, живого —
    /// команда ядра.
    #[test]
    fn opening_a_removed_project_asks_the_window_first() {
        let mut world = world();
        let project: ProjectId = id(2);
        let workbench = world
            .state
            .workbenches
            .values()
            .find(|workbench| workbench.project == project)
            .map(|workbench| workbench.id)
            .unwrap();
        let open = |state: &State, intent, args| route(Some(state), world.terminal, intent, args);
        let project_args = json!({"project": project.to_string()});
        let workbench_args = json!({"workbench": workbench.to_string()});
        assert!(matches!(
            open(&world.state, Intent::ProjectOpen, project_args.clone()),
            Ok(Routed::Core { .. })
        ));
        world.state.projects.get_mut(&project).unwrap().removed_at =
            Some(shellio_core::UnixMillis(1));
        for (intent, args, then) in [
            (Intent::ProjectOpen, project_args, Then::Project),
            (
                Intent::WorkbenchOpen,
                workbench_args,
                Then::Workbench(workbench),
            ),
        ] {
            let Ok(Routed::Host {
                intent: HostIntent::Restore(prompt),
                source,
                ..
            }) = open(&world.state, intent, args)
            else {
                panic!("{intent:?}: ожидался sheet «Вернуть и открыть»");
            };
            assert_eq!(
                (prompt.project(), prompt.then(), source),
                (project, then, id(SOURCE))
            );
            assert_eq!(HostIntent::Restore(prompt).name(), intent.name());
        }
    }

    #[test]
    fn host_intents_stay_in_the_window_with_their_source() {
        let world = world();
        for (intent, host, args) in [
            (
                Intent::ProjectsManage,
                HostIntent::ProjectsManage,
                json!({}),
            ),
            (Intent::ProjectPicker, HostIntent::ProjectPicker, json!({})),
            (Intent::WorkbenchNew, HostIntent::WorkbenchNew, json!({})),
            (
                Intent::ProjectAddForm,
                HostIntent::ProjectAddForm,
                json!({"tab": "scan"}),
            ),
            (
                Intent::WorkbenchSwitcher,
                HostIntent::Ui {
                    command: UiCommand::WorkbenchSwitcher,
                    workbench: Some(world.state.panels[&world.terminal].workbench),
                },
                json!({}),
            ),
            // `m` навигатора: перенос без цели открывает sheet переноса окна.
            (
                Intent::ProjectMove,
                HostIntent::MoveSheet,
                json!({"projects": [uuid(2)]}),
            ),
        ] {
            let routed = route(Some(&world.state), world.terminal, intent, args.clone());
            assert_eq!(
                routed,
                Ok(Routed::Host {
                    intent: host,
                    source: id(SOURCE),
                    args,
                })
            );
        }
    }

    #[test]
    fn designated_intent_checks_its_target_before_all() {
        let world = world();
        let state = Some(&world.state);
        let reason = |intent, args| {
            route(state, world.navigator, intent, args)
                .map_err(|refusal| (refusal.field, refusal.reason))
        };
        let refused = |field: &str| Err((field.to_owned(), "not_found".to_owned()));
        // Чужой проект переносом не достать, хотя область переноса — все воркспейсы.
        assert_eq!(
            reason(
                Intent::ProjectMove,
                json!({"projects": [uuid(2), uuid(FOREIGN_PROJECT)], "workspace": uuid(OTHER)})
            ),
            refused("projects")
        );
        assert_eq!(
            reason(
                Intent::ProjectMove,
                json!({"projects": [uuid(2)], "workspace": uuid(DELETED)})
            ),
            refused("workspace")
        );
        assert_eq!(
            reason(Intent::WorkspaceFocus, json!({"workspace": uuid(DELETED)})),
            refused("workspace")
        );
        assert_eq!(
            reason(
                Intent::WorkspaceOrder,
                json!({"workspace": uuid(0x7f), "to": 1})
            ),
            refused("workspace")
        );
    }

    #[test]
    fn intent_without_a_source_is_refused() {
        let mut world = world();
        let open = || json!({"project": uuid(2)});
        let reason = |state: Option<&State>, panel| {
            route(state, panel, Intent::ProjectOpen, open()).map_err(|refusal| refusal.reason)
        };
        let no_source = Err("no_source".to_owned());
        assert_eq!(reason(None, world.navigator), no_source);
        assert_eq!(reason(Some(&world.state), id(0x43)), no_source);
        let workbench: WorkbenchId = world.workbench;
        let project = world.state.workbenches[&workbench].project;
        world.state.projects.get_mut(&project).unwrap().workspace = id(DELETED);
        assert_eq!(reason(Some(&world.state), world.navigator), no_source);
    }

    #[test]
    fn wrong_fields_are_refused_before_the_core() {
        let world = world();
        let refused = route(
            Some(&world.state),
            world.navigator,
            Intent::ProjectOpen,
            json!({"project": uuid(2), "cmd": "workspace.create"}),
        )
        .unwrap_err();
        assert_eq!(
            (refused.field.as_str(), refused.reason.as_str()),
            ("args", "invalid_args")
        );
    }
}
