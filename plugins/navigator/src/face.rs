//! Что показывает строка дерева навигатора: значок, уровень, шеврон, название, отметка, быстрое
//! действие, подпись раздела и тексты пустых состояний. Тексты и состав — эталон
//! `prototype/js/plugins/navigator.js` (ADR-0037). Вид боковой зоны рисует строки по этому
//! описанию и сам текстов не знает.

use shellio_plugin_api::{CauseKindView, Projections};

use crate::ask::RowKeyAction;
use crate::tree::{FILTER_LIMIT, Mark, Row, Section};

/// Доля высоты тела, выше которой нижняя часть («Сессии») не растёт.
pub const BOTTOM_SHARE: f64 = 0.4;

/// AX-имя поля переименования в строке.
pub const RENAME_LABEL: &str = "Имя проекта";
/// Подсказка кнопки действий строки проекта.
pub const MORE_TIP: &str = "Действия";
/// Подсказка плашки оставленного фильтра.
pub const CLEAR_TIP: &str = "Сбросить фильтр";
/// Подсказка кнопки `+` раздела «Проекты».
pub const ADD_TIP: &str = "Выбрать проекты для списка (a)";

const ICON_PROJECT: &str = "folder";
const ICON_WORKBENCH: &str = "branch";

/// Быстрое действие строки проекта: кнопка справа под указателем и на строке курсора.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quick {
    pub icon: &'static str,
    pub tip: &'static str,
    /// Клавиша строки с тем же исходом.
    pub key: RowKeyAction,
}

/// Отметки внимания у правого края строки проекта (`.flags` прототипа).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    /// Точка «агент ждёт».
    pub waiting: bool,
    /// Знак «✕»: запуск упал.
    pub failed: bool,
}

/// Отметки внимания строки по причинам проекций. Источник — причины `agent_waiting` и
/// `run_failed` проекта, а не сессии, пайплайны и MR мира прототипа. Причина называет проект, а
/// не область, поэтому отметку несёт только строка проекта, и только как у `projectTrail`
/// прототипа: текстовая отметка («Вне списка», «Убран») её заменяет, раскрытый проект с областями
/// её не показывает.
#[must_use]
pub fn flags(row: &Row, projections: &Projections) -> Flags {
    let Row::Project {
        id,
        mark: None,
        expanded,
        ..
    } = row
    else {
        return Flags::default();
    };
    let opened = *expanded
        && projections
            .project(id)
            .is_some_and(|project| !project.workbenches.is_empty());
    if opened {
        return Flags::default();
    }
    let has = |kind: CauseKindView| {
        projections
            .causes
            .iter()
            .any(|cause| cause.project == *id && cause.kind == kind)
    };
    Flags {
        waiting: has(CauseKindView::AgentWaiting),
        failed: has(CauseKindView::RunFailed),
    }
}

/// Кнопки заголовка раздела.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectionActions {
    None,
    /// `+` выбора проектов: виден всегда.
    Add,
    /// «Новый агент» и «Новый терминал»: видны под указателем.
    Sessions,
}

/// Действие под текстом пустого состояния.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoteAction {
    /// Кнопка выбора проектов с подписью и клавишей `a`.
    Add { title: &'static str },
    /// Ссылка на каталог: «Открыть каталог» или «Убранные в каталоге · N».
    Catalog { title: String },
}

/// Описание строки для вида.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Face {
    Section {
        title: &'static str,
        sub: Option<String>,
        actions: SectionActions,
    },
    Tree {
        /// Уровень отступа: проект — 1, область — 2.
        level: u8,
        /// Шеврон и его положение. `None` — шеврона нет.
        chevron: Option<bool>,
        icon: &'static str,
        title: String,
        /// Отметка справа: «Вне списка» или «Убран».
        trail: Option<&'static str>,
        quick: Option<Quick>,
        /// Кнопка «Действия».
        more: bool,
        /// Область маршрута окна.
        selected: bool,
    },
    /// Текст без курсора и действия под ним по порядку: кнопка, затем ссылка.
    Note {
        text: String,
        actions: Vec<NoteAction>,
    },
}

/// Подсказка шеврона.
#[must_use]
pub fn chevron_tip(expanded: bool) -> &'static str {
    if expanded {
        "Свернуть"
    } else {
        "Раскрыть"
    }
}

