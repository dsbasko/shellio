//! Sheet массового действия: состав `preview` становится составом sheet окна по `S.projBulk` и
//! `S.projForget` прототипа (`prototype/js/core/projects.js`). Кнопки: «Отменить», затем действие;
//! номер нажатой кнопки возвращает хост исходом sheet. Тело — строки sheet: высоту им даёт
//! раскладка `shellio-appkit` по метрикам темы.

use shellio_appkit::{
    ButtonKind, SheetBodyContent, SheetButton, SheetContent, SheetPart, SheetRow,
};
use shellio_plugin_api::{Blocked, CauseKindView, CauseView};

use crate::bulk::{Action, Composition, confirmed};

/// Номер кнопки «Отменить».
pub const CANCEL: usize = 0;
/// Номер кнопки действия.
pub const CONFIRM: usize = 1;

/// Ключ сверки sheet каталога: наложение этого типа одно, как `palette` (ключ фабрики sheet
/// прототипа).
pub const CK: &str = "sheet";

/// Ширина плашки (`width: 480`).
const WIDTH: f64 = 480.0;

const REMOVE_SUB: &str = "Папки на диске не затрагиваются, процессы не останавливаются.";
const FORGET_SUB: &str = "Запись, раскладки и настройки shellio будут стёрты без возможности вернуть. Папки на диске останутся.";

/// Число со словом в нужной форме (`S.fmt.plural` прототипа).
#[must_use]
pub fn plural(n: usize, one: &str, few: &str, many: &str) -> String {
    let tens = n % 100;
    let units = n % 10;
    let word = if (11..20).contains(&tens) {
        many
    } else if units == 1 {
        one
    } else if (2..=4).contains(&units) {
        few
    } else {
        many
    };
    format!("{n} {word}")
}

fn projects(n: usize) -> String {
    plural(n, "проект", "проекта", "проектов")
}

fn button(title: &str, kind: ButtonKind, enabled: bool, key: Option<&str>) -> SheetButton {
    SheetButton {
        title: title.to_owned(),
        kind,
        enabled,
        key: key.map(str::to_owned),
    }
}

/// Sheet состава `composition` действия `action` над набором `set`. `title` даёт название проекта
/// по id. `None` — у действия sheet каталога нет: перенос выбирает цель sheet переноса (этап 10).
#[must_use]
pub fn content(
    action: &Action,
    set: &[String],
    composition: &Composition,
    known: impl Fn(&str) -> Option<String>,
) -> Option<SheetContent> {
    let title = |id: &str| known(id).unwrap_or_else(|| id.to_owned());
    let cancel = button("Отменить", ButtonKind::Plain, true, Some("Esc"));
    let ready = !confirmed(composition).is_empty();
    match (action, composition) {
        (Action::Remove | Action::Restore, Composition::Set { .. }) => {
            let remove = matches!(action, Action::Remove);
            let (head, verb) = if remove {
                ("Убрать из каталога", "Убрать")
            } else {
                ("Вернуть", "Вернуть")
            };
            Some(SheetContent {
                ck: CK.to_owned(),
                icon: Some("folder".to_owned()),
                title: format!("{head}: {}", projects(set.len())),
                sub: remove.then(|| REMOVE_SUB.to_owned()),
                note: None,
                width: Some(WIDTH),
                body: SheetBodyContent::Parts(set_parts(set, &title)),
                buttons: vec![
                    cancel,
                    button(verb, ButtonKind::Primary, ready, Some("Enter")),
                ],
            })
        }
        (Action::Forget, Composition::Forget { free, blocked, .. }) => {
            let head = match set {
                [one] => format!("Забыть проект «{}»?", title(one)),
                _ => format!("Забыть {}?", projects(set.len())),
            };
            Some(SheetContent {
                ck: CK.to_owned(),
                icon: Some("close".to_owned()),
                title: head,
                sub: Some(FORGET_SUB.to_owned()),
                note: None,
                width: Some(WIDTH),
                body: SheetBodyContent::Parts(forget_parts(set, free, blocked, &title, &known)),
                buttons: vec![cancel, button("Забыть", ButtonKind::Danger, ready, None)],
            })
        }
        _ => None,
    }
}

