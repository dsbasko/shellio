//! Поповер — короткая сводка у источника по правилам `S.popover` и `.pop` прототипа: плашка
//! верхнего слоя главного окна у своего источника, без затемнения. Здесь чистое размещение:
//! поповер открывается туда, где больше места, и за окно не выходит — длинное тело прокручивается.

use crate::chrome_bar::Frame;

/// Ширина поповера без своей ширины (`spec.width || 320`).
pub const POPOVER_WIDTH: f64 = 320.0;
/// Поле до края окна по горизонтали и по вертикали.
const EDGE_X: f64 = 8.0;
const EDGE_Y: f64 = 14.0;
/// Промежуток между источником и поповером.
const ANCHOR_GAP: f64 = 6.0;
/// Места снизу хватает без сравнения с местом сверху.
const ROOM_BELOW: f64 = 360.0;
/// Линия плашки (`.float { border: 1px }`).
const BORDER: f64 = 1.0;
/// Шапка (`.pop-h { padding: 10px 12px 6px }`) и нижнее поле тела (`.pop-b { padding: 0 0 8px }`).
const HEAD_TOP: f64 = 10.0;
const HEAD_BOTTOM: f64 = 6.0;
const HEAD_X: f64 = 12.0;
const BODY_BOTTOM: f64 = 8.0;

/// Края источника в системе координат содержимого окна, начало сверху слева.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anchor {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
}

/// Измеренные части поповера.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PopoverSpec {
    /// Ширина плашки вместе с линиями.
    pub width: f64,
    /// Высота строки заголовка; `None` — шапки нет.
    pub title_line: Option<f64>,
    /// Высота содержимого тела без полей.
    pub body: f64,
}

/// Рамки частей в системе координат содержимого окна, начало сверху слева.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PopoverLayout {
    pub plate: Frame,
    /// Поповер открыт под источником, иначе — над ним.
    pub below: bool,
    pub title: Option<Frame>,
    /// Видимая область тела вместе с нижним полем.
    pub body: Frame,
    /// Место содержимого тела: выше видимой области — при прокрутке.
    pub content: Frame,
    pub scrolls: bool,
}

impl PopoverLayout {
    /// Наибольшая прокрутка тела: содержимое с нижним полем минус видимая область.
    pub fn max_scroll(&self) -> f64 {
        (self.content.height + BODY_BOTTOM - self.body.height).max(0.0)
    }
}

/// Размещение поповера в окне `width` × `height` у источника `anchor`; без источника — по
/// середине окна под отметкой 80, как в прототипе.
pub fn layout(
    width: f64,
    height: f64,
    anchor: Option<Anchor>,
    spec: &PopoverSpec,
) -> PopoverLayout {
    let anchor = anchor.unwrap_or(Anchor {
        left: width / 2.0,
        right: width / 2.0,
        top: 80.0,
        bottom: 80.0,
    });
    // У правого края поповер выравнивается по правому краю источника, иначе — по левому.
    let wanted = if anchor.right - spec.width > EDGE_X && anchor.left + spec.width > width - EDGE_X
    {
        anchor.right - spec.width
    } else {
        anchor.left
    };
    let x = wanted.min(width - spec.width - EDGE_X).max(EDGE_X);
    let room_below = height - anchor.bottom - EDGE_Y;
    let room_above = anchor.top - EDGE_Y;
    let below = room_below >= ROOM_BELOW || room_below >= room_above;
    let limit = (if below { room_below } else { room_above })
        .round()
        .max(0.0);
    let head = spec
        .title_line
        .map_or(0.0, |line| HEAD_TOP + line + HEAD_BOTTOM);
    let natural = spec.body + BODY_BOTTOM;
    let room = (limit - 2.0 * BORDER - head).max(0.0);
    let body_height = natural.min(room);
    let plate_height = (2.0 * BORDER + head + body_height).min(limit);
    let y = if below {
        anchor.bottom + ANCHOR_GAP
    } else {
        anchor.top - ANCHOR_GAP - plate_height
    };
    let inner_x = x + BORDER;
    let inner_y = y + BORDER;
    let inner_width = (spec.width - 2.0 * BORDER).max(0.0);
    PopoverLayout {
        plate: Frame::new(x, y, spec.width, plate_height),
        below,
        title: spec.title_line.map(|line| {
            Frame::new(
                inner_x + HEAD_X,
                inner_y + HEAD_TOP,
                (inner_width - 2.0 * HEAD_X).max(0.0),
                line,
            )
        }),
        body: Frame::new(inner_x, inner_y + head, inner_width, body_height),
        content: Frame::new(inner_x, inner_y + head, inner_width, spec.body),
        scrolls: natural > body_height,
    }
}

