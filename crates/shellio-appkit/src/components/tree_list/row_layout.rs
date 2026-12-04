//! Геометрия строки `TreeList`: высота по виду строки, места её частей и краска состояний.
//!
//! Чистая часть: вид меряет тексты, спрашивает раскладку и кладёт подвиды по её местам. Стиль
//! `Plain` повторяет прежнюю строку дерева, стиль `Nav` — строки навигатора прототипа (`.tree`,
//! `.sect`, `.nav-none` в `prototype/css/app.css`).

use super::model::{TreeFlag, TreeLook, TreeRowKind};
use crate::button::SMALL_BUTTON_HEIGHT;

/// Строка `.tree`: высота, поля, промежуток частей, сдвиг уровня.
const NAV_ROW: f64 = 26.0;
const NAV_PAD: f64 = 8.0;
const NAV_GAP: f64 = 7.0;
const NAV_LEVEL: f64 = 36.0;
/// `.tree-chev`: поле 16×20 с полями −2 по сторонам, в потоке занимает 12.
const NAV_CHEVRON: Size = Size::new(16.0, 20.0);
const NAV_CHEVRON_PULL: f64 = 2.0;
pub(super) const NAV_ICON: f64 = 14.0;
/// `.tree-more`: кнопка строки.
const NAV_ACTION: f64 = 20.0;
/// Значок кнопки строки и заголовка раздела: `icon(…, 13)` прототипа.
const NAV_ACTION_ICON: f64 = 13.0;
/// `.sect`: высота, поля сверху (обычное и у первой строки части) и снизу, промежутки.
const SECTION_ROW: f64 = 22.0;
const SECTION_TOP: f64 = 14.0;
const SECTION_TOP_LEADING: f64 = 2.0;
const SECTION_BOTTOM: f64 = 2.0;
const SECTION_GAP: f64 = 6.0;
const SECTION_ACTION_GAP: f64 = 2.0;
/// Кнопка заголовка раздела `.sect-a .ib`.
const SECTION_ACTION: f64 = 22.0;
/// `.nav-none`: поля текста.
const NOTE_PAD_X: f64 = 8.0;
const NOTE_PAD_Y: f64 = 6.0;
/// Отступ малой кнопки текста без выбора (`.nav-none .btn { margin-top: 8px }`) и ссылки
/// (`.nav-none .lnk { margin-top: 4px }`).
const NOTE_BUTTON_GAP: f64 = 8.0;
const NOTE_LINK_GAP: f64 = 4.0;
/// Поля ссылки (`.lnk { padding: 2px 6px }`).
pub(crate) const NOTE_LINK_PAD: (f64, f64) = (6.0, 2.0);
/// Прежняя строка дерева: поле треугольника, отступ текста от него и правый отступ.
/// Плашка оставленного запроса `.nav-filter` (`prototype/css/app.css:559`): высота 24, поле снизу
/// 2, промежуток 6, значок 12, знак сброса 11.
const QUERY_ROW: f64 = 24.0;
const QUERY_BOTTOM: f64 = 2.0;
const QUERY_GAP: f64 = 6.0;
pub(super) const QUERY_ICON: f64 = 12.0;
pub(super) const QUERY_CLEAR: f64 = 11.0;
/// Имя значка плашки запроса в наборе прототипа.
pub(super) const QUERY_ICON_NAME: &str = "filter";

/// Поле имени `.tree-rn` (`prototype/css/app.css:575`): высота 22.
const EDIT_FIELD: f64 = 22.0;

/// Отметки внимания `.flags` (`prototype/css/app.css:89`, `:111`): точка 7, промежуток 6.
pub(super) const FLAG_DOT: f64 = 7.0;
const FLAG_GAP: f64 = 6.0;

const PLAIN_DISCLOSURE: f64 = 16.0;
const PLAIN_TEXT_GAP: f64 = 2.0;
const PLAIN_TEXT_INSET: f64 = 6.0;

/// Стиль строк дерева.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TreeStyle {
    /// Строка высотой токена `row`: треугольник и текст, оформление узла не рисуется.
    #[default]
    Plain,
    /// Строки навигатора прототипа: значок, отметка, кнопки, заголовки разделов и тексты.
    Nav,
}

/// Размер измеренной части.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

impl Size {
    pub const fn new(width: f64, height: f64) -> Size {
        Size { width, height }
    }
}

/// Кнопка с подписью под текстом строки `Note`: размер и отступ от предыдущей части. Отступ знает
/// вид: кнопка прототипа отступает на 8, ссылка — на 4.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TreeTitled {
    pub size: Size,
    pub gap: f64,
    /// Кнопка встаёт у правого края текста: ссылка `.lnk` — блок с `margin-left: auto`
    /// (`.nav-none .lnk { display: block }`).
    pub end: bool,
}

