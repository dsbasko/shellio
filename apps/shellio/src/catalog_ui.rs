//! Состав sheet формы каталога из состава модели ([`catalog_form::View`]): вкладки, поле, выбор
//! папок, примечание и строки тела формы папок, кнопки подвала.

use shellio::catalog_form::{self, View};
use shellio::workspace_form::Kind;
use shellio_appkit::{
    ButtonKind, SheetBodyContent, SheetButton, SheetContent, SheetFolderField, SheetFolderRow,
    SheetFolders, SheetFormButton, SheetShow, SheetTab,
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

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use shellio::catalog_form::{Button, Field, Find, Row, Tab, TabView};

    use super::*;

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
}
