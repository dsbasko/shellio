//! Sheet — форма или подтверждение необратимого действия по правилам `.sheet` прототипа: плашка
//! верхнего слоя главного окна по середине у верхнего края, без верхней линии и верхних
//! скруглений, над затемнением всего окна. Здесь чистая раскладка: шапка со значком и заголовком,
//! пояснение, тело с прокруткой и подвал с примечанием и кнопками.

use crate::button::BUTTON_HEIGHT;
use crate::chrome_bar::Frame;

/// Ширина sheet без своей ширины (`spec.width || 460`).
pub const SHEET_WIDTH: f64 = 460.0;
/// Запас под sheet до нижнего края окна (`max-height: calc(100vh - 40px)`).
const BOTTOM_ROOM: f64 = 40.0;
/// Линия плашки слева, справа и снизу (`border: 1px`, `border-top: 0`).
const BORDER: f64 = 1.0;
/// Шапка (`.sheet-h { gap: 10px; padding: 14px 18px 4px }`) и значок 18.
const HEAD_TOP: f64 = 14.0;
const HEAD_BOTTOM: f64 = 4.0;
const HEAD_X: f64 = 18.0;
const HEAD_GAP: f64 = 10.0;
const ICON: f64 = 18.0;
/// Пояснение (`.sheet-sub { padding: 0 18px 8px }`).
const SUB_BOTTOM: f64 = 8.0;
/// Тело (`.sheet-b { padding: 4px 18px 12px }`).
const BODY_TOP: f64 = 4.0;
const BODY_BOTTOM: f64 = 12.0;
/// Подвал (`.sheet-f { gap: 8px; padding: 10px 14px; border-top: 1px }`) с кнопками [`BUTTON_HEIGHT`].
const FOOT_Y: f64 = 10.0;
const FOOT_X: f64 = 14.0;
const FOOT_GAP: f64 = 8.0;
const FOOT_LINE: f64 = 1.0;

/// Измеренные части sheet.
#[derive(Clone, Debug, PartialEq)]
pub struct SheetSpec {
    /// Ширина плашки вместе с линиями.
    pub width: f64,
    pub icon: bool,
    /// Высота строки заголовка.
    pub title_line: f64,
    /// Высота текста пояснения; `None` — пояснения нет.
    pub sub: Option<f64>,
    /// Высота содержимого тела без полей.
    pub body: f64,
    /// Верхнее поле первого элемента содержимого: оно схлопывается за край содержимого (CSS
    /// margin collapse), и содержимое начинается ниже на него.
    pub lead: f64,
    /// Высота набора примечания в ширине [`note_width`]; `None` — примечания нет.
    pub note: Option<f64>,
    /// Ширины кнопок подвала слева направо.
    pub buttons: Vec<f64>,
}

/// Рамки частей в системе координат содержимого окна, начало сверху слева.
#[derive(Clone, Debug, PartialEq)]
pub struct SheetLayout {
    pub plate: Frame,
    pub header: Frame,
    pub icon: Option<Frame>,
    pub title: Frame,
    pub sub: Option<Frame>,
    /// Видимая область тела вместе с полями.
    pub body: Frame,
    /// Место содержимого тела: шире видимой области не бывает, выше — при прокрутке.
    pub content: Frame,
    /// Содержимое выше видимой области: тело прокручивается.
    pub scrolls: bool,
    /// Наибольший сдвиг прокрутки тела: поля тела прокручиваются вместе с содержимым
    /// (`overflow: auto` у `.sheet-b` с полями внутри).
    pub scroll_range: f64,
    pub footer: Frame,
    pub note: Option<Frame>,
    pub buttons: Vec<Frame>,
}