fn section(title: &str, count: Option<usize>) -> SheetPart {
    SheetPart::Section {
        title: title.to_owned(),
        count: count.map(|n| n.to_string()),
    }
}

/// Строка проекта: `K.row({k: id, title, quiet})`, у состава ещё значок `folder` и текст справа.
fn project_row(id: &str, title: &impl Fn(&str) -> String, icon: bool) -> SheetPart {
    SheetPart::Row(SheetRow {
        id: id.to_owned(),
        icon: icon.then(|| "folder".to_owned()),
        title: title(id),
        sub: None,
        // Справа прототип пишет число сессий проекта; до сессий (P2.1) текст пуст и держит место.
        trail: icon.then(String::new),
        button: None,
    })
}

/// «Состав» со счётчиком и строка на каждый проект набора по его порядку (`S.projBulk`).
fn set_parts(set: &[String], title: &impl Fn(&str) -> String) -> Vec<SheetPart> {
    std::iter::once(section("Состав", Some(set.len())))
        .chain(set.iter().map(|id| project_row(id, title, true)))
        .collect()
}

/// Подпись строки причины — вид препятствия словом прототипа (`kind` у `S.projectWork`).
fn cause_kind(kind: CauseKindView) -> &'static str {
    match kind {
        CauseKindView::Assignment => "Поручение",
        CauseKindView::ExternalWrite => "Публикация",
        CauseKindView::LiveSession => "Сессия",
        CauseKindView::AgentWaiting => "Агент ждёт ответа",
        CauseKindView::RunFailed => "Запуск упал",
    }
}

/// Подпись строки причины «вид. пояснение» прототипа (`${w.kind}. ${w.sub}` у `S.projForget`):
/// поручение связывает свой проект и первый связанный, внешняя запись ещё идёт. У остальных видов
/// и у поручения, имя проекта которого не прочитано, пояснения нет: подпись — только вид.
fn cause_sub(cause: &CauseView, known: &impl Fn(&str) -> Option<String>) -> String {
    let kind = cause_kind(cause.kind);
    let names = cause
        .related
        .first()
        .and_then(|other| Some((known(&cause.project)?, known(other)?)));
    match (cause.kind, names) {
        (CauseKindView::Assignment, Some((one, other))) => {
            format!("{kind}. Связывает {one} и {other}")
        }
        (CauseKindView::ExternalWrite, _) => format!("{kind}. Запрос выполняется"),
        _ => kind.to_owned(),
    }
}

/// Строка причины занятого проекта `project`. Поручение двух проектов набора стоит в разделе
/// каждого из них: id строки включает проект.
fn cause_row(
    project: &str,
    cause: &CauseView,
    known: &impl Fn(&str) -> Option<String>,
) -> SheetPart {
    SheetPart::Row(SheetRow {
        id: format!("{project}:{}", cause.id),
        icon: None,
        title: cause.title.clone(),
        sub: Some(cause_sub(cause, known)),
        trail: None,
        button: None,
    })
}

/// Тело `S.projForget`: «Сначала завершите работу» и раздел каждого занятого проекта с его
/// причинами, затем «Будут забыты» со счётчиком, если свободных больше одного. Проекты — по
/// порядку набора.
fn forget_parts(
    set: &[String],
    free: &[String],
    blocked: &[Blocked],
    title: &impl Fn(&str) -> String,
    known: &impl Fn(&str) -> Option<String>,
) -> Vec<SheetPart> {
    let place = |id: &str| {
        set.iter()
            .position(|member| member == id)
            .unwrap_or(set.len())
    };
    let mut busy: Vec<&Blocked> = blocked.iter().collect();
    busy.sort_by_key(|project| place(&project.project));
    let mut free: Vec<&String> = free.iter().collect();
    free.sort_by_key(|id| place(id));
    let mut parts = Vec::new();
    if !busy.is_empty() {
        parts.push(section("Сначала завершите работу", None));
        for project in busy {
            parts.push(section(&title(&project.project), None));
            parts.extend(
                project
                    .causes
                    .iter()
                    .map(|cause| cause_row(&project.project, cause, known)),
            );
        }
    }
    if free.len() > 1 {
        parts.push(section("Будут забыты", Some(free.len())));
        parts.extend(free.into_iter().map(|id| project_row(id, title, false)));
    }
    parts
}