/// Клавиша открытого поповера. Остальные приходят записью keymap.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PopoverKey {
    Escape,
    Tab,
    BackTab,
    Enter,
    Space,
    Down,
    Up,
    Other(String),
}

/// Что держит фокус внутри поповера.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopoverFocus {
    /// Сама плашка: ни поле, ни контрол.
    Plate,
    Field,
    /// Нажимаемый контрол тела.
    Control,
}

/// Исход клавиши открытого поповера.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopoverIntent {
    /// Закрыть без действия.
    Cancel,
    FocusNext,
    FocusPrevious,
    /// Нажать контрол под фокусом.
    Press,
    /// Клавишу получает поле ввода.
    Field,
    /// Клавишу получает окно: поповер её не забирает.
    Pass,
    /// Курсор строк встаёт на эту строку.
    Cursor(usize),
    /// Исполнить строку под курсором.
    Activate(usize),
    /// Своя клавиша поповера: номер в его списке клавиш (`onKey` прототипа).
    Key(usize),
    /// Клавиша проглочена.
    Swallow,
}

/// Исход клавиши по правилам `S.popover` прототипа при `rows` строках и курсоре `cursor`: `Esc`
/// закрывает, `Tab` идёт по кругу, `Enter` и `Space` нажимают контрол под фокусом, своя клавиша
/// поповера из `keys` (`onKey` прототипа) — его, в поле клавиша достаётся полю, аккорд с `Cmd` проходит окну, `Down`/`j` и `Up`/`k` ведут курсор по строкам
/// через край, `Enter` и `Space` исполняют строку под курсором. Остальное проглочено.
pub fn key_intent(
    rows: usize,
    cursor: Option<usize>,
    focus: PopoverFocus,
    keys: &[String],
    key: &PopoverKey,
) -> PopoverIntent {
    match key {
        PopoverKey::Escape => return PopoverIntent::Cancel,
        PopoverKey::Tab => return PopoverIntent::FocusNext,
        PopoverKey::BackTab => return PopoverIntent::FocusPrevious,
        PopoverKey::Enter | PopoverKey::Space if focus == PopoverFocus::Control => {
            return PopoverIntent::Press;
        }
        PopoverKey::Other(chord) => {
            if let Some(at) = keys.iter().position(|own| own == chord) {
                return PopoverIntent::Key(at);
            }
        }
        _ => {}
    }
    if focus == PopoverFocus::Field {
        return PopoverIntent::Field;
    }
    let step = match key {
        PopoverKey::Other(chord) if chord.starts_with("Cmd-") => return PopoverIntent::Pass,
        PopoverKey::Down => Some(true),
        PopoverKey::Up => Some(false),
        PopoverKey::Other(chord) if chord == "j" => Some(true),
        PopoverKey::Other(chord) if chord == "k" => Some(false),
        _ => None,
    };
    match (step, key) {
        (Some(_), _) if rows == 0 => PopoverIntent::Swallow,
        (Some(true), _) => PopoverIntent::Cursor(cursor.map_or(0, |at| (at + 1) % rows)),
        (Some(false), _) => {
            PopoverIntent::Cursor(cursor.map_or(rows - 1, |at| (at + rows - 1) % rows))
        }
        (None, PopoverKey::Enter | PopoverKey::Space) => cursor
            .filter(|at| *at < rows)
            .map_or(PopoverIntent::Swallow, PopoverIntent::Activate),
        (None, _) => PopoverIntent::Swallow,
    }
}

