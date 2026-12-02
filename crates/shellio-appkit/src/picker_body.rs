//! Тело поповера выбора — разметка `S.projPick` прототипа в `.pop-b`: поле запроса `.pick-q`,
//! список `.pick-list` со своей прокруткой и подвал `.pick-foot` вне прокрутки — строка
//! «Показано 100 из N» `.pick-more` с плоской малой кнопкой и ряд малых кнопок `.pick-add` с
//! переносом. Здесь чистая раскладка; кадры — в точках содержимого тела, начало сверху слева.

use crate::button::SMALL_BUTTON_HEIGHT;
use crate::chrome_bar::Frame;

/// Поля блока поля запроса (`padding: 0 10px 8px`).
const FIELD_X: f64 = 10.0;
const FIELD_BOTTOM: f64 = 8.0;
/// Предел высоты списка (`max-height: min(340px, 46vh)`).
const LIST_MAX: f64 = 340.0;
const LIST_VIEWPORT_SHARE: f64 = 0.46;
/// Подвал: отступ сверху, линия, поля и промежуток строк (`margin-top: 4px; border-top: 1px;
/// padding: 8px 10px 0; gap: 6px`).
const FOOT_TOP: f64 = 4.0;
const FOOT_LINE: f64 = 1.0;
const FOOT_PAD_TOP: f64 = 8.0;
const FOOT_X: f64 = 10.0;
const FOOT_GAP: f64 = 6.0;
/// Промежуток подписи и кнопки строки «Показано 100 из N» (`gap: 8px`).
const MORE_GAP: f64 = 8.0;
/// Промежуток кнопок ряда добавления (`gap: 6px`).
const ADD_GAP: f64 = 6.0;
/// Пустая выдача `.pop .pad` (`padding: 4px 12px 8px`).
const EMPTY_TOP: f64 = 4.0;
const EMPTY_X: f64 = 12.0;
const EMPTY_BOTTOM: f64 = 8.0;

/// Измеренные части тела выбора.
#[derive(Clone, Debug, PartialEq)]
pub struct PickerBodySpec {
    /// Высота поля запроса.
    pub field: f64,
    /// Высота содержимого списка во всю его длину.
    pub list: f64,
    /// Строка «Показано 100 из N»: высота строки подписи и ширина кнопки; `None` — выдача в
    /// пределе, строки нет.
    pub more: Option<(f64, f64)>,
    /// Ширины кнопок ряда добавления слева направо.
    pub add: Vec<f64>,
}

/// Кадры частей тела выбора.
#[derive(Clone, Debug, PartialEq)]
pub struct PickerBodyLayout {
    pub field: Frame,
    /// Видимая область списка.
    pub list: Frame,
    /// Содержимое списка выше видимой области: список прокручивается.
    pub scrolls: bool,
    /// Линия над подвалом во всю ширину тела.
    pub line: Frame,
    pub more_label: Option<Frame>,
    pub more_button: Option<Frame>,
    pub add: Vec<Frame>,
    /// Высота тела без нижнего поля `.pop-b`.
    pub height: f64,
}

/// Предел высоты списка в окне высотой `window_height`.
#[must_use]
pub fn picker_list_limit(window_height: f64) -> f64 {
    LIST_MAX.min(window_height.max(0.0) * LIST_VIEWPORT_SHARE)
}

/// Раскладка тела выбора шириной `width` в окне высотой `window_height`: поле во всю ширину с
/// полями 10, список во всю ширину не выше [`picker_list_limit`], подвал под ним — подпись слева
/// и кнопка у правого края строки «Показано 100 из N» по середине строки, кнопки добавления
/// подряд с переносом на новую строку, когда следующая не помещается.
#[must_use]
pub fn picker_body_layout(
    width: f64,
    window_height: f64,
    spec: &PickerBodySpec,
) -> PickerBodyLayout {
    let width = width.max(0.0);
    let field = Frame::new(FIELD_X, 0.0, (width - 2.0 * FIELD_X).max(0.0), spec.field);
    let mut y = spec.field + FIELD_BOTTOM;
    let natural = spec.list.max(0.0);
    let list_height = natural.min(picker_list_limit(window_height));
    let list = Frame::new(0.0, y, width, list_height);
    y += list_height + FOOT_TOP;
    let line = Frame::new(0.0, y, width, FOOT_LINE);
    y += FOOT_LINE + FOOT_PAD_TOP;
    let inner = (width - 2.0 * FOOT_X).max(0.0);
    let (more_label, more_button) = match spec.more {
        Some((label, button)) => {
            let row = label.max(SMALL_BUTTON_HEIGHT);
            let button_frame = Frame::new(
                FOOT_X + (inner - button).max(0.0),
                y + (row - SMALL_BUTTON_HEIGHT) / 2.0,
                button.min(inner),
                SMALL_BUTTON_HEIGHT,
            );
            let label_frame = Frame::new(
                FOOT_X,
                y + (row - label) / 2.0,
                (inner - button - MORE_GAP).max(0.0),
                label,
            );
            y += row + FOOT_GAP;
            (Some(label_frame), Some(button_frame))
        }
        None => (None, None),
    };
    let mut add = Vec::with_capacity(spec.add.len());
    let mut x = 0.0;
    for button in &spec.add {
        let button = button.min(inner);
        if x > 0.0 && x + button > inner {
            x = 0.0;
            y += SMALL_BUTTON_HEIGHT + ADD_GAP;
        }
        add.push(Frame::new(FOOT_X + x, y, button, SMALL_BUTTON_HEIGHT));
        x += button + ADD_GAP;
    }
    if !spec.add.is_empty() {
        y += SMALL_BUTTON_HEIGHT;
    } else if spec.more.is_some() {
        y -= FOOT_GAP;
    }
    PickerBodyLayout {
        field,
        list,
        scrolls: natural > list_height,
        line,
        more_label,
        more_button,
        add,
        height: y,
    }
}

