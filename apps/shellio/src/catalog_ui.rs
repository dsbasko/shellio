//! Состав sheet формы каталога из состава модели ([`catalog_form::View`]): вкладки, поле, выбор
//! папок, примечание и строки тела формы папок, кнопки подвала.

use shellio::catalog_form::{self, View};
use shellio::move_sheet;
use shellio::restore_sheet;
use shellio::workspace_form::Kind;
use shellio_appkit::{
    ButtonKind, OptionControl, SheetBodyContent, SheetButton, SheetContent, SheetFolderField,
    SheetFolderRow, SheetFolders, SheetFormButton, SheetOption, SheetPart, SheetRow, SheetShow,
    SheetTab,
};

/// Подпись кнопки системного выбора папок.
pub const CHOOSE_PROMPT: &str = "Выбрать";

/// Sheet формы каталога с составом `view`.
pub fn content(view: &View) -> SheetContent {
    let button = |title: &str, enabled: bool| SheetFormButton {
        title: title.to_owned(),
        enabled,
    };
    SheetContent {
        ck: catalog_form::CK.to_owned(),
        icon: Some(catalog_form::ICON.to_owned()),
        title: view.title.clone(),
        sub: None,
        note: None,
        width: Some(view.width),
        body: SheetBodyContent::Folders(SheetFolders {
            tabs: view
                .tabs
                .iter()
                .map(|tab| SheetTab {
                    title: tab.tab.title().to_owned(),
                    on: tab.on,
                    enabled: tab.enabled,
                    help: tab.help.map(str::to_owned),
                })
                .collect(),
            field: view.field.as_ref().map(|field| SheetFolderField {
                label: field.label.to_owned(),
                value: field.value.clone(),
                placeholder: field.placeholder.to_owned(),
                lines: field.lines,
                button: field
                    .button
                    .as_ref()
                    .map(|find| button(find.title, find.enabled)),
            }),
            choose: view.choose.then(|| button(catalog_form::CHOOSE, true)),
            note: view.note.clone(),
            rows: view
                .rows
                .iter()
                .map(|row| SheetFolderRow {
                    id: row.id.clone(),
                    title: row.title.clone(),
                    sub: row.sub.clone(),
                    buttons: row
                        .buttons
                        .iter()
                        .map(|title| button(title, true))
                        .collect(),
                    show: row.show.map(|on| SheetShow {
                        label: catalog_form::SHOW.to_owned(),
                        on,
                    }),
                })
                .collect(),
        }),
        buttons: view
            .buttons
            .iter()
            .map(|action| SheetButton {
                title: action.title.clone(),
                kind: match action.kind {
                    Kind::Plain => ButtonKind::Plain,
                    Kind::Primary => ButtonKind::Primary,
                    Kind::Danger => ButtonKind::Danger,
                },
                enabled: action.enabled,
                key: action.key.map(str::to_owned),
            })
            .collect(),
    }
}

/// «Вернуть и открыть» с составом `face` (`S.projRestorePrompt` прототипа): шапка с пояснением
/// без тела и кнопки «Отменить» и «Вернуть и открыть».
pub fn restore_content(face: &restore_sheet::Face) -> SheetContent {
    SheetContent {
        ck: restore_sheet::CK.to_owned(),
        icon: Some(restore_sheet::ICON.to_owned()),
        title: face.title.clone(),
        sub: Some(face.sub.to_owned()),
        note: None,
        width: Some(restore_sheet::WIDTH),
        body: SheetBodyContent::Blank(0.0),
        buttons: face
            .buttons
            .iter()
            .map(|button| SheetButton {
                title: button.title.to_owned(),
                kind: if button.primary {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Plain
                },
                enabled: true,
                key: Some(button.key.to_owned()),
            })
            .collect(),
    }
}