/// То, что вид знает о строке помимо оформления узла.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TreeRowInput {
    pub style: TreeStyle,
    /// Уровень узла в дереве: корень — 0.
    pub level: usize,
    /// У узла есть треугольник раскрытия.
    pub expandable: bool,
    /// Ширина строки.
    pub width: f64,
    /// Высота строки стиля `Plain` — токен `row`.
    pub row: f64,
    /// Заголовок раздела встаёт без большого поля сверху: он первый в верхней части списка или
    /// идёт сразу за плашкой фильтра. Заголовок нижней части и заголовок под открытой строкой
    /// фильтра поле сохраняют (`.nav-top > .sect:first-child`, `.nav-top > .nav-filter + .sect`).
    pub leading: bool,
    /// Строка выбрана: у навигатора это строка курсора.
    pub selected: bool,
    /// Дерево в панели с фокусом при клавиатурной навигации: курсор показан.
    pub keyboard: bool,
    /// Строка под указателем.
    pub hover: bool,
    /// Измеренный текст: ширина одной строкой и высота (у `Note` — с переносом по ширине).
    pub text: Size,
    /// Измеренные подпись раздела и отметка.
    pub sub: Size,
    pub trail: Size,
}

/// Место части в строке. `y` — от верхнего края строки.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TreeSlot {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl TreeSlot {
    /// Начало по вертикали от нижнего края строки высотой `row` — для вида без переворота оси.
    pub fn y_from_bottom(&self, row: f64) -> f64 {
        row - self.y - self.height
    }
}

/// Краска состояний строки.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TreeRowPaint {
    /// Заливка выделения полосы строки.
    pub fill: bool,
    /// Линия курсора в один пиксель внутри полосы.
    pub ring: bool,
    /// Текст средним весом.
    pub medium: bool,
}

/// Раскладка строки.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TreeRowPlan {
    /// Высота строки вместе с её внешними полями.
    pub height: f64,
    /// Полоса строки без внешних полей: в ней заливка и линия курсора.
    pub band: TreeSlot,
    pub chevron: Option<TreeSlot>,
    pub icon: Option<TreeSlot>,
    pub text: TreeSlot,
    pub sub: Option<TreeSlot>,
    pub trail: Option<TreeSlot>,
    /// Показанные кнопки: номер в `TreeLook::actions` и место. Скрытой кнопки в списке нет.
    pub actions: Vec<(usize, TreeSlot)>,
    pub paint: TreeRowPaint,
}

/// Раскладка строки с оформлением `look`. `titled` — измеренные кнопки с подписью строки `Note` в
/// порядке `look.actions`; у других строк не читается.
pub fn row_plan(look: &TreeLook, input: &TreeRowInput, titled: &[TreeTitled]) -> TreeRowPlan {
    match input.style {
        TreeStyle::Plain => plain(input),
        TreeStyle::Nav => match look.kind {
            TreeRowKind::Item => nav_item(look, input),
            TreeRowKind::Section => section(look, input),
            TreeRowKind::Note => note(look, input, titled),
            TreeRowKind::Query => query(look, input),
        },
    }
}

/// Высота строки без измерения её однострочных частей: её спрашивает источник дерева.
pub fn row_height(look: &TreeLook, input: &TreeRowInput, titled: &[TreeTitled]) -> f64 {
    row_plan(look, input, titled).height
}

/// Кнопки с подписью строки `Note` по её действиям без ширины: высоту строки они задают и без
/// неё, ширину ставит вид по своим контролам. Кнопка — малая `.btn.small`, ссылка — строка текста
/// высотой `line` с полями. У других строк кнопок с подписью нет.
pub fn note_titled(look: &TreeLook, line: f64) -> Vec<TreeTitled> {
    if look.kind != TreeRowKind::Note {
        return Vec::new();
    }
    look.actions
        .iter()
        .map(|action| {
            if action.link {
                TreeTitled {
                    size: Size::new(0.0, line + 2.0 * NOTE_LINK_PAD.1),
                    gap: NOTE_LINK_GAP,
                    end: true,
                }
            } else {
                TreeTitled {
                    size: Size::new(0.0, SMALL_BUTTON_HEIGHT),
                    gap: NOTE_BUTTON_GAP,
                    end: false,
                }
            }
        })
        .collect()
}

/// Ширина текста строки `Note` в строке шириной `width`: по ней вид меряет высоту с переносом.
pub(super) fn note_text_width(width: f64) -> f64 {
    (width - 2.0 * NOTE_PAD_X).max(0.0)
}

/// Смещение прокрутки, при котором строка с верхним краем `top` и высотой `height` видна целиком
/// в окне высотой `visible` со смещением `offset`; `None` — строка уже видна. Сдвиг наименьший, у
/// окна без высоты прокрутки нет. Для дерева со строками разной высоты.
pub(super) fn reveal_span(top: f64, height: f64, offset: f64, visible: f64) -> Option<f64> {
    if visible <= 0.0 {
        return None;
    }
    let bottom = top + height;
    if top < offset {
        Some(top)
    } else if bottom > offset + visible {
        Some((bottom - visible).max(0.0))
    } else {
        None
    }
}

/// Сторона значка треугольника раскрытия стиля `Nav`: `K.navTree` прототипа, `icon(…, 12)`.
pub(super) const NAV_CHEVRON_ICON: f64 = 12.0;

/// Значок треугольника раскрытия стиля `Nav`: `chevD` у раскрытого узла, `chevR` у свёрнутого.
pub(super) fn chevron_icon(expanded: bool) -> &'static str {
    if expanded { "chevD" } else { "chevR" }
}