/// Строка пустой выдачи «Ничего не найдено» в списке шириной `width` со строкой подписи `line`:
/// кадр текста и высота содержимого списка.
#[must_use]
pub fn picker_empty_layout(width: f64, line: f64) -> (Frame, f64) {
    (
        Frame::new(EMPTY_X, EMPTY_TOP, (width - 2.0 * EMPTY_X).max(0.0), line),
        EMPTY_TOP + line + EMPTY_BOTTOM,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Тело плашки шириной 380 без линий.
    const WIDTH: f64 = 378.0;

    fn spec(list: f64, more: bool) -> PickerBodySpec {
        PickerBodySpec {
            field: 30.0,
            list,
            more: more.then_some((16.0, 110.0)),
            add: vec![116.0, 98.0, 110.0],
        }
    }

    /// Поле с полями 10 и 8 снизу, короткий список во всю высоту, линия подвала через 4, кнопки
    /// подряд через 6 под полем 8 подвала.
    #[test]
    fn short_list_keeps_its_height_and_the_footer_follows_it() {
        let frames = picker_body_layout(WIDTH, 720.0, &spec(120.0, false));
        assert_eq!(frames.field, Frame::new(10.0, 0.0, 358.0, 30.0));
        assert_eq!(frames.list, Frame::new(0.0, 38.0, WIDTH, 120.0));
        assert!(!frames.scrolls);
        assert_eq!(frames.line, Frame::new(0.0, 162.0, WIDTH, 1.0));
        assert_eq!(frames.more_label, None);
        assert_eq!(frames.more_button, None);
        assert_eq!(
            frames.add,
            [
                Frame::new(10.0, 171.0, 116.0, 22.0),
                Frame::new(132.0, 171.0, 98.0, 22.0),
                Frame::new(236.0, 171.0, 110.0, 22.0),
            ]
        );
        assert_eq!(frames.height, 193.0);
    }

    /// Длинный список упирается в 340 или в 46 % высоты окна и прокручивается сам: подвал стоит
    /// под видимой областью.
    #[test]
    fn long_list_scrolls_inside_the_lesser_of_340_and_46_percent_of_the_window() {
        let tall = picker_body_layout(WIDTH, 1000.0, &spec(2000.0, false));
        assert_eq!(tall.list.height, 340.0);
        assert!(tall.scrolls);
        assert_eq!(tall.line.y, 38.0 + 340.0 + 4.0);
        let low = picker_body_layout(WIDTH, 500.0, &spec(2000.0, false));
        assert_eq!(low.list.height, 230.0);
        assert_eq!(picker_list_limit(500.0), 230.0);
        assert_eq!(picker_list_limit(0.0), 0.0);
    }

    /// Строка «Показано 100 из N» — первая строка подвала: кнопка у правого края, подпись слева,
    /// обе по середине строки высотой кнопки; ряд добавления — через 6 под ней.
    #[test]
    fn more_row_comes_first_in_the_footer_with_its_button_at_the_right() {
        let frames = picker_body_layout(WIDTH, 720.0, &spec(120.0, true));
        assert_eq!(
            frames.more_button,
            Some(Frame::new(258.0, 171.0, 110.0, 22.0))
        );
        assert_eq!(
            frames.more_label,
            Some(Frame::new(10.0, 174.0, 240.0, 16.0))
        );
        assert_eq!(frames.add[0], Frame::new(10.0, 199.0, 116.0, 22.0));
        assert_eq!(frames.height, 221.0);
    }

    /// Кнопка, которая не помещается в строку, переносится на следующую через 6.
    #[test]
    fn add_buttons_wrap_when_the_next_one_does_not_fit() {
        let frames = picker_body_layout(260.0, 720.0, &spec(0.0, false));
        assert_eq!(frames.list.height, 0.0);
        assert_eq!(frames.add[0], Frame::new(10.0, 51.0, 116.0, 22.0));
        assert_eq!(frames.add[1], Frame::new(132.0, 51.0, 98.0, 22.0));
        assert_eq!(frames.add[2], Frame::new(10.0, 79.0, 110.0, 22.0));
        assert_eq!(frames.height, 101.0);
    }

    /// Пустая выдача — текст с полями 4, 12 и 8.
    #[test]
    fn empty_result_is_padded_text() {
        let (text, height) = picker_empty_layout(WIDTH, 16.0);
        assert_eq!(text, Frame::new(12.0, 4.0, 354.0, 16.0));
        assert_eq!(height, 28.0);
    }
}
