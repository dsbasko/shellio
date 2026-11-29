//! Sheet — форма или подтверждение необратимого действия по правилам `.sheet` прототипа: плашка
//! верхнего слоя главного окна по середине у верхнего края, без верхней линии и верхних
//! скруглений, над затемнением всего окна. Здесь чистая раскладка: шапка со значком и заголовком,
//! пояснение, тело с прокруткой и подвал с примечанием и кнопками.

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
/// Подвал (`.sheet-f { gap: 8px; padding: 10px 14px; border-top: 1px }`) и кнопка высотой 26.
const FOOT_Y: f64 = 10.0;
const FOOT_X: f64 = 14.0;
const FOOT_GAP: f64 = 8.0;
const FOOT_LINE: f64 = 1.0;
/// Высота кнопки (`.btn { height: 26px }`).
pub const BUTTON_HEIGHT: f64 = 26.0;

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
    pub note: bool,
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
    pub footer: Frame,
    pub note: Option<Frame>,
    pub buttons: Vec<Frame>,
}

/// Раскладка sheet в окне `width` × `height`. Плашка не выходит за `height - 40`: лишнее забирает
/// прокрутка тела.
pub fn layout(width: f64, height: f64, spec: &SheetSpec) -> SheetLayout {
    let x = ((width - spec.width) / 2.0).round();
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
    let text_width = (inner_width - 2.0 * HEAD_X).max(0.0);
    let mut y = header.height;
    let sub = spec.sub.map(|text| {
        let frame = Frame::new(inner_x + HEAD_X, y, text_width, text);
        y += text + SUB_BOTTOM;
        frame
    });
    let footer_height = FOOT_LINE + 2.0 * FOOT_Y + BUTTON_HEIGHT;
    let natural = BODY_TOP + spec.body + BODY_BOTTOM;
    let limit = (height - BOTTOM_ROOM).max(0.0);
    let room = (limit - y - footer_height - BORDER).max(0.0);
    let body_height = natural.min(room);
    let body = Frame::new(inner_x, y, inner_width, body_height);
    let content = Frame::new(inner_x + HEAD_X, y + BODY_TOP, text_width, spec.body);
    let footer = Frame::new(inner_x, y + body_height, inner_width, footer_height);
    let button_y = footer.y + FOOT_LINE + FOOT_Y;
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
    let note = spec.note.then(|| {
        let left = inner_x + FOOT_X;
        let end = if spec.buttons.is_empty() {
            inner_x + inner_width - FOOT_X
        } else {
            right
        };
        Frame::new(left, button_y, (end - left).max(0.0), BUTTON_HEIGHT)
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
        footer,
        note,
        buttons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> SheetSpec {
        SheetSpec {
            width: SHEET_WIDTH,
            icon: true,
            title_line: 18.0,
            sub: Some(16.0),
            body: 100.0,
            note: true,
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
        assert_eq!(frames.note, Some(Frame::new(375.0, 187.0, 234.0, 26.0)));
        let bare = layout(
            1180.0,
            720.0,
            &SheetSpec {
                buttons: Vec::new(),
                ..spec()
            },
        );
        assert_eq!(bare.note, Some(Frame::new(375.0, 187.0, 430.0, 26.0)));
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
                ..spec()
            },
        );
        assert_eq!(frames.plate.height, 360.0);
        assert!(frames.scrolls);
        assert_eq!(frames.body.height, 360.0 - 1.0 - 47.0 - 60.0);
        assert_eq!(frames.footer.y + frames.footer.height + 1.0, 360.0);
        assert_eq!(frames.content.height, 900.0);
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
}
