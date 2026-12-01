//! Таблица тела — `.tbl` прототипа (`K.table`, `app.css:302`): заголовки колонок высотой 26 с
//! линией снизу, строки высотой 28 с линией снизу, поля ячейки 10 по сторонам, `table-layout:
//! fixed` — колонки с шириной её держат, остальные делят остаток поровну, числовые колонки (`.num`)
//! выравнивают текст вправо.
//!
//! Чистая часть: колонки, ячейки, раскладка колонок [`table_columns_layout`] и части ячеек с
//! ключами сверки (ADR-0037) [`cell_parts`]. Вид таблицы строит узлы по этому списку: строки
//! называются id строки, ключи получают по порядку выдачи, как строки `K.table`.

use crate::check_box::CheckState;

/// Высота строки заголовков (`.tbl th { height: 26px }`), линия снизу внутри неё.
pub const TABLE_HEAD_HEIGHT: f64 = 26.0;
/// Высота строки (`.tbl td { height: 28px }`) и её линия снизу (`border-bottom: 1px`).
pub const TABLE_ROW_HEIGHT: f64 = 28.0;
pub const TABLE_LINE: f64 = 1.0;
/// Поле ячейки слева и справа (`padding: 0 10px`).
pub const TABLE_CELL_PAD: f64 = 10.0;
/// Кнопка-значок строки (`.btn.only { width: 22px; height: 22px }`) и её значок (`K.btn`: 13).
pub const TABLE_ACTION: f64 = 22.0;
pub const TABLE_ACTION_ICON: f64 = 13.0;

/// Заголовок колонки.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TableHead {
    /// Общий флажок (`head.<колонка>.box`).
    Check(CheckState),
    /// Подпись (`head.<колонка>.label`).
    Label(String),
    /// Без текста: ключ есть только у ячейки заголовка.
    Blank,
}

/// Колонка таблицы.
#[derive(Debug, Clone, PartialEq)]
pub struct TableColumn {
    /// Имя колонки в узлах и ключах сверки (`ck` колонки `K.table`).
    pub key: String,
    pub head: TableHead,
    /// Ширина колонки (`<col style="width">`); `None` — доля остатка.
    pub width: Option<f64>,
    /// Текст вправо (`.num`).
    pub numeric: bool,
}

/// Кнопка-значок строки (`K.iconBtn`, `.btn.only`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TableAction {
    /// Id нажатия, он же часть имени узла.
    pub id: String,
    pub icon: String,
    /// Подсказка, AX-имя и `accessibilityHelp`.
    pub tip: String,
}

/// Ячейка строки.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TableCell {
    /// Флажок строки (`<колонка>.box`).
    Check(bool),
    /// Название весом 500 и отметка `t-meta` цветом `text-3` через 6 (`.cat-t`).
    Title { label: String, mark: Option<String> },
    /// Подпись (`<колонка>.label`); `mono` — моноширинным шрифтом (`.mono`).
    Text { text: String, mono: bool },
    /// Пустая ячейка: ключ у ячейки есть, текста нет.
    Blank,
    /// Кнопки-значки по порядку; номера ключей — только у показанных.
    Actions(Vec<TableAction>),
}

/// Строка таблицы.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TableRow {
    /// Устойчивый id строки: имя узла и id нажатия.
    pub id: String,
    pub cells: Vec<TableCell>,
    /// Строка под курсором (`tr.on`, заливка `sel`).
    pub on: bool,
    /// Бледная строка (`tr.dim`, текст `text-3`).
    pub dim: bool,
}

/// Место колонки по горизонтали: начало и ширина ячейки.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColumnSpan {
    pub x: f64,
    pub width: f64,
}

impl ColumnSpan {
    /// Место содержимого ячейки внутри полей.
    #[must_use]
    pub fn content(self) -> ColumnSpan {
        ColumnSpan {
            x: self.x + TABLE_CELL_PAD,
            width: (self.width - 2.0 * TABLE_CELL_PAD).max(0.0),
        }
    }
}