/// Раскладка sheet в окне `width` × `height`. Плашка не выходит за `height - 40`: лишнее забирает
/// прокрутка тела.
pub fn layout(width: f64, height: f64, spec: &SheetSpec) -> SheetLayout {
    let x = (width - spec.width) / 2.0;
    let inner_x = x + BORDER;
    let inner_width = (spec.width - 2.0 * BORDER).max(0.0);
    let row = if spec.icon {
        spec.title_line.max(ICON)
    } else {
        spec.title_line
    };
    let header = Frame::new(inner_x, 0.0, inner_width, HEAD_TOP + row + HEAD_BOTTOM);
    let icon = spec
        .icon
        .then(|| Frame::new(inner_x + HEAD_X, HEAD_TOP + (row - ICON) / 2.0, ICON, ICON));
    let title_x = inner_x + HEAD_X + if spec.icon { ICON + HEAD_GAP } else { 0.0 };
    let title = Frame::new(
        title_x,
        HEAD_TOP + (row - spec.title_line) / 2.0,
        (inner_x + inner_width - HEAD_X - title_x).max(0.0),
        spec.title_line,
    );
    let text_width = sub_width(spec.width);
    let mut y = header.height;
    let sub = spec.sub.map(|text| {
        let frame = Frame::new(inner_x + HEAD_X, y, text_width, text);
        y += text + SUB_BOTTOM;
        frame
    });
    let row_height = spec
        .note
        .map_or(BUTTON_HEIGHT, |note| note.max(BUTTON_HEIGHT));
    let footer_height = FOOT_LINE + 2.0 * FOOT_Y + row_height;
    let natural = BODY_TOP + spec.lead + spec.body + BODY_BOTTOM;
    let limit = (height - BOTTOM_ROOM).max(0.0);
    let room = (limit - y - footer_height - BORDER).max(0.0);
    let body_height = natural.min(room);
    let body = Frame::new(inner_x, y, inner_width, body_height);
    let content = Frame::new(
        inner_x + HEAD_X,
        y + BODY_TOP + spec.lead,
        text_width,
        spec.body,
    );
    let footer = Frame::new(inner_x, y + body_height, inner_width, footer_height);
    let row_y = footer.y + FOOT_LINE + FOOT_Y;
    let button_y = row_y + (row_height - BUTTON_HEIGHT) / 2.0;
    let mut right = inner_x + inner_width - FOOT_X;
    let mut buttons: Vec<Frame> = spec
        .buttons
        .iter()
        .rev()
        .map(|&button| {
            let frame = Frame::new(right - button, button_y, button, BUTTON_HEIGHT);
            right -= button + FOOT_GAP;
            frame
        })
        .collect();
    buttons.reverse();
    let note = spec.note.map(|note| {
        Frame::new(
            inner_x + FOOT_X,
            row_y + (row_height - note) / 2.0,
            note_width(spec.width, &spec.buttons),
            note,
        )
    });
    SheetLayout {
        plate: Frame::new(x, 0.0, spec.width, footer.y + footer_height + BORDER),
        header,
        icon,
        title,
        sub,
        body,
        content,
        scrolls: natural > body_height,
        scroll_range: (natural - body_height).max(0.0),
        footer,
        note,
        buttons,
    }
}

/// Блок пояснения `.sheet-sub` вокруг его набора `typeset` в точках окна с началом снизу слева:
/// поля 18 по бокам и 8 снизу (`padding: 0 18px 8px`).
pub fn sub_block(typeset: Frame) -> Frame {
    Frame::new(
        typeset.x - HEAD_X,
        typeset.y - SUB_BOTTOM,
        typeset.width + 2.0 * HEAD_X,
        typeset.height + SUB_BOTTOM,
    )
}

/// Ширина набора пояснения в sheet шириной `width`: без линий и полей шапки.
pub fn sub_width(width: f64) -> f64 {
    ((width - 2.0 * BORDER).max(0.0) - 2.0 * HEAD_X).max(0.0)
}

/// Ширина примечания подвала в sheet шириной `width` с кнопками шириной `buttons`
/// (`.note { flex: 1 }`): остаток подвала без полей, кнопок и промежутков.
pub fn note_width(width: f64, buttons: &[f64]) -> f64 {
    let inner = (width - 2.0 * BORDER).max(0.0) - 2.0 * FOOT_X;
    let taken: f64 = buttons.iter().map(|button| button + FOOT_GAP).sum();
    (inner - taken).max(0.0)
}

/// Сдвиг прокрутки тела после колёсика на `delta` точек вниз от сдвига `offset`, в пределах
/// `0..=range`.
pub fn scroll_by(offset: f64, delta: f64, range: f64) -> f64 {
    (offset + delta).clamp(0.0, range.max(0.0))
}

/// Сдвиг прокрутки, при котором часть тела `top..bottom` (в точках содержимого вместе с полями)
/// видна в области высотой `visible`: видимая часть сдвиг не меняет, иначе она встаёт по середине
/// области, как фокус в браузере (`focus()` прокручивает к середине, если элемент не виден).
pub fn reveal(offset: f64, visible: f64, top: f64, bottom: f64, range: f64) -> f64 {
    if top >= offset && bottom <= offset + visible {
        return offset;
    }
    let center = (top + bottom) / 2.0 - visible / 2.0;
    center.clamp(0.0, range.max(0.0))
}