/// Ссылка пустого воркспейса на убранные проекты каталога. Без убранных ссылки нет.
fn removed_link(removed: u32) -> Option<String> {
    (removed > 0).then(|| format!("Убранные в каталоге · {removed}"))
}

fn quick(listed: bool, mark: Option<Mark>) -> Quick {
    match (mark, listed) {
        (Some(Mark::Removed), _) => Quick {
            icon: "undo",
            tip: "Вернуть проект (u)",
            key: RowKeyAction::Restore,
        },
        (_, true) => Quick {
            icon: "minus",
            tip: "Скрыть из списка (x)",
            key: RowKeyAction::ToggleListed,
        },
        (_, false) => Quick {
            icon: "plus",
            tip: "Показать в списке (x)",
            key: RowKeyAction::ToggleListed,
        },
    }
}

/// Описание строки.
#[must_use]
pub fn face(row: &Row) -> Face {
    match row {
        Row::Section(Section::Projects { counter }) => Face::Section {
            title: "Проекты",
            sub: counter.map(|(listed, total)| format!("{listed} из {total}")),
            actions: SectionActions::Add,
        },
        Row::Section(Section::Outside { total }) => Face::Section {
            title: "Не в списке",
            sub: Some(total.to_string()),
            actions: SectionActions::None,
        },
        Row::Section(Section::Sessions { workbench }) => Face::Section {
            title: "Сессии",
            sub: Some(workbench.clone()),
            actions: SectionActions::Sessions,
        },
        Row::Project {
            title,
            listed,
            mark,
            expanded,
            ..
        } => Face::Tree {
            level: 1,
            chevron: Some(*expanded),
            icon: ICON_PROJECT,
            title: title.clone(),
            trail: mark.map(|mark| match mark {
                Mark::Unlisted => "Вне списка",
                Mark::Removed => "Убран",
            }),
            quick: Some(quick(*listed, *mark)),
            more: true,
            selected: false,
        },
        Row::Workbench { title, current, .. } => Face::Tree {
            level: 2,
            chevron: None,
            icon: ICON_WORKBENCH,
            title: title.clone(),
            trail: None,
            quick: None,
            more: false,
            selected: *current,
        },
        Row::Empty {
            registered: true, ..
        } => Face::Note {
            text: "В списке пока нет проектов.".to_owned(),
            actions: vec![NoteAction::Add {
                title: "Выбрать проекты",
            }],
        },
        Row::Empty {
            registered: false,
            removed,
        } => Face::Note {
            text: "В этом воркспейсе пока нет проектов.".to_owned(),
            actions: [NoteAction::Add {
                title: "Добавить проект",
            }]
            .into_iter()
            .chain(removed_link(*removed).map(|title| NoteAction::Catalog { title }))
            .collect(),
        },
        Row::NoHits => Face::Note {
            text: "Ничего не найдено".to_owned(),
            actions: Vec::new(),
        },
        Row::Cap { total } => Face::Note {
            text: format!("Показано {FILTER_LIMIT} из {total}"),
            actions: vec![NoteAction::Catalog {
                title: "Открыть каталог".to_owned(),
            }],
        },
    }
}

/// Граница верхней и нижней частей колонки: номер заголовка «Сессии». Без него нижней части нет.
#[must_use]
pub fn cut(rows: &[Row]) -> usize {
    rows.iter()
        .position(|row| matches!(row, Row::Section(Section::Sessions { .. })))
        .unwrap_or(rows.len())
}

/// Место под открытую строку фильтра хоста над строками верхней части (`.nav-gap` прототипа,
/// `prototype/css/app.css`).
pub const FILTER_GAP: f64 = 32.0;