/// Раскладка колонок таблицы шириной `width` (`table-layout: fixed; width: 100%`): колонки с
/// шириной держат её, остаток делят поровну колонки без ширины; остатка нет — у них ширина 0.
#[must_use]
pub fn table_columns_layout(width: f64, columns: &[TableColumn]) -> Vec<ColumnSpan> {
    let fixed: f64 = columns.iter().filter_map(|column| column.width).sum();
    let flexible = columns
        .iter()
        .filter(|column| column.width.is_none())
        .count();
    let share = if flexible == 0 {
        0.0
    } else {
        ((width - fixed) / flexible as f64).max(0.0)
    };
    let mut x = 0.0;
    columns
        .iter()
        .map(|column| {
            let span = ColumnSpan {
                x,
                width: column.width.unwrap_or(share),
            };
            x += span.width;
            span
        })
        .collect()
}

/// Начало по вертикали части высотой `size` по середине полосы высотой `extent` (`vertical-align:
/// middle` ячейки): линия снизу стоит внутри полосы.
#[must_use]
pub fn table_middle(extent: f64, size: f64) -> f64 {
    ((extent - size) / 2.0).max(0.0)
}

/// Строка текста ячейки (`.tbl`: кегль 12, `line-height` 18).
const TABLE_TEXT_LINE: f64 = 18.0;
/// Флажок `vertical-align: middle` стоит серединой на половине x-высоты над базовой линией
/// строки текста: его верх ниже начала строки на 3,33 (заголовок и строки паспорта
/// `projects-center`).
const TABLE_CHECK_DROP: f64 = 3.33;

/// Верх флажка в полосе высотой `extent`: строка текста по середине полосы, флажок — от её
/// базовой линии, до пикселя экрана с масштабом 2.
#[must_use]
pub fn table_check_top(extent: f64) -> f64 {
    ((table_middle(extent, TABLE_TEXT_LINE) + TABLE_CHECK_DROP) * 2.0).round() / 2.0
}

/// Высота всей таблицы с `rows` строками: заголовок, строки и половина последней линии, которая
/// при `border-collapse` выходит за строку.
#[must_use]
pub fn table_height(rows: usize) -> f64 {
    TABLE_HEAD_HEIGHT + rows as f64 * TABLE_ROW_HEIGHT + TABLE_LINE / 2.0
}

/// Кадры кнопок-значков ячейки `span` строки высотой `height`: подряд от начала содержимого
/// (`text-align: left`, кнопки `inline-flex` без промежутка), по середине высоты.
#[must_use]
pub fn table_action_frames(span: ColumnSpan, height: f64, count: usize) -> Vec<(f64, f64)> {
    let start = span.content().x;
    let y = table_middle(height, TABLE_ACTION);
    (0..count)
        .map(|index| (start + TABLE_ACTION * index as f64, y))
        .collect()
}

