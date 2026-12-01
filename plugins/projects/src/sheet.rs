//! Sheet массового действия: состав `preview` становится составом sheet окна по `S.projBulk` и
//! `S.projForget` прототипа (`prototype/js/core/projects.js`). Кнопки: «Отменить», затем действие;
//! номер нажатой кнопки возвращает хост исходом sheet.

use shellio_appkit::{ButtonKind, SheetButton, SheetContent};

use crate::bulk::{Action, Composition, confirmed};

/// Номер кнопки «Отменить».
pub const CANCEL: usize = 0;
/// Номер кнопки действия.
pub const CONFIRM: usize = 1;

/// Ширина плашки (`width: 480`).
const WIDTH: f64 = 480.0;
/// Заголовок раздела тела: `.sec` высотой 30 с отступом 4 сверху.
const SEC: f64 = 34.0;
/// Строка тела (`--row`).
const ROW: f64 = 26.0;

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
    title: impl Fn(&str) -> String,
) -> Option<SheetContent> {
    let cancel = button("Отменить", ButtonKind::Plain, true, Some("Esc"));
    let ready = !confirmed(composition).is_empty();
    match (action, composition) {
        (
            Action::Remove | Action::Restore,
            Composition::Set {
                ready: pass,
                refused,
            },
        ) => {
            let remove = matches!(action, Action::Remove);
            let (head, verb, ck) = if remove {
                ("Убрать из каталога", "Убрать", "projects.remove")
            } else {
                ("Вернуть", "Вернуть", "projects.restore")
            };
            Some(SheetContent {
                ck: ck.to_owned(),
                icon: Some("folder".to_owned()),
                title: format!("{head}: {}", projects(set.len())),
                sub: remove.then(|| REMOVE_SUB.to_owned()),
                note: None,
                width: Some(WIDTH),
                body: rows_height(pass.len() + refused.len()),
                buttons: vec![
                    cancel,
                    button(verb, ButtonKind::Primary, ready, Some("Enter")),
                ],
            })
        }
        (Action::Forget, Composition::Forget { free, blocked, .. }) => {
            let title = match set {
                [one] => format!("Забыть проект «{}»?", title(one)),
                _ => format!("Забыть {}?", projects(set.len())),
            };
            let busy = if blocked.is_empty() {
                0.0
            } else {
                SEC + blocked
                    .iter()
                    .map(|project| rows_height(project.causes.len()))
                    .sum::<f64>()
            };
            let free_rows = if free.len() > 1 {
                rows_height(free.len())
            } else {
                0.0
            };
            Some(SheetContent {
                ck: "projects.forget".to_owned(),
                icon: Some("close".to_owned()),
                title,
                sub: Some(FORGET_SUB.to_owned()),
                note: None,
                width: Some(WIDTH),
                body: busy + free_rows,
                buttons: vec![cancel, button("Забыть", ButtonKind::Danger, ready, None)],
            })
        }
        _ => None,
    }
}

/// Раздел с заголовком и `n` строками.
fn rows_height(n: usize) -> f64 {
    let rows = u32::try_from(n).map_or(f64::MAX, f64::from);
    SEC + rows * ROW
}

#[cfg(test)]
mod tests {
    use shellio_plugin_api::{Blocked, CauseKindView, CauseView, MemberState, Refused};

    use super::*;

    fn set(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    fn titled(id: &str) -> String {
        id.to_uppercase()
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
        assert_eq!(remove.ck, "projects.remove");
        assert_eq!(remove.icon.as_deref(), Some("folder"));
        assert_eq!(remove.title, "Убрать из каталога: 2 проекта");
        assert_eq!(remove.sub.as_deref(), Some(REMOVE_SUB));
        assert_eq!(remove.width, Some(480.0));
        assert_eq!(
            remove.body,
            34.0 + 2.0 * 26.0,
            "«Состав» и строка на проект"
        );
        assert_eq!(
            keys(&remove),
            [
                ("Отменить", ButtonKind::Plain, true, Some("Esc")),
                ("Убрать", ButtonKind::Primary, true, Some("Enter")),
            ]
        );

        let restore = content(&Action::Restore, &all[..1], &composition, titled).unwrap();
        assert_eq!(restore.ck, "projects.restore");
        assert_eq!(restore.title, "Вернуть: 1 проект");
        assert_eq!(restore.sub, None);
        assert_eq!(restore.buttons[CONFIRM].title, "Вернуть");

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
    fn forget_follows_proj_forget() {
        let cause = CauseView {
            id: "c".to_owned(),
            kind: CauseKindView::Assignment,
            project: "b".to_owned(),
            title: "поручение".to_owned(),
            related: Vec::new(),
        };
        let one = Composition::Forget {
            free: set(&["a"]),
            blocked: Vec::new(),
            refused: Vec::new(),
        };
        let single = content(&Action::Forget, &set(&["a"]), &one, titled).unwrap();
        assert_eq!(single.ck, "projects.forget");
        assert_eq!(single.icon.as_deref(), Some("close"));
        assert_eq!(single.title, "Забыть проект «A»?");
        assert_eq!(single.sub.as_deref(), Some(FORGET_SUB));
        assert_eq!(single.body, 0.0, "один свободный проект — без тела");
        assert_eq!(
            keys(&single),
            [
                ("Отменить", ButtonKind::Plain, true, Some("Esc")),
                ("Забыть", ButtonKind::Danger, true, None),
            ]
        );

        let mixed = Composition::Forget {
            free: set(&["a", "c"]),
            blocked: vec![Blocked {
                project: "b".to_owned(),
                causes: vec![cause.clone(), cause],
            }],
            refused: Vec::new(),
        };
        let many = content(&Action::Forget, &set(&["a", "b", "c"]), &mixed, titled).unwrap();
        assert_eq!(many.title, "Забыть 3 проекта?");
        // «Сначала завершите работу», раздел проекта с двумя причинами, «Будут забыты» с двумя.
        assert_eq!(many.body, 34.0 + (34.0 + 2.0 * 26.0) + (34.0 + 2.0 * 26.0));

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