/// Клавиша открытого sheet. Остальные приходят записью keymap.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SheetKey {
    Escape,
    Tab,
    BackTab,
    Enter,
    CmdEnter,
    Space,
    Other(String),
}

/// Что держит фокус внутри sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetFocus {
    /// Сама плашка: ни поле, ни контрол.
    Plate,
    /// Поле ввода; в многострочном `Enter` остаётся переводом строки.
    Field { multiline: bool },
    /// Кнопка подвала по номеру действия.
    Action(usize),
    /// Другой нажимаемый контрол тела.
    Control,
}

/// Действие подвала в порядке кнопок.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetAction {
    /// Клавиша действия записью keymap.
    pub key: Option<String>,
    pub primary: bool,
    pub enabled: bool,
    /// Скрытое действие кнопки не имеет и клавишей не вызывается.
    pub hidden: bool,
}

/// Исход клавиши открытого sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetIntent {
    /// Закрыть без действия.
    Cancel,
    FocusNext,
    FocusPrevious,
    /// Исполнить действие с этим номером.
    Run(usize),
    /// Нажать контрол тела под фокусом.
    Press,
    /// Клавишу получает поле ввода.
    Field,
    /// Клавиша проглочена: до вида под sheet она не доходит.
    Swallow,
}

/// Исход клавиши по правилам `S.sheet` прототипа: `Esc` закрывает, `Tab` идёт по кругу, `Enter` и
/// `Space` нажимают контрол под фокусом, `Cmd-Enter` и `Enter` вне многострочного поля исполняют
/// главное действие, остальное в поле достаётся полю, вне поля — действию со своей клавишей.
/// Недоступное действие не исполняется, но клавишу забирает: sheet не пропускает клавиш дальше.
pub fn key_intent(actions: &[SheetAction], focus: SheetFocus, key: &SheetKey) -> SheetIntent {
    let run = |index: usize| match actions.get(index) {
        Some(action) if action.enabled && !action.hidden => SheetIntent::Run(index),
        Some(_) | None => SheetIntent::Swallow,
    };
    let primary = actions
        .iter()
        .position(|action| action.primary && !action.hidden);
    match key {
        SheetKey::Escape => return SheetIntent::Cancel,
        SheetKey::Tab => return SheetIntent::FocusNext,
        SheetKey::BackTab => return SheetIntent::FocusPrevious,
        SheetKey::Enter | SheetKey::Space => match focus {
            SheetFocus::Action(index) => return run(index),
            SheetFocus::Control => return SheetIntent::Press,
            SheetFocus::Plate | SheetFocus::Field { .. } => {}
        },
        SheetKey::CmdEnter | SheetKey::Other(_) => {}
    }
    let multiline = matches!(focus, SheetFocus::Field { multiline: true });
    match (key, primary) {
        (SheetKey::CmdEnter, Some(index)) => return run(index),
        (SheetKey::Enter, Some(index)) if !multiline => return run(index),
        _ => {}
    }
    if matches!(focus, SheetFocus::Field { .. }) {
        return SheetIntent::Field;
    }
    let SheetKey::Other(chord) = key else {
        return SheetIntent::Swallow;
    };
    actions
        .iter()
        .position(|action| {
            action.enabled && !action.hidden && action.key.as_deref() == Some(chord.as_str())
        })
        .map_or(SheetIntent::Swallow, SheetIntent::Run)
}