/// Текст строки для чтений списка: подписи ячеек через « · », пустые ячейки и кнопки без текста.
#[must_use]
pub fn table_row_text(row: &TableRow) -> String {
    row.cells
        .iter()
        .filter_map(|cell| match cell {
            TableCell::Check(_) | TableCell::Blank | TableCell::Actions(_) => None,
            TableCell::Title { label, mark } => Some(match mark {
                Some(mark) if !mark.is_empty() => format!("{label} · {mark}"),
                _ => label.clone(),
            }),
            TableCell::Text { text, .. } if text.is_empty() => None,
            TableCell::Text { text, .. } => Some(text.clone()),
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Часть ячейки, у которой есть узел.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CellPart {
    /// Флажок.
    Box,
    /// Название строки.
    Label,
    /// Отметка за названием.
    Mark,
    /// Подпись ячейки.
    Text,
    /// Кнопка: номер среди показанных с нуля и её описание.
    Action { index: usize, action: TableAction },
}

impl CellPart {
    /// Остаток ключа части после ключа ячейки `<ck>.row.<n>.<колонка>`: флажок — `.box`,
    /// название — `.label`, отметка — `.mark`, подпись — `.label`. Кнопки идут от ключа строки:
    /// `<ck>.row.<n>.action.<k>`, как `rowActions` прототипа.
    #[must_use]
    pub fn key_suffix(&self) -> String {
        match self {
            CellPart::Box => ".box".to_owned(),
            CellPart::Label | CellPart::Text => ".label".to_owned(),
            CellPart::Mark => ".mark".to_owned(),
            CellPart::Action { index, .. } => format!(".action.{}", index + 1),
        }
    }

    /// Кнопка ключ берёт от строки, остальные части — от ячейки.
    #[must_use]
    pub fn keyed_from_row(&self) -> bool {
        matches!(self, CellPart::Action { .. })
    }
}

/// Части ячейки с узлами. Пустая подпись части не даёт (`text('')` прототипа).
#[must_use]
pub fn cell_parts(cell: &TableCell) -> Vec<CellPart> {
    match cell {
        TableCell::Check(_) => vec![CellPart::Box],
        TableCell::Title { mark, .. } => {
            let mut parts = vec![CellPart::Label];
            if mark.as_deref().is_some_and(|mark| !mark.is_empty()) {
                parts.push(CellPart::Mark);
            }
            parts
        }
        TableCell::Text { text, .. } if text.is_empty() => Vec::new(),
        TableCell::Text { .. } => vec![CellPart::Text],
        TableCell::Blank => Vec::new(),
        TableCell::Actions(actions) => actions
            .iter()
            .enumerate()
            .map(|(index, action)| CellPart::Action {
                index,
                action: action.clone(),
            })
            .collect(),
    }
}

/// Части заголовка колонки: флажок, подпись или ничего.
#[must_use]
pub fn head_parts(head: &TableHead) -> Vec<CellPart> {
    match head {
        TableHead::Check(_) => vec![CellPart::Box],
        TableHead::Label(text) if text.is_empty() => Vec::new(),
        TableHead::Label(_) => vec![CellPart::Text],
        TableHead::Blank => Vec::new(),
    }
}

/// Ключи сверки таблицы от ключа `ck`: заголовок `<ck>.head.<колонка>`, строка `n` с единицы —
/// `<ck>.row.<n>`, её ячейка — `<ck>.row.<n>.<колонка>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableKeys {
    pub ck: String,
}

impl TableKeys {
    #[must_use]
    pub fn head(&self, column: &str) -> String {
        format!("{}.head.{column}", self.ck)
    }

    #[must_use]
    pub fn row(&self, index: usize) -> String {
        format!("{}.row.{}", self.ck, index + 1)
    }

    #[must_use]
    pub fn cell(&self, index: usize, column: &str) -> String {
        format!("{}.{column}", self.row(index))
    }

    /// Ключ части ячейки строки `index` колонки `column`.
    #[must_use]
    pub fn part(&self, index: usize, column: &str, part: &CellPart) -> String {
        if part.keyed_from_row() {
            format!("{}{}", self.row(index), part.key_suffix())
        } else {
            format!("{}{}", self.cell(index, column), part.key_suffix())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Флажок заголовка 26 — на 7,5, строки 28 — на 8,5 (паспорт: 7,32 и 8,34); таблица из 45
    /// строк — 1286,5.
    #[test]
    fn check_sits_below_the_text_line_and_the_table_counts_every_row() {
        assert_eq!(table_check_top(TABLE_HEAD_HEIGHT), 7.5);
        assert_eq!(table_check_top(TABLE_ROW_HEIGHT), 8.5);
        assert_eq!(table_height(45), 1286.5);
        assert_eq!(table_height(0), 26.5);
    }

    fn column(key: &str, width: Option<f64>) -> TableColumn {
        TableColumn {
            key: key.to_owned(),
            head: TableHead::Label(key.to_owned()),
            width,
            numeric: false,
        }
    }

    /// Каталог шириной 1166: флажок 34, «Проект» и «Папка» делят остаток, затем 78, 68, 116, 76.
    #[test]
    fn fixed_columns_keep_their_width_and_the_rest_share_the_remainder() {
        let columns = [
            column("check", Some(34.0)),
            column("title", None),
            column("folder", None),
            column("workbenches", Some(78.0)),
            column("sessions", Some(68.0)),
            column("opened", Some(116.0)),
            column("actions", Some(76.0)),
        ];
        let spans = table_columns_layout(1166.0, &columns);
        let widths: Vec<f64> = spans.iter().map(|span| span.width).collect();
        assert_eq!(widths, [34.0, 397.0, 397.0, 78.0, 68.0, 116.0, 76.0]);
        assert_eq!(spans[2].x, 431.0);
        assert_eq!(spans[6].x + spans[6].width, 1166.0);
        assert_eq!(
            spans[1].content(),
            ColumnSpan {
                x: 44.0,
                width: 377.0
            }
        );
        let narrow = [
            column("check", Some(34.0)),
            column("title", None),
            column("sessions", Some(68.0)),
            column("actions", Some(76.0)),
        ];
        let spans = table_columns_layout(558.0, &narrow);
        assert_eq!(spans[1].width, 380.0);
        let tight = table_columns_layout(100.0, &narrow);
        assert_eq!(tight[1].width, 0.0);
    }

    /// Флажок и кнопки встают по середине строки, кнопки — подряд от поля ячейки; текст строки
    /// собирает подписи без пустых ячеек.
    #[test]
    fn parts_sit_in_the_middle_and_actions_follow_the_cell_pad() {
        assert_eq!(table_middle(TABLE_ROW_HEIGHT, 14.0), 7.0);
        assert_eq!(table_middle(TABLE_HEAD_HEIGHT, 14.0), 6.0);
        let span = ColumnSpan {
            x: 1000.0,
            width: 76.0,
        };
        assert_eq!(
            table_action_frames(span, TABLE_ROW_HEIGHT, 2),
            [(1010.0, 3.0), (1032.0, 3.0)]
        );
        let row = TableRow {
            id: "a".to_owned(),
            cells: vec![
                TableCell::Check(true),
                TableCell::Title {
                    label: "A".to_owned(),
                    mark: Some("Убран".to_owned()),
                },
                TableCell::Text {
                    text: "/src/a".to_owned(),
                    mono: true,
                },
                TableCell::Blank,
                TableCell::Actions(Vec::new()),
            ],
            on: false,
            dim: true,
        };
        assert_eq!(table_row_text(&row), "A · Убран · /src/a");
    }

    /// Ключи как у `K.table` каталога: ячейка `row.<n>.<колонка>`, флажок `.box`, название
    /// `.label` и `.mark`, подпись `.label`, кнопки от строки и только показанные; пустая ячейка
    /// частей не даёт.
    #[test]
    fn cell_parts_follow_the_keys_of_the_prototype_table() {
        let keys = TableKeys {
            ck: "zone.center.part.1.body.table".to_owned(),
        };
        let title = TableCell::Title {
            label: "Shellio".to_owned(),
            mark: Some("В списке".to_owned()),
        };
        let parts: Vec<String> = cell_parts(&title)
            .iter()
            .map(|part| keys.part(0, "title", part))
            .collect();
        assert_eq!(
            parts,
            [
                "zone.center.part.1.body.table.row.1.title.label",
                "zone.center.part.1.body.table.row.1.title.mark"
            ]
        );
        let unmarked = TableCell::Title {
            label: "A".to_owned(),
            mark: None,
        };
        assert_eq!(cell_parts(&unmarked), [CellPart::Label]);
        assert_eq!(
            keys.part(1, "check", &cell_parts(&TableCell::Check(true))[0]),
            "zone.center.part.1.body.table.row.2.check.box"
        );
        assert!(cell_parts(&TableCell::Blank).is_empty());
        assert!(
            cell_parts(&TableCell::Text {
                text: String::new(),
                mono: false
            })
            .is_empty()
        );
        let more = TableAction {
            id: "more".to_owned(),
            icon: "more".to_owned(),
            tip: "Действия".to_owned(),
        };
        // У убранного проекта кнопки списка нет: «Действия» — первая.
        let actions = cell_parts(&TableCell::Actions(vec![more]));
        assert_eq!(
            keys.part(2, "actions", &actions[0]),
            "zone.center.part.1.body.table.row.3.action.1"
        );
        assert_eq!(
            keys.head("sessions"),
            "zone.center.part.1.body.table.head.sessions"
        );
        assert_eq!(
            head_parts(&TableHead::Check(CheckState::Mixed)),
            [CellPart::Box]
        );
        assert!(head_parts(&TableHead::Blank).is_empty());
        assert_eq!(
            head_parts(&TableHead::Label("Проект".to_owned()))[0].key_suffix(),
            ".label"
        );
    }
}
