//! Форма папок в теле sheet — разметка `S.projAdd` прототипа (`prototype/js/core/projects.js`):
//! вкладки-сегменты `K.seg` в `margin: 2px 0 10px`, подпись `.form-l`, поле `.field` (у папок —
//! `textarea` в три строки) с кнопкой справа (`display: flex; gap: 8px`), примечание `.add-note`
//! и список `.add-list` из строк `.row.quiet` с моноширинным путём, подписью и малыми кнопками
//! справа (`.row-r`), у находки поиска — галочка `.scan-show` справа от строки. Чистая часть —
//! состав и раскладка [`sheet_folders_layout`].

use crate::button::{BUTTON_HEIGHT, SMALL_BUTTON_HEIGHT};
use crate::chrome_bar::Frame;
use crate::context_bar::segments_layout;
use crate::popover_rows::{ROW_MARGIN, ROW_PAD_Y};
use crate::sheet_form::SheetFormButton;

/// Вкладки: `<div style="margin:2px 0 10px">`. Верхнее поле схлопывается за край содержимого
/// тела sheet, и содержимое начинается ниже на него.
pub const FOLDERS_LEAD: f64 = 2.0;
const TABS_BOTTOM: f64 = 10.0;
/// Подпись поля (`.form-l { margin: 10px 0 4px }`): верхнее поле после вкладок схлопывается с их
/// нижним.
const LABEL_TOP: f64 = 10.0;
const LABEL_BOTTOM: f64 = 4.0;
/// Поле и кнопка справа (`gap: 8px`).
const FIELD_GAP: f64 = 8.0;
/// Примечание и кнопка выбора папок под полем (`.add-note { margin-top: 8px }`).
const NOTE_TOP: f64 = 8.0;
/// Список строк (`.add-list { margin-top: 10px }`).
const LIST_TOP: f64 = 10.0;
/// Поля строки по краям (`.row { padding: 2px 8px }`).
const ROW_PAD_X: f64 = 8.0;
/// Промежуток строки и галочки справа (`.scan-row { gap: 8px }`), кнопок в `.row-r` (`gap: 6px`).
const SHOW_GAP: f64 = 8.0;
const TRAIL_GAP: f64 = 6.0;
/// Галочка `.check` и промежуток до её подписи (`.scan-show { gap: 6px }`).
pub const CHECK_SIZE: f64 = 14.0;
const CHECK_GAP: f64 = 6.0;

/// Вкладка-сегмент. Недоступная не переключается и объясняет себя подсказкой и AX-help.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetTab {
    pub title: String,
    pub on: bool,
    pub enabled: bool,
    pub help: Option<String>,
}

/// Поле формы с подписью и, может быть, обычной кнопкой справа («Найти»).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetFolderField {
    pub label: String,
    /// Значение у владельца. Поле его не перебивает, пока оно совпадает с введённым.
    pub value: String,
    pub placeholder: String,
    /// Строк поля: больше одной — многострочное поле, где `Enter` переводит строку.
    pub lines: usize,
    pub button: Option<SheetFormButton>,
}

/// Галочка справа от строки с подписью (`.scan-show`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetShow {
    pub label: String,
    pub on: bool,
}

/// Строка списка: путь моноширинным, подпись под ним, малые кнопки справа или галочка.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetFolderRow {
    /// Id строки в намерениях и в имени узла `ui.inspect`.
    pub id: String,
    pub title: String,
    pub sub: Option<String>,
    pub buttons: Vec<SheetFormButton>,
    pub show: Option<SheetShow>,
}

/// Форма папок: вкладки, поле, кнопка выбора папок, примечание и строки. Пустые части не
/// занимают места.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetFolders {
    pub tabs: Vec<SheetTab>,
    pub field: Option<SheetFolderField>,
    /// Малая кнопка под полем: системный выбор папок.
    pub choose: Option<SheetFormButton>,
    pub note: Option<String>,
    pub rows: Vec<SheetFolderRow>,
}

impl SheetFolders {
    /// Верхнее поле первой части, которое схлопывается за край содержимого тела.
    #[must_use]
    pub fn lead(&self) -> f64 {
        match (self.tabs.is_empty(), self.field.is_some()) {
            (false, _) => FOLDERS_LEAD,
            (true, true) => LABEL_TOP,
            (true, false) => 0.0,
        }
    }
}

/// Измеренная строка: высота набора и ширины её кнопок и галочки с подписью.
#[derive(Clone, Debug, PartialEq)]
pub struct SheetFolderRowSpec {
    /// Высота названия с подписью.
    pub text: f64,
    /// Ширины малых кнопок слева направо.
    pub buttons: Vec<f64>,
    /// Ширина подписи галочки справа.
    pub show: Option<f64>,
}

/// Измеренные части формы.
#[derive(Clone, Debug, PartialEq)]
pub struct SheetFoldersSpec {
    /// Ширины подписей вкладок; пусто — вкладок нет.
    pub tabs: Vec<f64>,
    pub label_line: f64,
    /// Высота поля; `None` — поля нет.
    pub field: Option<f64>,
    /// Ширина кнопки справа от поля.
    pub field_button: Option<f64>,
    /// Ширина кнопки выбора папок.
    pub choose: Option<f64>,
    pub note: Option<f64>,
    /// Наименьшая высота строки (`--row`).
    pub row: f64,
    pub rows: Vec<SheetFolderRowSpec>,
}