/// Место значка в поле треугольника размером `field`: по центру, как содержимое `.tree-chev`.
pub(super) fn chevron_slot(field: Size) -> TreeSlot {
    TreeSlot {
        x: (field.width - NAV_CHEVRON_ICON) / 2.0,
        y: (field.height - NAV_CHEVRON_ICON) / 2.0,
        width: NAV_CHEVRON_ICON,
        height: NAV_CHEVRON_ICON,
    }
}

fn middle(band: &TreeSlot, x: f64, size: Size) -> TreeSlot {
    TreeSlot {
        x,
        y: band.y + (band.height - size.height) / 2.0,
        width: size.width,
        height: size.height,
    }
}

/// Прежняя строка: середина считается от нижнего края вниз до целого, как в виде без переворота.
fn plain(input: &TreeRowInput) -> TreeRowPlan {
    let row = input.row;
    let band = TreeSlot {
        x: 0.0,
        y: 0.0,
        width: input.width,
        height: row,
    };
    let centered = |x: f64, size: Size| TreeSlot {
        x,
        y: row - size.height - ((row - size.height) / 2.0).floor(),
        width: size.width,
        height: size.height,
    };
    let left = PLAIN_DISCLOSURE + PLAIN_TEXT_GAP;
    TreeRowPlan {
        height: row,
        band,
        chevron: input
            .expandable
            .then(|| centered(0.0, Size::new(PLAIN_DISCLOSURE, PLAIN_DISCLOSURE))),
        icon: None,
        text: centered(
            left,
            Size::new(
                (input.width - left - PLAIN_TEXT_INSET).max(0.0),
                input.text.height,
            ),
        ),
        sub: None,
        trail: None,
        actions: Vec::new(),
        paint: TreeRowPaint {
            fill: input.selected,
            ring: false,
            medium: false,
        },
    }
}

/// Строка `.tree`: треугольник, значок, название; справа отметка и кнопки. Кнопка без закрепления
/// видна под указателем и под курсором, отметка при этом уступает ей место.
fn nav_item(look: &TreeLook, input: &TreeRowInput) -> TreeRowPlan {
    let band = TreeSlot {
        x: 0.0,
        y: 0.0,
        width: input.width,
        height: NAV_ROW,
    };
    if look.edit.is_some() {
        return edit(look, input, band);
    }
    let ring = input.selected && input.keyboard;
    let hot = input.hover || ring;
    let mut x = NAV_PAD + NAV_LEVEL * input.level as f64;
    let chevron = input.expandable.then(|| {
        let slot = middle(&band, x - NAV_CHEVRON_PULL, NAV_CHEVRON);
        x += NAV_CHEVRON.width - 2.0 * NAV_CHEVRON_PULL + NAV_GAP;
        slot
    });
    let icon = look.icon.as_ref().map(|_| {
        let slot = middle(&band, x, Size::new(NAV_ICON, NAV_ICON));
        x += NAV_ICON + NAV_GAP;
        slot
    });
    // Значок последней кнопки стоит у края содержимого, как отметка: поле кнопки заходит в отступ
    // на половину разницы со значком (`.tree-more:last-child`).
    let mut right = input.width - NAV_PAD;
    let mut actions = Vec::new();
    for (index, action) in look.actions.iter().enumerate().rev() {
        if !(hot || action.pinned) {
            continue;
        }
        // Соседние кнопки стоят вплотную (`.tree-more + .tree-more`): промежуток между значками
        // дают их поля, промежуток строки идёт только перед отметкой и текстом.
        if actions.is_empty() {
            right += (NAV_ACTION - NAV_ACTION_ICON) / 2.0;
        }
        right -= NAV_ACTION;
        actions.push((
            index,
            middle(&band, right, Size::new(NAV_ACTION, NAV_ACTION)),
        ));
    }
    if !actions.is_empty() {
        right -= NAV_GAP;
    }
    actions.reverse();
    let trail = (look.trail.is_some() || !look.flags.is_empty()).then(|| {
        right -= input.trail.width;
        let slot = middle(&band, right, input.trail);
        right -= NAV_GAP;
        slot
    });
    let text = middle(
        &band,
        x,
        Size::new(
            (right - x).max(0.0).min(input.text.width),
            input.text.height,
        ),
    );
    TreeRowPlan {
        height: NAV_ROW,
        band,
        chevron,
        icon,
        text,
        sub: None,
        trail,
        actions,
        paint: TreeRowPaint {
            fill: look.current,
            ring,
            medium: look.current,
        },
    }
}

/// Строка с полем имени `.tree.tree-edit`: значок и поле до правого поля строки. Треугольника,
/// отметки и кнопок нет, место текста — место поля.
fn edit(look: &TreeLook, input: &TreeRowInput, band: TreeSlot) -> TreeRowPlan {
    let mut x = NAV_PAD + NAV_LEVEL * input.level as f64;
    let icon = look.icon.as_ref().map(|_| {
        let slot = middle(&band, x, Size::new(NAV_ICON, NAV_ICON));
        x += NAV_ICON + NAV_GAP;
        slot
    });
    let text = middle(
        &band,
        x,
        Size::new((input.width - NAV_PAD - x).max(0.0), EDIT_FIELD),
    );
    TreeRowPlan {
        height: NAV_ROW,
        band,
        chevron: None,
        icon,
        text,
        sub: None,
        trail: None,
        actions: Vec::new(),
        paint: TreeRowPaint::default(),
    }
}