/// Высота нижней части: по содержимому, но не больше [`BOTTOM_SHARE`] высоты тела. Остаток —
/// верхней части.
#[must_use]
pub fn bottom_height(body: f64, content: f64) -> f64 {
    content.min(body * BOTTOM_SHARE).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(listed: bool, mark: Option<Mark>, expanded: bool) -> Row {
        Row::Project {
            id: "a".into(),
            title: "payments".into(),
            listed,
            mark,
            expanded,
            current: false,
        }
    }

    fn tree(row: &Row) -> (Option<bool>, Option<&'static str>, Option<Quick>, bool) {
        match face(row) {
            Face::Tree {
                chevron,
                trail,
                quick,
                more,
                ..
            } => (chevron, trail, quick, more),
            other => panic!("строка дерева: {other:?}"),
        }
    }

    #[test]
    fn sections_carry_the_counter_the_total_and_the_workbench() {
        let projects = |counter| face(&Row::Section(Section::Projects { counter }));
        assert_eq!(
            projects(Some((4, 45))),
            Face::Section {
                title: "Проекты",
                sub: Some("4 из 45".into()),
                actions: SectionActions::Add,
            }
        );
        // Пустой воркспейс: счётчика нет, `+` остаётся.
        assert_eq!(
            projects(None),
            Face::Section {
                title: "Проекты",
                sub: None,
                actions: SectionActions::Add,
            }
        );
        assert_eq!(
            face(&Row::Section(Section::Outside { total: 120 })),
            Face::Section {
                title: "Не в списке",
                sub: Some("120".into()),
                actions: SectionActions::None,
            }
        );
        assert_eq!(
            face(&Row::Section(Section::Sessions {
                workbench: "main".into()
            })),
            Face::Section {
                title: "Сессии",
                sub: Some("main".into()),
                actions: SectionActions::Sessions,
            }
        );
    }

    #[test]
    fn project_row_names_its_quick_action_by_the_list_and_the_mark() {
        let (chevron, trail, quick, more) = tree(&project(true, None, true));
        assert_eq!((chevron, trail, more), (Some(true), None, true));
        let quick = quick.unwrap();
        assert_eq!(
            (quick.icon, quick.tip, quick.key),
            ("minus", "Скрыть из списка (x)", RowKeyAction::ToggleListed)
        );

        let (chevron, trail, quick, _) = tree(&project(false, Some(Mark::Unlisted), false));
        assert_eq!((chevron, trail), (Some(false), Some("Вне списка")));
        let quick = quick.unwrap();
        assert_eq!(
            (quick.icon, quick.tip, quick.key),
            ("plus", "Показать в списке (x)", RowKeyAction::ToggleListed)
        );

        // Убранный проект сохраняет позицию списка, но возвращается, а не скрывается.
        for listed in [true, false] {
            let (_, trail, quick, _) = tree(&project(listed, Some(Mark::Removed), true));
            assert_eq!(trail, Some("Убран"));
            let quick = quick.unwrap();
            assert_eq!(
                (quick.icon, quick.tip, quick.key),
                ("undo", "Вернуть проект (u)", RowKeyAction::Restore)
            );
        }
    }

    #[test]
    fn workbench_row_is_a_leaf_of_the_second_level() {
        let row = |current| Row::Workbench {
            id: "w".into(),
            title: "feature/sso".into(),
            project: "a".into(),
            current,
        };
        for current in [true, false] {
            assert_eq!(
                face(&row(current)),
                Face::Tree {
                    level: 2,
                    chevron: None,
                    icon: "branch",
                    title: "feature/sso".into(),
                    trail: None,
                    quick: None,
                    more: false,
                    selected: current,
                }
            );
        }
        let Face::Tree { level, icon, .. } = face(&project(true, None, false)) else {
            panic!("строка проекта");
        };
        assert_eq!((level, icon), (1, "folder"));
    }

    #[test]
    fn notes_tell_an_empty_list_from_an_empty_workspace() {
        assert_eq!(
            // Убранные есть и при проектах вне списка, но ссылка — только у пустого воркспейса.
            face(&Row::Empty {
                registered: true,
                removed: 2
            }),
            Face::Note {
                text: "В списке пока нет проектов.".into(),
                actions: vec![NoteAction::Add {
                    title: "Выбрать проекты"
                }],
            }
        );
        let add = NoteAction::Add {
            title: "Добавить проект",
        };
        assert_eq!(
            face(&Row::Empty {
                registered: false,
                removed: 0
            }),
            Face::Note {
                text: "В этом воркспейсе пока нет проектов.".into(),
                actions: vec![add.clone()],
            }
        );
        assert_eq!(
            face(&Row::Empty {
                registered: false,
                removed: 3
            }),
            Face::Note {
                text: "В этом воркспейсе пока нет проектов.".into(),
                actions: vec![
                    add,
                    NoteAction::Catalog {
                        title: "Убранные в каталоге · 3".into()
                    }
                ],
            }
        );
        assert_eq!(
            face(&Row::NoHits),
            Face::Note {
                text: "Ничего не найдено".into(),
                actions: Vec::new(),
            }
        );
        assert_eq!(
            face(&Row::Cap { total: 300 }),
            Face::Note {
                text: "Показано 100 из 300".into(),
                actions: vec![NoteAction::Catalog {
                    title: "Открыть каталог".into()
                }],
            }
        );
        assert_eq!(removed_link(0), None);
        assert_eq!(
            (chevron_tip(true), chevron_tip(false)),
            ("Свернуть", "Раскрыть")
        );
    }

    #[test]
    fn sessions_start_the_bottom_part_capped_by_its_share() {
        let rows = [
            Row::Section(Section::Projects { counter: None }),
            project(true, None, false),
            Row::Section(Section::Sessions {
                workbench: "main".into(),
            }),
        ];
        assert_eq!(cut(&rows), 2);
        // На Home открытой области нет: всё тело — верхняя часть.
        assert_eq!(cut(&rows[..2]), 2);
        assert_eq!(cut(&[]), 0);

        assert!((bottom_height(600.0, 28.0) - 28.0).abs() < f64::EPSILON);
        assert!((bottom_height(600.0, 400.0) - 240.0).abs() < f64::EPSILON);
        assert!(bottom_height(0.0, 28.0).abs() < f64::EPSILON);
    }

    fn cause(project: &str, kind: CauseKindView) -> shellio_plugin_api::CauseView {
        shellio_plugin_api::CauseView {
            id: format!("{project}-{kind:?}"),
            kind,
            project: project.to_owned(),
            title: String::new(),
            related: Vec::new(),
        }
    }

    fn node(id: &str, workbenches: &[&str]) -> shellio_plugin_api::ProjectNode {
        shellio_plugin_api::ProjectNode {
            id: id.to_owned(),
            title: id.to_owned(),
            list_position: Some(0),
            last_opened_at: None,
            roots: Vec::new(),
            workbenches: workbenches
                .iter()
                .map(|id| shellio_plugin_api::WorkbenchNode {
                    id: (*id).to_owned(),
                    title: (*id).to_owned(),
                })
                .collect(),
        }
    }

    #[test]
    fn flags_come_from_the_attention_causes_of_the_project_row() {
        let projections = Projections {
            projects: vec![node("a", &["a1"]), node("b", &[]), node("c", &["c1"])],
            causes: vec![
                cause("a", CauseKindView::AgentWaiting),
                cause("a", CauseKindView::RunFailed),
                cause("b", CauseKindView::RunFailed),
                // Препятствия отметок не дают.
                cause("c", CauseKindView::Assignment),
                cause("c", CauseKindView::ExternalWrite),
                cause("c", CauseKindView::LiveSession),
            ],
            ..Projections::default()
        };
        let row = |id: &str, mark, expanded| Row::Project {
            id: id.into(),
            title: id.into(),
            listed: true,
            mark,
            expanded,
            current: false,
        };
        let both = Flags {
            waiting: true,
            failed: true,
        };
        assert_eq!(flags(&row("a", None, false), &projections), both);
        // Раскрытый проект с областями отметку не показывает, без областей — показывает.
        assert_eq!(flags(&row("a", None, true), &projections), Flags::default());
        assert_eq!(
            flags(&row("b", None, true), &projections),
            Flags {
                waiting: false,
                failed: true,
            }
        );
        assert_eq!(
            flags(&row("c", None, false), &projections),
            Flags::default()
        );
        // Текстовая отметка «Вне списка» и «Убран» занимает место отметок.
        for mark in [Mark::Unlisted, Mark::Removed] {
            assert_eq!(
                flags(&row("a", Some(mark), false), &projections),
                Flags::default()
            );
        }
        // Причина называет проект, а не область: строка области отметки не несёт.
        let workbench = Row::Workbench {
            id: "a1".into(),
            title: "a1".into(),
            project: "a".into(),
            current: false,
        };
        assert_eq!(flags(&workbench, &projections), Flags::default());
        assert_eq!(
            flags(&Row::Section(Section::Outside { total: 1 }), &projections),
            Flags::default()
        );
    }
}