/// Sheet переноса с составом `face` (`S.projMove` прототипа): цели «В воркспейс» выбором с радио,
/// «Вместе с ним», «Сначала разберите» со счётчиком и малой кнопкой «Вместе с …» у причины со
/// связанным проектом, примечание и кнопки «Отменить» и «Перенести». Выбор цели несёт id
/// `target.<воркспейс>`, строка «Вместе с ним» — `peer.<проект>`.
pub fn move_content(face: &move_sheet::Face) -> SheetContent {
    let mut parts = vec![SheetPart::Section {
        title: "В воркспейс".to_owned(),
        count: None,
    }];
    parts.extend(face.targets.iter().map(|target| {
        SheetPart::Option(SheetOption {
            id: format!("{}{}", move_sheet::TARGET_ROW, target.workspace),
            title: target.title.clone(),
            sub: Some(target.count.clone()),
            on: target.on,
            control: OptionControl::Radio,
            enabled: true,
            help: None,
            spaced: false,
        })
    }));
    if !face.peers.is_empty() {
        parts.push(SheetPart::Section {
            title: "Вместе с ним".to_owned(),
            count: None,
        });
        parts.extend(face.peers.iter().map(|peer| {
            SheetPart::Row(SheetRow {
                id: format!("{}{}", move_sheet::PEER_ROW, peer.id),
                icon: Some(catalog_form::ICON.to_owned()),
                title: peer.title.clone(),
                sub: None,
                trail: None,
                button: None,
            })
        }));
    }
    if !face.obstacles.is_empty() {
        parts.push(SheetPart::Section {
            title: "Сначала разберите".to_owned(),
            count: Some(face.obstacles.len().to_string()),
        });
        parts.extend(face.obstacles.iter().map(|row| {
            SheetPart::Row(SheetRow {
                id: row.id.clone(),
                icon: None,
                title: row.title.clone(),
                sub: row.sub.clone(),
                trail: None,
                button: row.peer.as_ref().map(|(_, title)| SheetFormButton {
                    title: format!("Вместе с {title}"),
                    enabled: true,
                }),
            })
        }));
    }
    SheetContent {
        ck: catalog_form::CK.to_owned(),
        icon: Some(catalog_form::ICON.to_owned()),
        title: face.title.clone(),
        sub: Some(face.sub.to_owned()),
        note: face.note.map(str::to_owned),
        width: Some(move_sheet::WIDTH),
        body: SheetBodyContent::Parts(parts),
        buttons: vec![
            SheetButton {
                title: "Отменить".to_owned(),
                kind: ButtonKind::Plain,
                enabled: true,
                key: Some("Esc".to_owned()),
            },
            SheetButton {
                title: "Перенести".to_owned(),
                kind: ButtonKind::Primary,
                enabled: face.ready,
                key: Some("Enter".to_owned()),
            },
        ],
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use shellio::catalog_form::{Button, Field, Find, Row, Tab, TabView};

    use super::*;

    /// «Вернуть и открыть»: шапка, пояснение и две кнопки без тела.
    #[test]
    fn the_restore_face_becomes_a_header_and_two_buttons() {
        let face = restore_sheet::Face {
            title: "Проект «orbit» убран из каталога".to_owned(),
            sub: restore_sheet::SUB,
            buttons: [
                restore_sheet::Button {
                    title: "Отменить",
                    primary: false,
                    key: "Esc",
                },
                restore_sheet::Button {
                    title: "Вернуть и открыть",
                    primary: true,
                    key: "Enter",
                },
            ],
        };
        let content = restore_content(&face);
        assert_eq!(content.ck, "sheet");
        assert_eq!(content.icon.as_deref(), Some("folder"));
        assert_eq!(content.sub.as_deref(), Some(restore_sheet::SUB));
        assert_eq!(content.width, Some(440.0));
        assert!(matches!(content.body, SheetBodyContent::Blank(height) if height == 0.0));
        assert_eq!(
            content
                .buttons
                .iter()
                .map(|button| (button.title.as_str(), button.kind, button.key.as_deref()))
                .collect::<Vec<_>>(),
            [
                ("Отменить", ButtonKind::Plain, Some("Esc")),
                ("Вернуть и открыть", ButtonKind::Primary, Some("Enter"))
            ]
        );
    }

    /// Sheet переноса: цели выбором с радио, «Сначала разберите» со счётчиком и малой кнопкой
    /// «Вместе с …», примечание и недоступное «Перенести» при препятствиях.
    #[test]
    fn the_move_face_becomes_rows_and_the_footer() {
        let face = move_sheet::Face {
            title: "Перенести проект «payments-gateway»".to_owned(),
            sub: move_sheet::SUB,
            targets: vec![move_sheet::TargetRow {
                workspace: "00000000-0000-0000-0000-0000000000a2".parse().unwrap(),
                title: "Личное".to_owned(),
                count: "2 проекта".to_owned(),
                on: true,
            }],
            peers: Vec::new(),
            obstacles: vec![move_sheet::Row {
                id: "task".to_owned(),
                title: "billing-core".to_owned(),
                sub: Some("Поручение".to_owned()),
                peer: Some((
                    "00000000-0000-0000-0000-0000000000b2".parse().unwrap(),
                    "billing-core".to_owned(),
                )),
            }],
            note: Some(move_sheet::NOTE),
            ready: false,
        };
        let content = move_content(&face);
        assert_eq!(content.ck, "sheet");
        assert_eq!(content.width, Some(move_sheet::WIDTH));
        assert_eq!(content.note.as_deref(), Some(move_sheet::NOTE));
        let SheetBodyContent::Parts(parts) = &content.body else {
            panic!("тело — строки sheet");
        };
        let titles: Vec<String> = parts
            .iter()
            .map(|part| match part {
                SheetPart::Section { title, count } => format!("{title} {count:?}"),
                SheetPart::Row(row) => format!(
                    "{} {:?} {:?}",
                    row.id,
                    row.trail,
                    row.button.as_ref().map(|button| &button.title)
                ),
                SheetPart::Pad { text } => format!("[{text}]"),
                SheetPart::Option(option) => format!("({}) {}", option.on, option.id),
            })
            .collect();
        assert_eq!(
            titles,
            [
                "В воркспейс None",
                "(true) target.00000000-0000-0000-0000-0000000000a2",
                "Сначала разберите Some(\"1\")",
                "task None Some(\"Вместе с billing-core\")",
            ]
        );
        let buttons: Vec<(&str, bool)> = content
            .buttons
            .iter()
            .map(|button| (button.title.as_str(), button.enabled))
            .collect();
        assert_eq!(buttons, [("Отменить", true), ("Перенести", false)]);
    }

    #[test]
    fn the_model_view_becomes_the_folders_body_and_the_footer() {
        let view = View {
            title: "Добавить проект в «Работа»".to_owned(),
            width: 600.0,
            tabs: vec![TabView {
                tab: Tab::Clone,
                on: false,
                enabled: false,
                help: Some(catalog_form::CLONE_HELP),
            }],
            field: Some(Field {
                label: "Папка",
                value: "~/src".to_owned(),
                placeholder: "",
                lines: 1,
                button: Some(Find {
                    title: "Найти",
                    enabled: true,
                }),
            }),
            choose: true,
            note: Some("Найдено: 1 репозиторий".to_owned()),
            rows: vec![Row {
                id: "found:x".to_owned(),
                title: PathBuf::from("/src/web").display().to_string(),
                sub: Some("Добавлен как «web»".to_owned()),
                buttons: vec!["Открыть там"],
                show: Some(true),
            }],
            buttons: vec![Button {
                title: "Добавить 2 проекта".to_owned(),
                kind: Kind::Primary,
                enabled: false,
                key: Some("Enter"),
            }],
        };
        let content = content(&view);
        assert_eq!(
            (content.ck.as_str(), content.icon.as_deref()),
            ("sheet", Some("folder"))
        );
        assert_eq!(content.width, Some(600.0));
        let SheetBodyContent::Folders(body) = &content.body else {
            panic!("тело формы папок");
        };
        assert_eq!(body.tabs[0].title, "Клонировать");
        assert_eq!(body.tabs[0].help.as_deref(), Some(catalog_form::CLONE_HELP));
        let field = body.field.as_ref().unwrap();
        assert_eq!(
            field.button.as_ref().map(|b| b.title.as_str()),
            Some("Найти")
        );
        assert_eq!(
            body.choose.as_ref().map(|b| b.title.as_str()),
            Some("Выбрать папки…")
        );
        assert_eq!(body.note.as_deref(), Some("Найдено: 1 репозиторий"));
        let row = &body.rows[0];
        assert_eq!(row.id, "found:x");
        assert_eq!(row.buttons[0].title, "Открыть там");
        assert_eq!(
            row.show,
            Some(SheetShow {
                label: "Показать слева".to_owned(),
                on: true
            })
        );
        let primary = &content.buttons[0];
        assert_eq!(
            (primary.title.as_str(), primary.kind, primary.enabled),
            ("Добавить 2 проекта", ButtonKind::Primary, false)
        );
        assert_eq!(primary.key.as_deref(), Some("Enter"));
    }

    /// Ключи итогов поиска совпадают с ключами паспорта `add-scan-results` (три новые находки на
    /// вкладке «Найти в папке»), кроме флажка отбора `.pick`: его у продукта нет (ADR-0025).
    #[test]
    fn scan_results_keys_follow_the_add_scan_results_passport() {
        use shellio::catalog_form::{Add, Stage, after_scan, scan_reply, start_scan};
        use shellio_core::{
            CommandValue, FolderAdded, Project, ProjectId, ProjectRootId, State, Title, Workspace,
            WorkspaceId,
        };

        let workspace: WorkspaceId = "00000000-0000-0000-0000-000000000001".parse().unwrap();
        let mut state = State::default();
        state.workspaces.insert(
            workspace,
            Workspace {
                id: workspace,
                title: Title::new("Работа").unwrap(),
                position: 1,
                last_workbench: None,
                deleted_at: None,
            },
        );
        let registered: Vec<FolderAdded> = (1..=3)
            .map(|n| {
                let project: ProjectId =
                    format!("00000000-0000-0000-0001-{n:012}").parse().unwrap();
                let root: ProjectRootId =
                    format!("00000000-0000-0000-0002-{n:012}").parse().unwrap();
                state.projects.insert(
                    project,
                    Project {
                        id: project,
                        workspace,
                        title: Title::new(&format!("repo-00{n}")).unwrap(),
                        list_position: None,
                        removed_at: None,
                        last_opened_at: None,
                        last_workbench: None,
                    },
                );
                FolderAdded {
                    path: format!("/tmp/incoming/repo-00{n}").into(),
                    project,
                    root,
                    restored: false,
                }
            })
            .collect();
        let scanned = CommandValue::Scanned {
            registered,
            taken: Vec::new(),
            failed: Vec::new(),
            truncated: false,
        };
        let mut stage = Stage::Add(Add::new(workspace, Tab::Scan));
        assert!(start_scan(&mut stage));
        let next = scan_reply(
            workspace,
            std::path::Path::new("/tmp/incoming"),
            Ok(&scanned),
        );
        assert_eq!(after_scan(&mut stage, next, false), Ok(()));
        let view = catalog_form::view(&state, &stage, None).unwrap();
        let SheetBodyContent::Folders(body) = content(&view).body else {
            panic!("тело формы папок");
        };
        let keys = shellio_appkit::folders_keys("sheet.body.content", &body);
        let base = "sheet.body.content.folders";
        let mut passport: Vec<String> = ["tabs", "label", "field", "field.button", "note"]
            .iter()
            .map(|part| format!("{base}.{part}"))
            .chain((1..=3).flat_map(|n| {
                ["", ".label", ".sub", ".show", ".show.check", ".show.label"]
                    .map(|part| format!("{base}.row.{n}{part}"))
            }))
            .chain(
                (1..=3).flat_map(|n| ["", ".label"].map(|part| format!("{base}.tabs.{n}{part}"))),
            )
            .chain([format!("{base}.field.button.label")])
            .collect();
        let mut keys = keys;
        passport.sort();
        keys.sort();
        assert_eq!(keys, passport);
    }
}