#[cfg(test)]
mod tests {
    use shellio_plugin_api::{MemberState, Refused};

    use super::*;

    /// Части тела строками: `§ название [число]` — заголовок, `id: название | подпись | справа`
    /// со значком `[folder]` — строка.
    fn parts(content: &SheetContent) -> Vec<String> {
        let SheetBodyContent::Parts(parts) = &content.body else {
            panic!("тело sheet каталога — строки");
        };
        parts
            .iter()
            .map(|part| match part {
                SheetPart::Section { title, count } => match count {
                    Some(count) => format!("§ {title} [{count}]"),
                    None => format!("§ {title}"),
                },
                SheetPart::Row(row) => format!(
                    "{}{}: {} | {} | {}",
                    row.icon
                        .as_deref()
                        .map_or(String::new(), |icon| format!("[{icon}] ")),
                    row.id,
                    row.title,
                    row.sub.as_deref().unwrap_or("-"),
                    row.trail
                        .as_deref()
                        .map_or("-", |trail| if trail.is_empty() { "''" } else { trail }),
                ),
                SheetPart::Pad { text } => format!("[{text}]"),
                SheetPart::Option(option) => format!("( ) {}: {}", option.id, option.title),
            })
            .collect()
    }

    fn set(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    /// Название прочитанной строки; строки `x` в выдаче нет.
    fn titled(id: &str) -> Option<String> {
        (id != "x").then(|| id.to_uppercase())
    }

    fn keys(content: &SheetContent) -> Vec<(&str, ButtonKind, bool, Option<&str>)> {
        content
            .buttons
            .iter()
            .map(|button| {
                (
                    button.title.as_str(),
                    button.kind,
                    button.enabled,
                    button.key.as_deref(),
                )
            })
            .collect()
    }

    #[test]
    fn plural_follows_the_prototype() {
        for (n, word) in [
            (1, "1 проект"),
            (2, "2 проекта"),
            (5, "5 проектов"),
            (11, "11 проектов"),
            (21, "21 проект"),
            (104, "104 проекта"),
            (112, "112 проектов"),
        ] {
            assert_eq!(projects(n), word);
        }
    }

    #[test]
    fn remove_and_restore_follow_proj_bulk() {
        let composition = Composition::Set {
            ready: set(&["a"]),
            refused: vec![Refused {
                project: "b".to_owned(),
                state: MemberState::Unchanged,
            }],
        };
        let all = set(&["a", "b"]);
        let remove = content(&Action::Remove, &all, &composition, titled).unwrap();
        assert_eq!(remove.ck, CK);
        assert_eq!(remove.icon.as_deref(), Some("folder"));
        assert_eq!(remove.title, "Убрать из каталога: 2 проекта");
        assert_eq!(remove.sub.as_deref(), Some(REMOVE_SUB));
        assert_eq!(remove.width, Some(480.0));
        assert_eq!(
            parts(&remove),
            [
                "§ Состав [2]",
                "[folder] a: A | - | ''",
                "[folder] b: B | - | ''",
            ],
            "«Состав» со счётчиком и строка на проект набора, отказ ядра строку не убирает"
        );
        assert_eq!(
            keys(&remove),
            [
                ("Отменить", ButtonKind::Plain, true, Some("Esc")),
                ("Убрать", ButtonKind::Primary, true, Some("Enter")),
            ]
        );

        let restore = content(&Action::Restore, &all[..1], &composition, titled).unwrap();
        assert_eq!(restore.ck, CK);
        assert_eq!(restore.title, "Вернуть: 1 проект");
        assert_eq!(restore.sub, None);
        assert_eq!(restore.buttons[CONFIRM].title, "Вернуть");
        assert_eq!(parts(&restore), ["§ Состав [1]", "[folder] a: A | - | ''"]);

        // Пройти некому: подтверждать нечего, кнопка действия недоступна.
        let none = Composition::Set {
            ready: Vec::new(),
            refused: Vec::new(),
        };
        let idle = content(&Action::Remove, &all, &none, titled).unwrap();
        assert!(!idle.buttons[CONFIRM].enabled);
        assert!(idle.buttons[CANCEL].enabled);
    }

    #[test]
    fn assignment_with_an_unread_project_is_explained_by_its_kind_only() {
        let cause = |related: &str| CauseView {
            id: "c".to_owned(),
            kind: CauseKindView::Assignment,
            project: "b".to_owned(),
            title: "поручение".to_owned(),
            related: vec![related.to_owned()],
        };
        assert_eq!(
            cause_sub(&cause("d"), &titled),
            "Поручение. Связывает B и D"
        );
        assert_eq!(cause_sub(&cause("x"), &titled), "Поручение");
    }

    #[test]
    fn forget_follows_proj_forget() {
        let cause = CauseView {
            id: "c".to_owned(),
            kind: CauseKindView::Assignment,
            project: "b".to_owned(),
            title: "поручение".to_owned(),
            related: vec!["d".to_owned()],
        };
        let one = Composition::Forget {
            free: set(&["a"]),
            blocked: Vec::new(),
            refused: Vec::new(),
        };
        let single = content(&Action::Forget, &set(&["a"]), &one, titled).unwrap();
        assert_eq!(single.ck, CK);
        assert_eq!(single.icon.as_deref(), Some("close"));
        assert_eq!(single.title, "Забыть проект «A»?");
        assert_eq!(single.sub.as_deref(), Some(FORGET_SUB));
        assert_eq!(
            parts(&single),
            Vec::<String>::new(),
            "один свободный проект — без тела"
        );
        assert_eq!(
            keys(&single),
            [
                ("Отменить", ButtonKind::Plain, true, Some("Esc")),
                ("Забыть", ButtonKind::Danger, true, None),
            ]
        );

        let write = CauseView {
            id: "w".to_owned(),
            kind: CauseKindView::ExternalWrite,
            title: "MR !318: отправка ревью".to_owned(),
            related: Vec::new(),
            ..cause.clone()
        };
        // Ядро отдаёт свободных и занятых не по порядку набора: тело идёт по нему. Поручение `c`
        // связывает `b` и `d` и стоит в разделе каждого.
        let mixed = Composition::Forget {
            free: set(&["e", "a"]),
            blocked: vec![
                Blocked {
                    project: "d".to_owned(),
                    causes: vec![write, cause.clone()],
                },
                Blocked {
                    project: "b".to_owned(),
                    causes: vec![cause],
                },
            ],
            refused: Vec::new(),
        };
        let many = content(&Action::Forget, &set(&["a", "b", "d", "e"]), &mixed, titled).unwrap();
        assert_eq!(many.title, "Забыть 4 проекта?");
        assert_eq!(
            parts(&many),
            [
                "§ Сначала завершите работу",
                "§ B",
                "b:c: поручение | Поручение. Связывает B и D | -",
                "§ D",
                "d:w: MR !318: отправка ревью | Публикация. Запрос выполняется | -",
                "d:c: поручение | Поручение. Связывает B и D | -",
                "§ Будут забыты [2]",
                "a: A | - | -",
                "e: E | - | -",
            ]
        );

        let busy = Composition::Forget {
            free: Vec::new(),
            blocked: Vec::new(),
            refused: Vec::new(),
        };
        let idle = content(&Action::Forget, &set(&["b"]), &busy, titled).unwrap();
        assert!(
            !idle.buttons[CONFIRM].enabled,
            "свободных нет — «Забыть» недоступно"
        );
    }

    #[test]
    fn move_and_mismatched_compositions_have_no_catalog_sheet() {
        let moving = Composition::Move {
            moving: set(&["a"]),
            obstacles: Vec::new(),
            conflicts: Vec::new(),
        };
        let target = Action::Move {
            workspace: "w2".to_owned(),
        };
        assert_eq!(content(&target, &set(&["a"]), &moving, titled), None);
        assert_eq!(
            content(&Action::Remove, &set(&["a"]), &moving, titled),
            None
        );
    }
}