/// Кадры строки.
#[derive(Clone, Debug, PartialEq)]
pub struct SheetFolderRowFrames {
    pub row: Frame,
    /// Малые кнопки в строке слева направо.
    pub buttons: Vec<Frame>,
    /// Галочка и её подпись справа от строки.
    pub show: Option<(Frame, Frame)>,
}

/// Кадры частей формы в содержимом тела, начало сверху слева.
#[derive(Clone, Debug, PartialEq)]
pub struct SheetFoldersLayout {
    /// Рамка вкладок и кадры сегментов в ней.
    pub tabs: Option<(Frame, Vec<Frame>)>,
    pub label: Option<Frame>,
    pub field: Option<Frame>,
    pub field_button: Option<Frame>,
    pub choose: Option<Frame>,
    pub note: Option<Frame>,
    pub rows: Vec<SheetFolderRowFrames>,
    pub height: f64,
}

/// Раскладка формы шириной `width`. Верхнее поле первой части — [`SheetFolders::lead`] вне формы.
#[must_use]
pub fn sheet_folders_layout(width: f64, spec: &SheetFoldersSpec) -> SheetFoldersLayout {
    let width = width.max(0.0);
    let mut y = 0.0;
    let tabs = (!spec.tabs.is_empty()).then(|| {
        let texts: Vec<(f64, Option<f64>)> = spec.tabs.iter().map(|&w| (w, None)).collect();
        let (items, size) = segments_layout(&texts);
        let frame = Frame::new(0.0, y, size.width, size.height);
        y += size.height + TABS_BOTTOM;
        (frame, items.into_iter().map(|(frame, ..)| frame).collect())
    });
    let (label, field, field_button) = match spec.field {
        Some(height) => {
            // Верхнее поле подписи схлопнуто с нижним полем вкладок или за край содержимого.
            let label = Frame::new(0.0, y, width, spec.label_line);
            y += spec.label_line + LABEL_BOTTOM;
            let (field, button) = match spec.field_button {
                Some(button) => {
                    let field = Frame::new(0.0, y, (width - FIELD_GAP - button).max(0.0), height);
                    let row = height.max(BUTTON_HEIGHT);
                    let button = Frame::new(
                        width - button,
                        y + (row - BUTTON_HEIGHT) / 2.0,
                        button,
                        BUTTON_HEIGHT,
                    );
                    let field = Frame::new(field.x, y + (row - height) / 2.0, field.width, height);
                    y += row;
                    (field, Some(button))
                }
                None => {
                    let field = Frame::new(0.0, y, width, height);
                    y += height;
                    (field, None)
                }
            };
            (Some(label), Some(field), button)
        }
        None => (None, None, None),
    };
    let choose = spec.choose.map(|choose| {
        y += NOTE_TOP;
        let frame = Frame::new(0.0, y, choose, SMALL_BUTTON_HEIGHT);
        y += SMALL_BUTTON_HEIGHT;
        frame
    });
    let note = spec.note.map(|note| {
        y += NOTE_TOP;
        let frame = Frame::new(0.0, y, width, note);
        y += note;
        frame
    });
    if !spec.rows.is_empty() && (tabs.is_some() || field.is_some() || note.is_some()) {
        y += LIST_TOP;
    }
    let rows = spec
        .rows
        .iter()
        .map(|row| {
            let height = (2.0 * ROW_PAD_Y + row.text).max(spec.row);
            let show_width = row.show.map(|label| CHECK_SIZE + CHECK_GAP + label);
            let row_width =
                (width - 2.0 * ROW_MARGIN - show_width.map_or(0.0, |show| SHOW_GAP + show))
                    .max(0.0);
            let frame = Frame::new(ROW_MARGIN, y, row_width, height);
            let mut right = frame.x + frame.width - ROW_PAD_X;
            let mut buttons: Vec<Frame> = row
                .buttons
                .iter()
                .rev()
                .map(|&button| {
                    right -= button;
                    let frame = Frame::new(
                        right,
                        y + (height - SMALL_BUTTON_HEIGHT) / 2.0,
                        button,
                        SMALL_BUTTON_HEIGHT,
                    );
                    right -= TRAIL_GAP;
                    frame
                })
                .collect();
            buttons.reverse();
            let show = row.show.zip(show_width).map(|(label, show)| {
                let x = width - show;
                let check = Frame::new(x, y + (height - CHECK_SIZE) / 2.0, CHECK_SIZE, CHECK_SIZE);
                let text = Frame::new(x + CHECK_SIZE + CHECK_GAP, y, label, height);
                (check, text)
            });
            y += height;
            SheetFolderRowFrames {
                row: frame,
                buttons,
                show,
            }
        })
        .collect();
    SheetFoldersLayout {
        tabs,
        label,
        field,
        field_button,
        choose,
        note,
        rows,
        height: y,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> SheetFoldersSpec {
        SheetFoldersSpec {
            tabs: vec![36.0, 80.0, 90.0],
            label_line: 18.0,
            field: Some(68.0),
            field_button: None,
            choose: None,
            note: None,
            row: 30.0,
            rows: Vec::new(),
        }
    }

    fn folders(tabs: bool, field: bool) -> SheetFolders {
        SheetFolders {
            tabs: if tabs {
                vec![SheetTab {
                    title: "Папки".to_owned(),
                    on: true,
                    enabled: true,
                    help: None,
                }]
            } else {
                Vec::new()
            },
            field: field.then(|| SheetFolderField {
                label: "Папки, по одной на строку".to_owned(),
                value: String::new(),
                placeholder: "~/src/my-project".to_owned(),
                lines: 3,
                button: None,
            }),
            choose: None,
            note: None,
            rows: Vec::new(),
        }
    }

    /// Верхнее поле первой части уходит за край содержимого: у вкладок 2, у подписи 10.
    #[test]
    fn lead_is_the_margin_of_the_first_part() {
        assert_eq!(folders(true, true).lead(), 2.0);
        assert_eq!(folders(false, true).lead(), 10.0);
        assert_eq!(folders(false, false).lead(), 0.0);
    }

    /// «Папки»: сегменты высотой 22 в рамке 1, ниже на 10 подпись (её поле схлопнуто), поле во
    /// всю ширину через 4.
    #[test]
    fn tabs_label_and_field_stack_by_the_css_of_the_prototype() {
        let frames = sheet_folders_layout(552.0, &spec());
        let (group, items) = frames.tabs.expect("вкладки");
        assert_eq!(group.y, 0.0);
        assert_eq!(group.height, 24.0);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0], Frame::new(1.0, 1.0, 54.0, 22.0));
        assert_eq!(frames.label, Some(Frame::new(0.0, 34.0, 552.0, 18.0)));
        assert_eq!(frames.field, Some(Frame::new(0.0, 56.0, 552.0, 68.0)));
        assert_eq!(frames.field_button, None);
        assert_eq!(frames.height, 124.0);
    }

    /// «Найти в папке»: кнопка обычной высоты справа от поля через 8, обе по середине строки.
    #[test]
    fn find_button_sits_right_of_the_field() {
        let mut spec = spec();
        spec.field = Some(32.0);
        spec.field_button = Some(60.0);
        spec.note = Some(18.0);
        let frames = sheet_folders_layout(552.0, &spec);
        assert_eq!(frames.field, Some(Frame::new(0.0, 56.0, 484.0, 32.0)));
        assert_eq!(
            frames.field_button,
            Some(Frame::new(492.0, 59.0, 60.0, 26.0))
        );
        assert_eq!(frames.note, Some(Frame::new(0.0, 96.0, 552.0, 18.0)));
        assert_eq!(frames.height, 114.0);
    }

    /// Выбор папок — малая кнопка через 8 под полем; список — через 10, строки без полей по краям
    /// на 4, малые кнопки у правого края через 6, по середине строки.
    #[test]
    fn rows_carry_small_buttons_at_the_right_edge() {
        let mut spec = spec();
        spec.choose = Some(110.0);
        spec.rows = vec![
            SheetFolderRowSpec {
                text: 32.0,
                buttons: vec![80.0, 110.0],
                show: None,
            },
            SheetFolderRowSpec {
                text: 18.0,
                buttons: Vec::new(),
                show: None,
            },
        ];
        let frames = sheet_folders_layout(552.0, &spec);
        assert_eq!(frames.choose, Some(Frame::new(0.0, 132.0, 110.0, 22.0)));
        let first = &frames.rows[0];
        assert_eq!(first.row, Frame::new(4.0, 164.0, 544.0, 36.0));
        assert_eq!(
            first.buttons,
            vec![
                Frame::new(344.0, 171.0, 80.0, 22.0),
                Frame::new(430.0, 171.0, 110.0, 22.0),
            ]
        );
        assert_eq!(frames.rows[1].row, Frame::new(4.0, 200.0, 544.0, 30.0));
        assert_eq!(frames.height, 230.0);
    }

    /// Итоги поиска без вкладок и поля: список с самого верха, галочка «Показать слева» справа
    /// от строки через 8, её подпись через 6.
    #[test]
    fn show_check_follows_the_row() {
        let spec = SheetFoldersSpec {
            tabs: Vec::new(),
            label_line: 18.0,
            field: None,
            field_button: None,
            choose: None,
            note: None,
            row: 30.0,
            rows: vec![SheetFolderRowSpec {
                text: 32.0,
                buttons: Vec::new(),
                show: Some(100.0),
            }],
        };
        let frames = sheet_folders_layout(552.0, &spec);
        let row = &frames.rows[0];
        assert_eq!(row.row, Frame::new(4.0, 0.0, 416.0, 36.0));
        assert_eq!(
            row.show,
            Some((
                Frame::new(432.0, 11.0, 14.0, 14.0),
                Frame::new(452.0, 0.0, 100.0, 36.0),
            ))
        );
        assert_eq!(frames.height, 36.0);
    }
}