/// Следующий по кругу из `len` контролов sheet после `at` (`trapKeys` прототипа): вперёд без фокуса
/// внутри — первый, назад от первого или без фокуса — последний. `None` — контролов нет.
pub fn focus_cycle(len: usize, at: Option<usize>, forward: bool) -> Option<usize> {
    let last = len.checked_sub(1)?;
    Some(match (at.filter(|at| *at < len), forward) {
        (Some(at), true) if at < last => at + 1,
        (Some(_) | None, true) => 0,
        (Some(at), false) if at > 0 => at - 1,
        (Some(_) | None, false) => last,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_cycles_around_the_controls_of_the_sheet() {
        assert_eq!(focus_cycle(0, None, true), None);
        assert_eq!(focus_cycle(0, None, false), None);
        assert_eq!(focus_cycle(3, None, true), Some(0));
        assert_eq!(focus_cycle(3, None, false), Some(2));
        assert_eq!(focus_cycle(3, Some(0), true), Some(1));
        assert_eq!(focus_cycle(3, Some(2), true), Some(0));
        assert_eq!(focus_cycle(3, Some(0), false), Some(2));
        assert_eq!(focus_cycle(3, Some(2), false), Some(1));
        // Контрол, ушедший из цикла, считается отсутствием фокуса.
        assert_eq!(focus_cycle(2, Some(5), true), Some(0));
        assert_eq!(focus_cycle(2, Some(5), false), Some(1));
    }

    /// Блок пояснения шире набора на поля шапки и ниже на поле 8: у sheet 480 — 478 × 40 над
    /// набором 442 × 32.
    #[test]
    fn sub_block_wraps_the_typeset_in_its_paddings() {
        assert_eq!(
            sub_block(Frame::new(369.0, 651.0, 442.0, 32.0)),
            Frame::new(351.0, 643.0, 478.0, 40.0)
        );
    }

    fn spec() -> SheetSpec {
        SheetSpec {
            width: SHEET_WIDTH,
            icon: true,
            title_line: 18.0,
            sub: Some(16.0),
            body: 100.0,
            lead: 0.0,
            note: Some(16.0),
            buttons: vec![80.0, 100.0],
        }
    }

    /// Числа CSS прототипа в окне 1180 × 720: плашка по середине у верхнего края, шапка
    /// 14 + 18 + 4, пояснение с полем 8, тело с полями 4 и 12, подвал 1 + 10 + 26 + 10.
    #[test]
    fn layout_follows_the_css_of_the_prototype() {
        let frames = layout(1180.0, 720.0, &spec());
        assert_eq!(frames.plate, Frame::new(360.0, 0.0, 460.0, 224.0));
        assert_eq!(frames.header, Frame::new(361.0, 0.0, 458.0, 36.0));
        assert_eq!(frames.icon, Some(Frame::new(379.0, 14.0, 18.0, 18.0)));
        assert_eq!(frames.title, Frame::new(407.0, 14.0, 394.0, 18.0));
        assert_eq!(frames.sub, Some(Frame::new(379.0, 36.0, 422.0, 16.0)));
        assert_eq!(frames.body, Frame::new(361.0, 60.0, 458.0, 116.0));
        assert_eq!(frames.content, Frame::new(379.0, 64.0, 422.0, 100.0));
        assert!(!frames.scrolls);
        assert_eq!(frames.footer, Frame::new(361.0, 176.0, 458.0, 47.0));
    }

    /// Верхнее поле первого элемента формы схлопывается за край содержимого: содержимое ниже на
    /// него, тело выше на него (`.form-l { margin-top: 10px }` в `.sheet-b`).
    #[test]
    fn collapsed_lead_moves_the_content_down_and_grows_the_body() {
        let frames = layout(
            1180.0,
            720.0,
            &SheetSpec {
                lead: 10.0,
                ..spec()
            },
        );
        assert_eq!(frames.body, Frame::new(361.0, 60.0, 458.0, 126.0));
        assert_eq!(frames.content, Frame::new(379.0, 74.0, 422.0, 100.0));
        assert_eq!(frames.footer, Frame::new(361.0, 186.0, 458.0, 47.0));
    }

    /// Кнопки прижаты к правому краю подвала с промежутком 8, примечание занимает остаток слева.
    #[test]
    fn buttons_stay_at_the_right_edge_of_the_footer() {
        let frames = layout(1180.0, 720.0, &spec());
        assert_eq!(
            frames.buttons,
            vec![
                Frame::new(617.0, 187.0, 80.0, 26.0),
                Frame::new(705.0, 187.0, 100.0, 26.0),
            ]
        );
        assert_eq!(frames.note, Some(Frame::new(375.0, 192.0, 234.0, 16.0)));
        let bare = layout(
            1180.0,
            720.0,
            &SheetSpec {
                buttons: Vec::new(),
                ..spec()
            },
        );
        assert_eq!(bare.note, Some(Frame::new(375.0, 192.0, 430.0, 16.0)));
        assert_eq!(note_width(460.0, &[80.0, 100.0]), 234.0);
        assert_eq!(note_width(460.0, &[]), 430.0);
    }

    /// Примечание в две строки выше кнопки: подвал растёт, кнопки и примечание стоят по середине
    /// строки подвала (`align-items: center`).
    #[test]
    fn two_line_note_grows_the_footer() {
        let frames = layout(
            1180.0,
            720.0,
            &SheetSpec {
                note: Some(32.0),
                ..spec()
            },
        );
        assert_eq!(frames.footer.height, 1.0 + 10.0 + 32.0 + 10.0);
        assert_eq!(frames.note, Some(Frame::new(375.0, 187.0, 234.0, 32.0)));
        assert_eq!(frames.buttons[0].y, 187.0 + 3.0);
        assert_eq!(frames.plate.height, 224.0 + 6.0);
    }

    /// Без значка и пояснения заголовок начинается у поля шапки, тело идёт сразу за шапкой.
    #[test]
    fn header_without_icon_and_sub_is_one_title_row() {
        let frames = layout(
            1180.0,
            720.0,
            &SheetSpec {
                icon: false,
                sub: None,
                ..spec()
            },
        );
        assert_eq!(frames.icon, None);
        assert_eq!(frames.title, Frame::new(379.0, 14.0, 422.0, 18.0));
        assert_eq!(frames.sub, None);
        assert_eq!(frames.body.y, 36.0);
    }

    /// Высокое тело прокручивается: плашка кончается за 40 точек до нижнего края окна, подвал
    /// остаётся виден.
    #[test]
    fn tall_body_scrolls_inside_the_window() {
        let frames = layout(
            1180.0,
            400.0,
            &SheetSpec {
                body: 900.0,
                lead: 0.0,
                ..spec()
            },
        );
        assert_eq!(frames.plate.height, 360.0);
        assert!(frames.scrolls);
        assert_eq!(frames.body.height, 360.0 - 1.0 - 47.0 - 60.0);
        assert_eq!(frames.footer.y + frames.footer.height + 1.0, 360.0);
        assert_eq!(frames.content.height, 900.0);
        // Поля тела прокручиваются вместе с содержимым: 4 + 900 + 12 против видимой высоты.
        assert_eq!(frames.scroll_range, 4.0 + 900.0 + 12.0 - frames.body.height);
        assert_eq!(layout(1180.0, 720.0, &spec()).scroll_range, 0.0);
    }

    /// Колёсико сдвигает тело в пределах диапазона прокрутки.
    #[test]
    fn wheel_scrolls_within_the_range() {
        assert_eq!(scroll_by(0.0, 30.0, 100.0), 30.0);
        assert_eq!(scroll_by(90.0, 30.0, 100.0), 100.0);
        assert_eq!(scroll_by(10.0, -30.0, 100.0), 0.0);
        assert_eq!(scroll_by(0.0, 30.0, 0.0), 0.0);
    }

    /// Фокус на невидимой части тела ставит её по середине области, видимая часть сдвиг не
    /// меняет; сдвиг не выходит из диапазона.
    #[test]
    fn focus_reveals_a_hidden_part_at_the_middle() {
        assert_eq!(reveal(0.0, 200.0, 20.0, 46.0, 500.0), 0.0);
        assert_eq!(reveal(0.0, 200.0, 300.0, 326.0, 500.0), 213.0);
        assert_eq!(reveal(300.0, 200.0, 20.0, 46.0, 500.0), 0.0);
        assert_eq!(reveal(0.0, 200.0, 680.0, 706.0, 500.0), 500.0);
        assert_eq!(reveal(100.0, 200.0, 90.0, 116.0, 500.0), 3.0);
    }

    /// Своя ширина формы сохраняет плашку по середине окна.
    #[test]
    fn own_width_keeps_the_sheet_centered() {
        let frames = layout(
            1000.0,
            720.0,
            &SheetSpec {
                width: 560.0,
                ..spec()
            },
        );
        assert_eq!(frames.plate.x, 220.0);
        assert_eq!(frames.plate.width, 560.0);
    }

    fn action(key: Option<&str>, primary: bool, enabled: bool) -> SheetAction {
        SheetAction {
            key: key.map(str::to_owned),
            primary,
            enabled,
            hidden: false,
        }
    }

    fn actions() -> Vec<SheetAction> {
        vec![action(Some("Esc"), false, true), action(None, true, true)]
    }

    fn other(chord: &str) -> SheetKey {
        SheetKey::Other(chord.to_owned())
    }

    /// `Esc` закрывает, `Tab` и `Shift-Tab` идут по кругу при любом фокусе.
    #[test]
    fn escape_cancels_and_tab_cycles_from_any_focus() {
        for focus in [
            SheetFocus::Plate,
            SheetFocus::Field { multiline: true },
            SheetFocus::Action(0),
            SheetFocus::Control,
        ] {
            assert_eq!(
                key_intent(&actions(), focus, &SheetKey::Escape),
                SheetIntent::Cancel
            );
            assert_eq!(
                key_intent(&actions(), focus, &SheetKey::Tab),
                SheetIntent::FocusNext
            );
            assert_eq!(
                key_intent(&actions(), focus, &SheetKey::BackTab),
                SheetIntent::FocusPrevious
            );
        }
    }

    /// `Enter` исполняет главное действие с плашки и из однострочного поля, в многострочном
    /// остаётся у поля; `Cmd-Enter` исполняет его и оттуда.
    #[test]
    fn enter_runs_the_primary_action_outside_a_multiline_field() {
        let line = SheetFocus::Field { multiline: false };
        let area = SheetFocus::Field { multiline: true };
        for focus in [SheetFocus::Plate, line] {
            assert_eq!(
                key_intent(&actions(), focus, &SheetKey::Enter),
                SheetIntent::Run(1)
            );
        }
        assert_eq!(
            key_intent(&actions(), area, &SheetKey::Enter),
            SheetIntent::Field
        );
        assert_eq!(
            key_intent(&actions(), area, &SheetKey::CmdEnter),
            SheetIntent::Run(1)
        );
    }

    /// `Enter` и `Space` нажимают то, что под фокусом: кнопку подвала или контрол тела, а не
    /// главное действие.
    #[test]
    fn enter_and_space_press_what_is_focused() {
        for key in [SheetKey::Enter, SheetKey::Space] {
            assert_eq!(
                key_intent(&actions(), SheetFocus::Action(0), &key),
                SheetIntent::Run(0)
            );
            assert_eq!(
                key_intent(&actions(), SheetFocus::Control, &key),
                SheetIntent::Press
            );
        }
        assert_eq!(
            key_intent(&actions(), SheetFocus::Plate, &SheetKey::Space),
            SheetIntent::Swallow
        );
        assert_eq!(
            key_intent(
                &actions(),
                SheetFocus::Field { multiline: false },
                &SheetKey::Space
            ),
            SheetIntent::Field
        );
    }

    /// Недоступное и скрытое главное действие клавишу забирает, но не исполняется.
    #[test]
    fn disabled_or_hidden_primary_action_swallows_the_key() {
        let disabled = vec![action(None, true, false)];
        let hidden = vec![SheetAction {
            hidden: true,
            ..action(Some("y"), true, true)
        }];
        for key in [SheetKey::Enter, SheetKey::CmdEnter] {
            assert_eq!(
                key_intent(&disabled, SheetFocus::Plate, &key),
                SheetIntent::Swallow
            );
            assert_eq!(
                key_intent(&hidden, SheetFocus::Plate, &key),
                SheetIntent::Swallow
            );
        }
        assert_eq!(
            key_intent(&hidden, SheetFocus::Plate, &other("y")),
            SheetIntent::Swallow
        );
        assert_eq!(
            key_intent(&disabled, SheetFocus::Action(0), &SheetKey::Enter),
            SheetIntent::Swallow
        );
    }

    /// Клавиша действия исполняет его вне поля, в поле она — ввод; чужая клавиша проглочена.
    #[test]
    fn action_key_runs_its_action_outside_fields() {
        let actions = vec![
            action(Some("y"), false, true),
            action(Some("n"), false, false),
        ];
        assert_eq!(
            key_intent(&actions, SheetFocus::Plate, &other("y")),
            SheetIntent::Run(0)
        );
        assert_eq!(
            key_intent(&actions, SheetFocus::Control, &other("y")),
            SheetIntent::Run(0)
        );
        assert_eq!(
            key_intent(&actions, SheetFocus::Plate, &other("n")),
            SheetIntent::Swallow
        );
        assert_eq!(
            key_intent(&actions, SheetFocus::Plate, &other("q")),
            SheetIntent::Swallow
        );
        assert_eq!(
            key_intent(
                &actions,
                SheetFocus::Field { multiline: false },
                &other("y")
            ),
            SheetIntent::Field
        );
    }
}