/// Исход клавиши поповера со списком и полем запроса (`onKey` выбора проектов прототипа) при
/// `rows` строках списка и курсоре `cursor`: `Esc` закрывает, `Tab` идёт по кругу, `Enter` и
/// `Space` нажимают кнопку под фокусом. `Down`/`Ctrl-n` и `Up`/`Ctrl-p` ведут курсор и при вводе,
/// `j`/`k` — только вне поля; курсор у края стоит, а курсор без места встаёт на первую строку.
/// `Enter` исполняет строку под курсором и при вводе, `Space` — только вне поля. Остальное в поле
/// достаётся полю, вне поля аккорд с `Cmd` проходит окну, прочее проглочено.
pub fn list_key_intent(
    rows: usize,
    cursor: Option<usize>,
    focus: PopoverFocus,
    key: &PopoverKey,
) -> PopoverIntent {
    let typing = focus == PopoverFocus::Field;
    match key {
        PopoverKey::Escape => return PopoverIntent::Cancel,
        PopoverKey::Tab => return PopoverIntent::FocusNext,
        PopoverKey::BackTab => return PopoverIntent::FocusPrevious,
        PopoverKey::Enter | PopoverKey::Space if focus == PopoverFocus::Control => {
            return PopoverIntent::Press;
        }
        _ => {}
    }
    let step = match key {
        PopoverKey::Down => Some(true),
        PopoverKey::Up => Some(false),
        PopoverKey::Other(chord) => match chord.as_str() {
            "Ctrl-n" => Some(true),
            "Ctrl-p" => Some(false),
            "j" if !typing => Some(true),
            "k" if !typing => Some(false),
            _ => None,
        },
        _ => None,
    };
    if let Some(down) = step {
        if rows == 0 {
            return PopoverIntent::Swallow;
        }
        let at = match cursor.filter(|at| *at < rows) {
            None => 0,
            Some(at) if down => (at + 1).min(rows - 1),
            Some(at) => at.saturating_sub(1),
        };
        return PopoverIntent::Cursor(at);
    }
    let shown = cursor.filter(|at| *at < rows);
    match (key, shown) {
        (PopoverKey::Enter, Some(at)) => return PopoverIntent::Activate(at),
        (PopoverKey::Space, Some(at)) if !typing => return PopoverIntent::Activate(at),
        _ => {}
    }
    match key {
        _ if typing => PopoverIntent::Field,
        PopoverKey::Other(chord) if chord.starts_with("Cmd-") => PopoverIntent::Pass,
        _ => PopoverIntent::Swallow,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(body: f64) -> PopoverSpec {
        PopoverSpec {
            width: POPOVER_WIDTH,
            title_line: Some(18.0),
            body,
        }
    }

    fn anchor(left: f64, top: f64, width: f64, height: f64) -> Option<Anchor> {
        Some(Anchor {
            left,
            right: left + width,
            top,
            bottom: top + height,
        })
    }

    /// Источник в заголовке окна 1180 × 720: поповер под ним на промежутке 6, по левому краю
    /// источника, шапка 10 + 18 + 6, тело с нижним полем 8.
    #[test]
    fn popover_opens_below_its_anchor() {
        let frames = layout(1180.0, 720.0, anchor(80.0, 6.0, 120.0, 24.0), &spec(200.0));
        assert!(frames.below);
        assert_eq!(frames.plate, Frame::new(80.0, 36.0, 320.0, 244.0));
        assert_eq!(frames.title, Some(Frame::new(93.0, 47.0, 294.0, 18.0)));
        assert_eq!(frames.body, Frame::new(81.0, 71.0, 318.0, 208.0));
        assert!(!frames.scrolls);
    }

    /// У правого края окна поповер выравнивается по правому краю источника и держит поле 8.
    #[test]
    fn popover_at_the_right_edge_aligns_to_the_right_of_its_anchor() {
        let frames = layout(1180.0, 720.0, anchor(1100.0, 6.0, 60.0, 24.0), &spec(100.0));
        assert_eq!(frames.plate.x, 840.0);
        let tight = layout(1180.0, 720.0, anchor(1150.0, 6.0, 28.0, 24.0), &spec(100.0));
        assert_eq!(tight.plate.x, 852.0);
        let left = layout(1180.0, 720.0, anchor(2.0, 6.0, 20.0, 24.0), &spec(100.0));
        assert_eq!(left.plate.x, 8.0);
    }

    /// Источник у нижнего края: места снизу меньше 360 и меньше, чем сверху, — поповер
    /// открывается вверх и нижним краем стоит на промежутке 6 над источником.
    #[test]
    fn popover_opens_above_when_there_is_more_room() {
        let frames = layout(
            1180.0,
            720.0,
            anchor(900.0, 694.0, 40.0, 20.0),
            &spec(100.0),
        );
        assert!(!frames.below);
        assert_eq!(frames.plate.height, 144.0);
        assert_eq!(frames.plate.y + frames.plate.height, 688.0);
        let middle = layout(
            1180.0,
            720.0,
            anchor(900.0, 330.0, 40.0, 20.0),
            &spec(100.0),
        );
        assert!(middle.below, "снизу 356, сверху 316");
        let lower = layout(
            1180.0,
            720.0,
            anchor(900.0, 400.0, 40.0, 20.0),
            &spec(100.0),
        );
        assert!(!lower.below, "снизу 286, сверху 386");
    }

    /// Тело, которое помещается, не прокручивается; длинное прокручивается до своего нижнего поля.
    #[test]
    fn scroll_ends_at_the_bottom_padding_of_the_body() {
        let anchor = Anchor {
            left: 20.0,
            right: 120.0,
            top: 10.0,
            bottom: 36.0,
        };
        let short = layout(1180.0, 720.0, Some(anchor), &spec(100.0));
        assert!(!short.scrolls);
        assert_eq!(short.max_scroll(), 0.0);
        let long = layout(1180.0, 720.0, Some(anchor), &spec(2000.0));
        assert!(long.scrolls);
        assert_eq!(long.max_scroll(), 2000.0 + BODY_BOTTOM - long.body.height);
        // При наибольшей прокрутке низ содержимого с полем совпадает с низом видимой области.
        assert_eq!(
            long.content.y - long.max_scroll() + long.content.height + BODY_BOTTOM,
            long.body.y + long.body.height
        );
    }

    /// Длинное тело прокручивается: плашка не выходит за окно с полем 14.
    #[test]
    fn long_body_scrolls_inside_the_window() {
        let frames = layout(1180.0, 720.0, anchor(80.0, 6.0, 120.0, 24.0), &spec(2000.0));
        assert!(frames.scrolls);
        assert_eq!(frames.plate.height, 676.0);
        assert_eq!(frames.plate.y + frames.plate.height, 712.0);
        assert_eq!(frames.content.height, 2000.0);
    }

    /// Без источника поповер стоит по середине окна под отметкой 80.
    #[test]
    fn popover_without_an_anchor_hangs_from_the_middle() {
        let frames = layout(
            1180.0,
            720.0,
            None,
            &PopoverSpec {
                title_line: None,
                ..spec(100.0)
            },
        );
        assert_eq!(frames.plate, Frame::new(590.0, 86.0, 320.0, 110.0));
        assert_eq!(frames.title, None);
    }

    fn other(chord: &str) -> PopoverKey {
        PopoverKey::Other(chord.to_owned())
    }

    /// `Down`/`j` и `Up`/`k` ведут курсор по строкам через край; без курсора — первая и последняя.
    #[test]
    fn cursor_moves_over_rows_and_wraps() {
        let plate = PopoverFocus::Plate;
        for down in [PopoverKey::Down, other("j")] {
            assert_eq!(
                key_intent(3, None, plate, &[], &down),
                PopoverIntent::Cursor(0)
            );
            assert_eq!(
                key_intent(3, Some(0), plate, &[], &down),
                PopoverIntent::Cursor(1)
            );
            assert_eq!(
                key_intent(3, Some(2), plate, &[], &down),
                PopoverIntent::Cursor(0)
            );
            assert_eq!(
                key_intent(0, None, plate, &[], &down),
                PopoverIntent::Swallow
            );
        }
        for up in [PopoverKey::Up, other("k")] {
            assert_eq!(
                key_intent(3, None, plate, &[], &up),
                PopoverIntent::Cursor(2)
            );
            assert_eq!(
                key_intent(3, Some(0), plate, &[], &up),
                PopoverIntent::Cursor(2)
            );
            assert_eq!(
                key_intent(3, Some(2), plate, &[], &up),
                PopoverIntent::Cursor(1)
            );
        }
    }

    /// `Enter` и `Space` нажимают контрол под фокусом, иначе исполняют строку под курсором; без
    /// курсора клавиша проглочена.
    #[test]
    fn enter_and_space_press_the_control_or_the_row() {
        for key in [PopoverKey::Enter, PopoverKey::Space] {
            assert_eq!(
                key_intent(3, Some(1), PopoverFocus::Control, &[], &key),
                PopoverIntent::Press
            );
            assert_eq!(
                key_intent(3, Some(1), PopoverFocus::Plate, &[], &key),
                PopoverIntent::Activate(1)
            );
            assert_eq!(
                key_intent(3, None, PopoverFocus::Plate, &[], &key),
                PopoverIntent::Swallow
            );
            assert_eq!(
                key_intent(1, Some(4), PopoverFocus::Plate, &[], &key),
                PopoverIntent::Swallow
            );
        }
    }

    /// В поле клавиши достаются полю, кроме `Esc` и `Tab`; аккорд с `Cmd` вне поля проходит окну,
    /// чужая клавиша проглочена.
    #[test]
    fn field_keeps_its_keys_and_command_chords_pass_to_the_window() {
        let field = PopoverFocus::Field;
        for key in [
            PopoverKey::Enter,
            PopoverKey::Down,
            other("j"),
            other("Cmd-1"),
        ] {
            assert_eq!(
                key_intent(3, Some(0), field, &[], &key),
                PopoverIntent::Field
            );
        }
        assert_eq!(
            key_intent(3, Some(0), field, &[], &PopoverKey::Escape),
            PopoverIntent::Cancel
        );
        assert_eq!(
            key_intent(3, Some(0), field, &[], &PopoverKey::Tab),
            PopoverIntent::FocusNext
        );
        assert_eq!(
            key_intent(3, Some(0), field, &[], &PopoverKey::BackTab),
            PopoverIntent::FocusPrevious
        );
        assert_eq!(
            key_intent(3, Some(0), PopoverFocus::Plate, &[], &other("Cmd-1")),
            PopoverIntent::Pass
        );
        assert_eq!(
            key_intent(3, Some(0), PopoverFocus::Plate, &[], &other("x")),
            PopoverIntent::Swallow
        );
    }

    /// Курсор списка с полем: стрелки и `Ctrl-n`/`Ctrl-p` ходят и при вводе, `j`/`k` — только вне
    /// поля; у края курсор стоит, без места встаёт на первую строку; пустой список клавишу глотает.
    #[test]
    fn list_cursor_stops_at_the_edges_and_letters_move_it_only_outside_the_field() {
        let (field, plate) = (PopoverFocus::Field, PopoverFocus::Plate);
        for focus in [field, plate] {
            for down in [PopoverKey::Down, other("Ctrl-n")] {
                assert_eq!(
                    list_key_intent(3, Some(0), focus, &down),
                    PopoverIntent::Cursor(1)
                );
                assert_eq!(
                    list_key_intent(3, Some(2), focus, &down),
                    PopoverIntent::Cursor(2)
                );
                assert_eq!(
                    list_key_intent(3, None, focus, &down),
                    PopoverIntent::Cursor(0)
                );
                assert_eq!(
                    list_key_intent(0, None, focus, &down),
                    PopoverIntent::Swallow
                );
            }
            for up in [PopoverKey::Up, other("Ctrl-p")] {
                assert_eq!(
                    list_key_intent(3, Some(2), focus, &up),
                    PopoverIntent::Cursor(1)
                );
                assert_eq!(
                    list_key_intent(3, Some(0), focus, &up),
                    PopoverIntent::Cursor(0)
                );
                assert_eq!(
                    list_key_intent(3, None, focus, &up),
                    PopoverIntent::Cursor(0)
                );
                // Курсор за краем выдачи — строки уже нет: как без места.
                assert_eq!(
                    list_key_intent(3, Some(7), focus, &up),
                    PopoverIntent::Cursor(0)
                );
            }
        }
        assert_eq!(
            list_key_intent(3, Some(0), plate, &other("j")),
            PopoverIntent::Cursor(1)
        );
        assert_eq!(
            list_key_intent(3, Some(1), plate, &other("k")),
            PopoverIntent::Cursor(0)
        );
        for letter in ["j", "k"] {
            assert_eq!(
                list_key_intent(3, Some(1), field, &other(letter)),
                PopoverIntent::Field
            );
        }
    }

    /// `Enter` исполняет строку под курсором и при вводе, `Space` — только вне поля; кнопка под
    /// фокусом нажимается обеими; без строки под курсором `Enter` в поле достаётся полю.
    #[test]
    fn list_enter_runs_the_row_while_typing_and_space_only_outside_the_field() {
        let (field, plate) = (PopoverFocus::Field, PopoverFocus::Plate);
        assert_eq!(
            list_key_intent(3, Some(1), field, &PopoverKey::Enter),
            PopoverIntent::Activate(1)
        );
        assert_eq!(
            list_key_intent(3, Some(1), plate, &PopoverKey::Enter),
            PopoverIntent::Activate(1)
        );
        assert_eq!(
            list_key_intent(3, Some(1), plate, &PopoverKey::Space),
            PopoverIntent::Activate(1)
        );
        assert_eq!(
            list_key_intent(3, Some(1), field, &PopoverKey::Space),
            PopoverIntent::Field
        );
        assert_eq!(
            list_key_intent(0, None, field, &PopoverKey::Enter),
            PopoverIntent::Field
        );
        assert_eq!(
            list_key_intent(2, Some(5), plate, &PopoverKey::Enter),
            PopoverIntent::Swallow
        );
        for key in [PopoverKey::Enter, PopoverKey::Space] {
            assert_eq!(
                list_key_intent(3, Some(1), PopoverFocus::Control, &key),
                PopoverIntent::Press
            );
        }
    }

    /// `Esc` и `Tab` действуют везде; в поле прочее достаётся полю, вне поля аккорд с `Cmd`
    /// проходит окну, чужая клавиша проглочена.
    #[test]
    fn list_field_keeps_other_keys_and_command_chords_pass_outside_it() {
        let (field, plate) = (PopoverFocus::Field, PopoverFocus::Plate);
        for focus in [field, plate, PopoverFocus::Control] {
            assert_eq!(
                list_key_intent(3, Some(0), focus, &PopoverKey::Escape),
                PopoverIntent::Cancel
            );
            assert_eq!(
                list_key_intent(3, Some(0), focus, &PopoverKey::Tab),
                PopoverIntent::FocusNext
            );
            assert_eq!(
                list_key_intent(3, Some(0), focus, &PopoverKey::BackTab),
                PopoverIntent::FocusPrevious
            );
        }
        for key in [other("x"), other("Cmd-1")] {
            assert_eq!(
                list_key_intent(3, Some(0), field, &key),
                PopoverIntent::Field
            );
        }
        assert_eq!(
            list_key_intent(3, Some(0), plate, &other("Cmd-1")),
            PopoverIntent::Pass
        );
        assert_eq!(
            list_key_intent(3, Some(0), plate, &other("x")),
            PopoverIntent::Swallow
        );
    }

    /// Своя клавиша поповера (`onKey` прототипа) — его номер в списке; чужая проглочена, `j`
    /// по-прежнему ведёт курсор, аккорд с `Cmd` проходит окну.
    #[test]
    fn own_keys_of_the_popover_come_with_their_number() {
        let keys = ["1".to_owned(), "2".to_owned(), "n".to_owned()];
        let plate = PopoverFocus::Plate;
        assert_eq!(
            key_intent(3, None, plate, &keys, &other("n")),
            PopoverIntent::Key(2)
        );
        assert_eq!(
            key_intent(3, None, plate, &keys, &other("2")),
            PopoverIntent::Key(1)
        );
        assert_eq!(
            key_intent(3, None, plate, &keys, &other("3")),
            PopoverIntent::Swallow
        );
        assert_eq!(
            key_intent(3, None, plate, &keys, &other("j")),
            PopoverIntent::Cursor(0)
        );
        assert_eq!(
            key_intent(3, None, plate, &keys, &other("Cmd-1")),
            PopoverIntent::Pass
        );
    }
}