/// Заголовок `.sect`: текст, подпись, кнопки у правого края. Кнопки без закрепления видны под
/// указателем: курсора у заголовка нет.
fn section(look: &TreeLook, input: &TreeRowInput) -> TreeRowPlan {
    let top = if input.leading {
        SECTION_TOP_LEADING
    } else {
        SECTION_TOP
    };
    let band = TreeSlot {
        x: 0.0,
        y: top,
        width: input.width,
        height: SECTION_ROW,
    };
    let mut right = input.width - NAV_PAD;
    let mut actions = Vec::new();
    for (index, action) in look.actions.iter().enumerate().rev() {
        if !(input.hover || action.pinned) {
            continue;
        }
        // Значок последней кнопки раздела стоит у края содержимого (`.sect-a .ib.sm:last-child`).
        if actions.is_empty() {
            right += (SECTION_ACTION - NAV_ACTION_ICON) / 2.0;
        } else {
            right -= SECTION_ACTION_GAP;
        }
        right -= SECTION_ACTION;
        actions.push((
            index,
            middle(&band, right, Size::new(SECTION_ACTION, SECTION_ACTION)),
        ));
    }
    if !actions.is_empty() {
        right -= SECTION_GAP;
    }
    actions.reverse();
    let text = middle(
        &band,
        NAV_PAD,
        Size::new(
            input.text.width.min((right - NAV_PAD).max(0.0)),
            input.text.height,
        ),
    );
    let sub = look.sub.as_ref().map(|_| {
        let x = text.x + text.width + SECTION_GAP;
        middle(
            &band,
            x,
            Size::new(input.sub.width.min((right - x).max(0.0)), input.sub.height),
        )
    });
    TreeRowPlan {
        height: top + SECTION_ROW + SECTION_BOTTOM,
        band,
        chevron: None,
        icon: None,
        text,
        sub,
        trail: None,
        actions,
        paint: TreeRowPaint::default(),
    }
}

/// Плашка `.nav-filter`: значок, текст запроса и знак сброса у правого края. Знак — первое
/// действие строки; без него текст идёт до правого поля.
fn query(look: &TreeLook, input: &TreeRowInput) -> TreeRowPlan {
    let band = TreeSlot {
        x: 0.0,
        y: 0.0,
        width: input.width,
        height: QUERY_ROW,
    };
    let icon = middle(&band, NAV_PAD, Size::new(QUERY_ICON, QUERY_ICON));
    let mut right = input.width - NAV_PAD;
    let actions = look
        .actions
        .first()
        .map(|_| {
            right -= QUERY_CLEAR;
            let slot = middle(&band, right, Size::new(QUERY_CLEAR, QUERY_CLEAR));
            right -= QUERY_GAP;
            (0, slot)
        })
        .into_iter()
        .collect();
    let x = icon.x + icon.width + QUERY_GAP;
    let text = middle(
        &band,
        x,
        Size::new(
            (right - x).max(0.0).min(input.text.width),
            input.text.height,
        ),
    );
    TreeRowPlan {
        height: QUERY_ROW + QUERY_BOTTOM,
        band,
        chevron: None,
        icon: Some(icon),
        text,
        sub: None,
        trail: None,
        actions,
        paint: TreeRowPaint::default(),
    }
}

/// Сторона значка кнопки строки вида `kind`: знак сброса плашки запроса мельче кнопки строки.
pub(super) fn action_icon(kind: TreeRowKind) -> f64 {
    match kind {
        TreeRowKind::Query => QUERY_CLEAR,
        TreeRowKind::Item | TreeRowKind::Section | TreeRowKind::Note => NAV_ACTION_ICON,
    }
}

/// Размер группы отметок внимания: точка и знак отказа размером `failed` через промежуток.
pub(super) fn flags_size(flags: &[TreeFlag], failed: Size) -> Size {
    let dot = flags.contains(&TreeFlag::Waiting);
    let mark = flags.contains(&TreeFlag::Failed);
    let width = match (dot, mark) {
        (true, true) => FLAG_DOT + FLAG_GAP + failed.width,
        (true, false) => FLAG_DOT,
        (false, true) => failed.width,
        (false, false) => 0.0,
    };
    let height = if mark {
        failed.height.max(FLAG_DOT)
    } else if dot {
        FLAG_DOT
    } else {
        0.0
    };
    Size::new(width, height)
}

/// Места точки и знака отказа в месте группы `trail`: точка слева, знак за ней, как в прототипе.
pub(super) fn flag_slots(
    flags: &[TreeFlag],
    trail: &TreeSlot,
    failed: Size,
) -> (Option<TreeSlot>, Option<TreeSlot>) {
    let dot = flags
        .contains(&TreeFlag::Waiting)
        .then(|| middle(trail, trail.x, Size::new(FLAG_DOT, FLAG_DOT)));
    let mark = flags.contains(&TreeFlag::Failed).then(|| {
        let x = dot.map_or(trail.x, |dot| dot.x + dot.width + FLAG_GAP);
        middle(trail, x, failed)
    });
    (dot, mark)
}

/// Текст `.nav-none`: текст с переносом, под ним кнопки с подписью одна под другой.
fn note(look: &TreeLook, input: &TreeRowInput, titled: &[TreeTitled]) -> TreeRowPlan {
    let text = TreeSlot {
        x: NOTE_PAD_X,
        y: NOTE_PAD_Y,
        width: note_text_width(input.width),
        height: input.text.height,
    };
    let mut y = text.y + text.height;
    let actions = (0..look.actions.len())
        .zip(titled)
        .map(|(index, part)| {
            y += part.gap;
            let width = part.size.width.min(text.width);
            let slot = TreeSlot {
                x: if part.end {
                    NOTE_PAD_X + text.width - width
                } else {
                    NOTE_PAD_X
                },
                y,
                width,
                height: part.size.height,
            };
            y += part.size.height;
            (index, slot)
        })
        .collect();
    let height = y + NOTE_PAD_Y;
    TreeRowPlan {
        height,
        band: TreeSlot {
            x: 0.0,
            y: 0.0,
            width: input.width,
            height,
        },
        chevron: None,
        icon: None,
        text,
        sub: None,
        trail: None,
        actions,
        paint: TreeRowPaint::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::tree_list::model::TreeRowAction;

    fn action(id: &str, pinned: bool) -> TreeRowAction {
        TreeRowAction {
            id: id.to_owned(),
            icon: Some("more".to_owned()),
            title: None,
            tip: id.to_owned(),
            pinned,
            ..TreeRowAction::default()
        }
    }

    fn nav(level: usize, expandable: bool) -> TreeRowInput {
        TreeRowInput {
            style: TreeStyle::Nav,
            level,
            expandable,
            width: 240.0,
            row: 24.0,
            text: Size::new(60.0, 16.0),
            trail: Size::new(50.0, 14.0),
            sub: Size::new(40.0, 14.0),
            ..TreeRowInput::default()
        }
    }

    fn project() -> TreeLook {
        TreeLook {
            icon: Some("folder".to_owned()),
            actions: vec![action("quick", false), action("more", false)],
            chevron: true,
            ..TreeLook::default()
        }
    }

    #[test]
    fn plain_row_keeps_the_former_frames_of_the_cell() {
        for (row, label) in [(24.0, 17.0), (26.0, 16.0), (25.0, 16.0)] {
            let input = TreeRowInput {
                expandable: true,
                width: 200.0,
                row,
                selected: true,
                keyboard: true,
                hover: true,
                text: Size::new(300.0, label),
                ..TreeRowInput::default()
            };
            // Оформление стиль `Plain` не рисует: строка галереи прежняя и с ним.
            let plan = row_plan(&project(), &input, &[]);
            assert_eq!(plan.height, row);
            let chevron = plan.chevron.unwrap();
            assert_eq!(
                (chevron.x, chevron.width, chevron.height),
                (0.0, 16.0, 16.0)
            );
            assert_eq!(chevron.y_from_bottom(row), ((row - 16.0) / 2.0_f64).floor());
            assert_eq!((plan.text.x, plan.text.width), (18.0, 200.0 - 18.0 - 6.0));
            assert_eq!(
                plan.text.y_from_bottom(row),
                ((row - label) / 2.0_f64).floor()
            );
            assert!(plan.icon.is_none() && plan.trail.is_none() && plan.actions.is_empty());
            assert_eq!(
                plan.paint,
                TreeRowPaint {
                    fill: true,
                    ring: false,
                    medium: false
                }
            );
        }
        let leaf = row_plan(
            &TreeLook::default(),
            &TreeRowInput {
                width: 10.0,
                row: 24.0,
                ..TreeRowInput::default()
            },
            &[],
        );
        assert!(leaf.chevron.is_none());
        assert_eq!(leaf.text.width, 0.0);
    }

    #[test]
    fn nav_rows_follow_the_levels_of_the_prototype() {
        let plan = row_plan(&project(), &nav(0, true), &[]);
        assert_eq!(plan.height, 26.0);
        let chevron = plan.chevron.unwrap();
        assert_eq!(
            (chevron.x, chevron.y, chevron.width, chevron.height),
            (6.0, 3.0, 16.0, 20.0)
        );
        let icon = plan.icon.unwrap();
        assert_eq!((icon.x, icon.y, icon.width), (27.0, 6.0, 14.0));
        assert_eq!(
            (plan.text.x, plan.text.y, plan.text.width),
            (48.0, 5.0, 60.0)
        );

        // Область — второй уровень без треугольника: `.tree.l2` начинается с 44.
        let workbench = TreeLook {
            icon: Some("branch".to_owned()),
            ..TreeLook::default()
        };
        let plan = row_plan(&workbench, &nav(1, false), &[]);
        assert!(plan.chevron.is_none());
        assert_eq!(plan.icon.unwrap().x, 44.0);
        assert_eq!(plan.text.x, 65.0);
    }

    #[test]
    fn nav_chevron_is_an_icon_of_the_set_in_the_middle_of_its_field() {
        assert_eq!(chevron_icon(false), "chevR");
        assert_eq!(chevron_icon(true), "chevD");
        let field = row_plan(&project(), &nav(0, true), &[]).chevron.unwrap();
        let slot = chevron_slot(Size::new(field.width, field.height));
        assert_eq!(
            (slot.x, slot.y, slot.width, slot.height),
            (2.0, 4.0, 12.0, 12.0)
        );
    }

    #[test]
    fn buttons_show_under_the_pointer_or_the_cursor_and_push_the_trail() {
        let look = TreeLook {
            trail: Some("Вне списка".to_owned()),
            ..project()
        };
        let quiet = row_plan(&look, &nav(0, true), &[]);
        assert!(quiet.actions.is_empty());
        assert_eq!(quiet.trail.unwrap().x, 240.0 - 8.0 - 50.0);
        assert!(!quiet.paint.ring);

        // Выбор без клавиатурного фокуса курсора не показывает.
        let unfocused = TreeRowInput {
            selected: true,
            ..nav(0, true)
        };
        assert_eq!(row_plan(&look, &unfocused, &[]), quiet);

        let hover = TreeRowInput {
            hover: true,
            ..nav(0, true)
        };
        let cursor = TreeRowInput {
            selected: true,
            keyboard: true,
            ..nav(0, true)
        };
        let hot = row_plan(&look, &hover, &[]);
        assert_eq!(
            hot.actions
                .iter()
                .map(|(index, slot)| (*index, slot.x))
                .collect::<Vec<_>>(),
            [(0, 195.5), (1, 215.5)]
        );
        // Значок последней кнопки (13 в поле 20) кончается у края содержимого, как отметка.
        let last = hot.actions[1].1;
        assert_eq!(last.x + (20.0 + 13.0) / 2.0, 240.0 - 8.0);
        // Соседние кнопки стоят вплотную, перед отметкой — промежуток строки.
        assert_eq!(hot.actions[0].1.x + 20.0, last.x);
        assert_eq!(hot.trail.unwrap().x, 195.5 - 7.0 - 50.0);
        let ringed = row_plan(&look, &cursor, &[]);
        assert_eq!(ringed.actions, hot.actions);
        assert!(ringed.paint.ring && !ringed.paint.fill);

        // Закреплённая кнопка видна и в покое; текст сжимается до оставшегося места.
        let pinned = TreeLook {
            actions: vec![action("quick", false), action("more", true)],
            ..look.clone()
        };
        let narrow = TreeRowInput {
            width: 150.0,
            ..nav(0, true)
        };
        let plan = row_plan(&pinned, &narrow, &[]);
        assert_eq!(plan.actions.len(), 1);
        assert_eq!(plan.actions[0].0, 1);
        let trail = plan.trail.unwrap();
        assert_eq!(trail.x, 150.0 - 8.0 + 3.5 - 20.0 - 7.0 - 50.0);
        assert_eq!(plan.text.width, trail.x - 7.0 - 48.0);
    }

    #[test]
    fn route_record_is_filled_apart_from_the_cursor() {
        let current = TreeLook {
            current: true,
            ..TreeLook::default()
        };
        let plan = row_plan(&current, &nav(1, false), &[]);
        assert_eq!(
            plan.paint,
            TreeRowPaint {
                fill: true,
                ring: false,
                medium: true
            }
        );
        let cursor = TreeRowInput {
            selected: true,
            keyboard: true,
            ..nav(1, false)
        };
        let plan = row_plan(&current, &cursor, &[]);
        assert!(plan.paint.fill && plan.paint.ring);
    }

    #[test]
    fn section_carries_its_margins_the_caption_and_the_buttons() {
        let look = TreeLook {
            kind: TreeRowKind::Section,
            sub: Some("4 из 45".to_owned()),
            actions: vec![action("add", true)],
            ..TreeLook::default()
        };
        let plan = row_plan(&look, &nav(0, false), &[]);
        assert_eq!(plan.height, 14.0 + 22.0 + 2.0);
        assert_eq!((plan.band.y, plan.band.height), (14.0, 22.0));
        assert_eq!((plan.text.x, plan.text.y), (8.0, 14.0 + 3.0));
        assert_eq!(plan.sub.unwrap().x, 8.0 + 60.0 + 6.0);
        assert_eq!(plan.actions.len(), 1);
        assert_eq!(plan.actions[0].1.x, 240.0 - 8.0 + 4.5 - 22.0);
        // Значок кнопки раздела (13 в поле 22) кончается у края содержимого, как у строки.
        assert_eq!(plan.actions[0].1.x + (22.0 + 13.0) / 2.0, 240.0 - 8.0);
        assert_eq!(plan.paint, TreeRowPaint::default());

        let leading = TreeRowInput {
            leading: true,
            ..nav(0, false)
        };
        let plan = row_plan(&look, &leading, &[]);
        assert_eq!((plan.height, plan.band.y), (2.0 + 22.0 + 2.0, 2.0));

        // Кнопки «Сессий» видны только под указателем, две кнопки стоят через 2.
        let sessions = TreeLook {
            kind: TreeRowKind::Section,
            actions: vec![action("agent", false), action("terminal", false)],
            ..TreeLook::default()
        };
        assert!(row_plan(&sessions, &nav(0, false), &[]).actions.is_empty());
        let hover = TreeRowInput {
            hover: true,
            ..nav(0, false)
        };
        let plan = row_plan(&sessions, &hover, &[]);
        assert_eq!(
            plan.actions
                .iter()
                .map(|(index, slot)| (*index, slot.x))
                .collect::<Vec<_>>(),
            [(0, 190.5), (1, 214.5)]
        );
    }

    #[test]
    fn note_stacks_its_buttons_under_the_wrapped_text() {
        let look = TreeLook {
            kind: TreeRowKind::Note,
            actions: vec![action("add", true), action("catalog", true)],
            ..TreeLook::default()
        };
        let input = TreeRowInput {
            text: Size::new(224.0, 36.0),
            ..nav(0, false)
        };
        let titled = [
            TreeTitled {
                size: Size::new(120.0, 24.0),
                gap: 8.0,
                end: false,
            },
            TreeTitled {
                size: Size::new(400.0, 18.0),
                gap: 4.0,
                end: true,
            },
        ];
        let plan = row_plan(&look, &input, &titled);
        assert_eq!(
            (plan.text.x, plan.text.y, plan.text.width),
            (8.0, 6.0, 224.0)
        );
        let (first, second) = (plan.actions[0].1, plan.actions[1].1);
        assert_eq!((first.y, first.width), (6.0 + 36.0 + 8.0, 120.0));
        assert_eq!((second.y, second.width), (first.y + 24.0 + 4.0, 224.0));
        assert_eq!(plan.height, second.y + 18.0 + 6.0);
        assert_eq!(row_height(&look, &input, &titled), plan.height);
        assert_eq!((first.x, second.x), (8.0, 8.0));

        // Ссылка уже текста встаёт у его правого края, кнопка — у левого.
        let short = [
            titled[0],
            TreeTitled {
                size: Size::new(100.0, 18.0),
                ..titled[1]
            },
        ];
        let plan = row_plan(&look, &input, &short);
        assert_eq!(plan.actions[0].1.x, 8.0);
        assert_eq!(plan.actions[1].1.x, 8.0 + 224.0 - 100.0);

        let bare = TreeLook {
            kind: TreeRowKind::Note,
            ..TreeLook::default()
        };
        assert_eq!(row_plan(&bare, &input, &[]).height, 6.0 + 36.0 + 6.0);
    }

    #[test]
    fn note_titled_gives_the_button_and_the_link_their_heights_and_gaps() {
        let mut link = action("catalog", true);
        link.link = true;
        let look = TreeLook {
            kind: TreeRowKind::Note,
            actions: vec![action("add", true), link],
            ..TreeLook::default()
        };
        let titled = note_titled(&look, 16.0);
        assert_eq!(
            titled,
            [
                TreeTitled {
                    size: Size::new(0.0, 22.0),
                    gap: 8.0,
                    end: false,
                },
                TreeTitled {
                    size: Size::new(0.0, 20.0),
                    gap: 4.0,
                    end: true,
                },
            ]
        );
        // Строка с кнопками выше строки без них на сами кнопки и их отступы.
        let input = TreeRowInput {
            text: Size::new(224.0, 32.0),
            ..nav(0, false)
        };
        assert_eq!(
            row_height(&look, &input, &titled),
            6.0 + 32.0 + 8.0 + 22.0 + 4.0 + 20.0 + 6.0
        );
        let item = TreeLook {
            actions: look.actions.clone(),
            ..TreeLook::default()
        };
        assert!(note_titled(&item, 16.0).is_empty());
    }

    #[test]
    fn rows_of_unequal_height_are_revealed_by_their_own_span() {
        // Заголовок раздела 38 точек над окном, строка 26 под ним и текст за нижним краем.
        assert_eq!(reveal_span(0.0, 38.0, 20.0, 100.0), Some(0.0));
        assert_eq!(reveal_span(38.0, 26.0, 20.0, 100.0), None);
        assert_eq!(reveal_span(90.0, 52.0, 20.0, 100.0), Some(42.0));
        // Строка выше окна целиком встаёт к верхнему краю, окно без высоты не прокручивается.
        assert_eq!(reveal_span(10.0, 300.0, 0.0, 100.0), Some(210.0));
        assert_eq!(reveal_span(90.0, 52.0, 20.0, 0.0), None);
    }

    #[test]
    fn section_and_note_rows_are_taller_than_an_item_row() {
        let input = |leading: bool, text: f64| TreeRowInput {
            style: TreeStyle::Nav,
            width: 240.0,
            leading,
            text: Size::new(0.0, text),
            ..TreeRowInput::default()
        };
        let look = |kind: TreeRowKind| TreeLook {
            kind,
            ..TreeLook::default()
        };
        assert_eq!(
            row_height(&look(TreeRowKind::Item), &input(false, 0.0), &[]),
            26.0
        );
        assert_eq!(
            row_height(&look(TreeRowKind::Section), &input(false, 0.0), &[]),
            38.0
        );
        assert_eq!(
            row_height(&look(TreeRowKind::Section), &input(true, 0.0), &[]),
            26.0
        );
        // Текст в две строки по 16: поля 6 сверху и снизу; ширина текста — строка без полей 8.
        assert_eq!(
            row_height(&look(TreeRowKind::Note), &input(false, 32.0), &[]),
            44.0
        );
        assert_eq!(note_text_width(240.0), 224.0);
        assert_eq!(note_text_width(10.0), 0.0);
    }

    #[test]
    fn query_chip_is_a_band_with_the_icon_the_text_and_the_clear_mark() {
        let look = TreeLook {
            kind: TreeRowKind::Query,
            actions: vec![action("clear", true)],
            ..TreeLook::default()
        };
        let input = TreeRowInput {
            style: TreeStyle::Nav,
            width: 222.0,
            text: Size::new(300.0, 16.0),
            ..TreeRowInput::default()
        };
        let plan = row_plan(&look, &input, &[]);
        // `.nav-filter`: 24 и поле снизу 2, значок 12 с поля 8, знак сброса 11 у правого поля.
        assert_eq!(plan.height, 26.0);
        assert_eq!((plan.band.y, plan.band.height), (0.0, 24.0));
        let icon = plan.icon.expect("значок");
        assert_eq!(
            (icon.x, icon.y, icon.width, icon.height),
            (8.0, 6.0, 12.0, 12.0)
        );
        let (index, clear) = plan.actions[0];
        assert_eq!(index, 0);
        assert_eq!(
            (clear.x, clear.y, clear.width, clear.height),
            (203.0, 6.5, 11.0, 11.0)
        );
        // Текст запроса усечён до знака сброса.
        assert_eq!((plan.text.x, plan.text.width), (26.0, 171.0));
        assert_eq!(plan.chevron, None);
        // Без действия текст идёт до правого поля.
        let bare = TreeLook {
            kind: TreeRowKind::Query,
            ..TreeLook::default()
        };
        let plan = row_plan(&bare, &input, &[]);
        assert!(plan.actions.is_empty());
        assert_eq!(plan.text.width, 188.0);
        assert_eq!(action_icon(TreeRowKind::Query), 11.0);
        assert_eq!(action_icon(TreeRowKind::Item), 13.0);
        assert_eq!(action_icon(TreeRowKind::Section), 13.0);
    }

    #[test]
    fn flags_take_the_trail_of_the_row_as_a_dot_and_a_mark() {
        let failed = Size::new(9.0, 14.0);
        let both = [TreeFlag::Waiting, TreeFlag::Failed];
        assert_eq!(flags_size(&both, failed), Size::new(22.0, 14.0));
        assert_eq!(
            flags_size(&[TreeFlag::Waiting], failed),
            Size::new(7.0, 7.0)
        );
        assert_eq!(flags_size(&[TreeFlag::Failed], failed), failed);
        assert_eq!(flags_size(&[], failed), Size::default());
        let look = TreeLook {
            flags: both.to_vec(),
            ..TreeLook::default()
        };
        let input = TreeRowInput {
            style: TreeStyle::Nav,
            width: 222.0,
            text: Size::new(40.0, 16.0),
            trail: flags_size(&both, failed),
            ..TreeRowInput::default()
        };
        let plan = row_plan(&look, &input, &[]);
        // Группа стоит у правого поля строки и в покое, как `.meta`.
        let trail = plan.trail.expect("место отметок");
        assert_eq!((trail.x, trail.width), (192.0, 22.0));
        let (dot, mark) = flag_slots(&both, &trail, failed);
        let (dot, mark) = (dot.expect("точка"), mark.expect("знак"));
        assert_eq!(
            (dot.x, dot.y, dot.width, dot.height),
            (192.0, 9.5, 7.0, 7.0)
        );
        assert_eq!((mark.x, mark.y, mark.width), (205.0, 6.0, 9.0));
        // Одна отметка занимает начало группы.
        let (dot, mark) = flag_slots(&[TreeFlag::Failed], &trail, failed);
        assert_eq!(dot, None);
        assert_eq!(mark.map(|slot| slot.x), Some(192.0));
        // Без отметок и текста места у правого края нет.
        assert_eq!(row_plan(&TreeLook::default(), &input, &[]).trail, None);
    }

    #[test]
    fn edit_row_is_the_icon_and_the_field_up_to_the_right_pad() {
        // `.tree.tree-edit`: поле 8, значок 14, промежуток 7, поле `.tree-rn` высотой 22 до
        // правого поля; треугольника, отметки и кнопок нет и под указателем.
        let look = TreeLook {
            edit: Some("Имя проекта".to_owned()),
            trail: Some("Вне списка".to_owned()),
            flags: vec![TreeFlag::Waiting],
            ..project()
        };
        let input = TreeRowInput {
            hover: true,
            selected: true,
            keyboard: true,
            ..nav(0, true)
        };
        let plan = row_plan(&look, &input, &[]);
        assert_eq!(plan.height, 26.0);
        assert_eq!((plan.band.y, plan.band.height), (0.0, 26.0));
        assert_eq!(plan.chevron, None);
        assert_eq!(plan.trail, None);
        assert!(plan.actions.is_empty());
        assert_eq!(plan.paint, TreeRowPaint::default());
        let icon = plan.icon.expect("значок");
        assert_eq!(
            (icon.x, icon.y, icon.width, icon.height),
            (8.0, 6.0, 14.0, 14.0)
        );
        assert_eq!(
            (plan.text.x, plan.text.y, plan.text.width, plan.text.height),
            (29.0, 2.0, 240.0 - 8.0 - 29.0, 22.0)
        );
        // Уровень сдвигает строку, как обычную; без значка поле начинается с поля строки.
        let deep = row_plan(&look, &nav(1, false), &[]);
        assert_eq!(deep.icon.expect("значок").x, 44.0);
        assert_eq!(deep.text.x, 65.0);
        let bare = TreeLook { icon: None, ..look };
        assert_eq!(row_plan(&bare, &nav(0, false), &[]).text.x, 8.0);
        // Строка без поля — прежняя.
        assert!(row_plan(&project(), &input, &[]).chevron.is_some());
    }
}
