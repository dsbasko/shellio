//! Тело переключателя «Проект и рабочая область» — разметка `S.switcher` прототипа в `.pop-b`:
//! строка «Сейчас» `.sw-now`, поле запроса в блоке с полями `0 10px 8px` и две колонки `K.cols` —
//! проекты шириной 240 и рабочие области на остаток, между ними линия `.div-v`. Колонка — заголовок
//! раздела `.sec` и список `.sw-list` со своей прокруткой. Здесь чистая раскладка; кадры — в
//! точках содержимого тела, начало сверху слева.

use crate::button::SMALL_BUTTON_HEIGHT;
use crate::chrome_bar::Frame;
use crate::popover::{PopoverFocus, PopoverKey};

/// Поля строки «Сейчас» (`padding: 0 12px 8px`) и промежуток её частей (`gap: 6px`).
const NOW_X: f64 = 12.0;
const NOW_BOTTOM: f64 = 8.0;
const NOW_GAP: f64 = 6.0;
/// Предел ширины имени проекта (`max-width: 45%`).
const NOW_PROJECT_SHARE: f64 = 0.45;
/// Поля блока поля запроса (`padding: 0 10px 8px`).
const FIELD_X: f64 = 10.0;
const FIELD_BOTTOM: f64 = 8.0;
/// Ширина колонки проектов (`flex: 0 0 240px`) и линии между колонками (`.div-v`).
const PROJECTS_WIDTH: f64 = 240.0;
const DIVIDER: f64 = 1.0;
/// Заголовок раздела `.sec`: отступ сверху, высота и поля (`margin-top: 4px; height: 30px;
/// padding: 0 12px`).
const SEC_TOP: f64 = 4.0;
const SEC_HEIGHT: f64 = 30.0;
const SEC_X: f64 = 12.0;
/// Предел высоты списка колонки (`.sw-list { max-height: 320px }`).
const LIST_MAX: f64 = 320.0;

/// Измеренная строка «Сейчас».
#[derive(Clone, Debug, PartialEq)]
pub enum SwitcherNowSpec {
    /// Проект не открыт: одна подпись шириной `width`.
    Closed { width: f64 },
    /// Открытое место. Ширины — по набору: подпись «Сейчас:», имя проекта, точка, имя области;
    /// `removed` — подпись «· Убран» и ширина малой кнопки «Вернуть».
    Open {
        label: f64,
        project: f64,
        dot: f64,
        area: f64,
        removed: Option<(f64, f64)>,
    },
}

/// Измеренные части тела переключателя.
#[derive(Clone, Debug, PartialEq)]
pub struct SwitcherBodySpec {
    /// Высота строки текста `--t-sm`.
    pub line: f64,
    /// Высота строки «Сейчас»: `.sw-now` задаёт только размер `--t-sm`, высота строки тела
    /// `--lh-body` наследуется от `body`.
    pub row: f64,
    pub now: SwitcherNowSpec,
    /// Высота поля запроса.
    pub field: f64,
    /// Высота строки текста заголовка раздела.
    pub caption: f64,
    /// Высоты содержимого списков колонок во всю длину: проекты, рабочие области.
    pub lists: [f64; 2],
}

/// Кадры строки «Сейчас». У закрытого места есть только `label`.
#[derive(Clone, Debug, PartialEq)]
pub struct SwitcherNowLayout {
    pub label: Frame,
    pub project: Option<Frame>,
    pub dot: Option<Frame>,
    pub area: Option<Frame>,
    pub removed: Option<Frame>,
    pub restore: Option<Frame>,
}

/// Кадры колонки.
#[derive(Clone, Debug, PartialEq)]
pub struct SwitcherColumnLayout {
    /// Вся колонка.
    pub column: Frame,
    /// Подпись заголовка раздела по середине его строки.
    pub title: Frame,
    /// Видимая область списка.
    pub list: Frame,
    /// Содержимое списка выше видимой области: список прокручивается.
    pub scrolls: bool,
}

/// Кадры частей тела переключателя.
#[derive(Clone, Debug, PartialEq)]
pub struct SwitcherBodyLayout {
    pub now: SwitcherNowLayout,
    pub field: Frame,
    /// Колонки проектов и рабочих областей.
    pub columns: [SwitcherColumnLayout; 2],
    /// Линия между колонками во всю высоту строки колонок.
    pub divider: Frame,
    /// Высота тела без нижнего поля `.pop-b`.
    pub height: f64,
}

/// Строка «Сейчас» шириной `width` высотой `height` по флексу `.sw-now`: части подряд через 6,
/// имя проекта не шире 45 % строки, имя области сжимается до нуля, остальные не сжимаются;
/// кнопка «Вернуть» прижата к правому краю (`margin-left: auto`). Все части — по середине строки.
fn now_layout(width: f64, height: f64, line: f64, spec: &SwitcherNowSpec) -> SwitcherNowLayout {
    let text = |x: f64, w: f64| Frame::new(x, (height - line) / 2.0, w.max(0.0), line);
    let inner = (width - 2.0 * NOW_X).max(0.0);
    match *spec {
        SwitcherNowSpec::Closed { width: label } => SwitcherNowLayout {
            label: text(NOW_X, label),
            project: None,
            dot: None,
            area: None,
            removed: None,
            restore: None,
        },
        SwitcherNowSpec::Open {
            label,
            project,
            dot,
            area,
            removed,
        } => {
            let project = project.min(inner * NOW_PROJECT_SHARE);
            let (removed_width, button) = removed.unwrap_or((0.0, 0.0));
            let parts = if removed.is_some() { 5.0 } else { 3.0 };
            let fixed = label + project + dot + removed_width + button + parts * NOW_GAP;
            let area = area.min((inner - fixed).max(0.0));
            let mut x = NOW_X;
            let label_frame = text(x, label);
            x += label + NOW_GAP;
            let project_frame = text(x, project);
            x += project + NOW_GAP;
            let dot_frame = text(x, dot);
            x += dot + NOW_GAP;
            let area_frame = text(x, area);
            x += area + NOW_GAP;
            let (removed, restore) = match removed {
                Some((removed, button)) => {
                    let removed_frame = text(x, removed);
                    x += removed + NOW_GAP;
                    let right = (NOW_X + inner - button).max(x);
                    let restore = Frame::new(
                        right,
                        (height - SMALL_BUTTON_HEIGHT) / 2.0,
                        button,
                        SMALL_BUTTON_HEIGHT,
                    );
                    (Some(removed_frame), Some(restore))
                }
                None => (None, None),
            };
            SwitcherNowLayout {
                label: label_frame,
                project: Some(project_frame),
                dot: Some(dot_frame),
                area: Some(area_frame),
                removed,
                restore,
            }
        }
    }
}

/// Раскладка тела переключателя шириной `width`: строка «Сейчас» высотой строки тела (с кнопкой
/// «Вернуть» — высотой малой кнопки), поле во всю ширину с полями 10, под ним колонки — проекты
/// шириной 240, линия 1 и рабочие области на остаток. Колонка — заголовок раздела высотой 30 через
/// 4 сверху и список не выше 320; строка колонок и линия — по высоте большей колонки.
#[must_use]
pub fn switcher_body_layout(width: f64, spec: &SwitcherBodySpec) -> SwitcherBodyLayout {
    let width = width.max(0.0);
    let now_height = match spec.now {
        SwitcherNowSpec::Open {
            removed: Some(_), ..
        } => spec.row.max(SMALL_BUTTON_HEIGHT),
        _ => spec.row,
    };
    let now = now_layout(width, now_height, spec.line, &spec.now);
    let mut y = now_height + NOW_BOTTOM;
    let field = Frame::new(FIELD_X, y, (width - 2.0 * FIELD_X).max(0.0), spec.field);
    y += spec.field + FIELD_BOTTOM;
    let first = PROJECTS_WIDTH.min(width);
    let second = (width - first - DIVIDER).max(0.0);
    let visible = spec.lists.map(|list| list.clamp(0.0, LIST_MAX));
    let height = SEC_TOP + SEC_HEIGHT + visible[0].max(visible[1]);
    let column = |x: f64, w: f64, at: usize| SwitcherColumnLayout {
        column: Frame::new(x, y, w, height),
        title: Frame::new(
            x + SEC_X,
            y + SEC_TOP + (SEC_HEIGHT - spec.caption) / 2.0,
            (w - 2.0 * SEC_X).max(0.0),
            spec.caption,
        ),
        list: Frame::new(x, y + SEC_TOP + SEC_HEIGHT, w, visible[at]),
        scrolls: spec.lists[at] > visible[at],
    };
    let columns = [column(0.0, first, 0), column(first + DIVIDER, second, 1)];
    let divider = Frame::new(first, y, DIVIDER.min(width - first), height);
    SwitcherBodyLayout {
        now,
        field,
        columns,
        divider,
        height: y + height,
    }
}

/// Колонка курсора переключателя.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwitcherColumn {
    Projects,
    Workbenches,
}

/// Исход клавиши открытого переключателя.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwitcherIntent {
    /// Закрыть без действия.
    Cancel,
    FocusNext,
    FocusPrevious,
    /// Нажать контрол под фокусом.
    Press,
    /// Курсор переходит в колонку.
    Column(SwitcherColumn),
    /// Шаг курсора в его колонке: `true` — вниз.
    Step(bool),
    /// Открыть выбранное.
    Open,
    /// Клавишу получает поле ввода.
    Field,
    /// Клавишу получает окно.
    Pass,
    /// Клавиша проглочена.
    Swallow,
}

/// Исход клавиши по `S.switcher` прототипа в порядке `S.popover`: `Esc` закрывает, `Tab` идёт по
/// кругу, `Enter` и `Space` нажимают контрол под фокусом; затем `onKey` — `Left`/`Right` выбирают
/// колонку, `Down`/`Ctrl-n` и `Up`/`Ctrl-p` ведут курсор, `Enter` открывает выбранное, и всё это
/// также при вводе; остальное в поле достаётся полю, вне поля аккорд с `Cmd` проходит окну, прочее
/// проглочено.
#[must_use]
pub fn switcher_key_intent(focus: PopoverFocus, key: &PopoverKey) -> SwitcherIntent {
    match key {
        PopoverKey::Escape => return SwitcherIntent::Cancel,
        PopoverKey::Tab => return SwitcherIntent::FocusNext,
        PopoverKey::BackTab => return SwitcherIntent::FocusPrevious,
        PopoverKey::Enter | PopoverKey::Space if focus == PopoverFocus::Control => {
            return SwitcherIntent::Press;
        }
        PopoverKey::Enter => return SwitcherIntent::Open,
        PopoverKey::Down => return SwitcherIntent::Step(true),
        PopoverKey::Up => return SwitcherIntent::Step(false),
        PopoverKey::Other(chord) => match chord.as_str() {
            "Left" => return SwitcherIntent::Column(SwitcherColumn::Projects),
            "Right" => return SwitcherIntent::Column(SwitcherColumn::Workbenches),
            "Ctrl-n" => return SwitcherIntent::Step(true),
            "Ctrl-p" => return SwitcherIntent::Step(false),
            _ => {}
        },
        PopoverKey::Space => {}
    }
    match key {
        _ if focus == PopoverFocus::Field => SwitcherIntent::Field,
        PopoverKey::Other(chord) if chord.starts_with("Cmd-") => SwitcherIntent::Pass,
        _ => SwitcherIntent::Swallow,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Тело плашки шириной 520 без линий.
    const WIDTH: f64 = 518.0;

    fn spec(now: SwitcherNowSpec, lists: [f64; 2]) -> SwitcherBodySpec {
        SwitcherBodySpec {
            line: 16.0,
            row: 18.0,
            now,
            field: 30.0,
            caption: 14.0,
            lists,
        }
    }

    fn open(removed: Option<(f64, f64)>) -> SwitcherNowSpec {
        SwitcherNowSpec::Open {
            label: 50.0,
            project: 60.0,
            dot: 5.0,
            area: 80.0,
            removed,
        }
    }

    /// «Сейчас» с полями 12 и 8 снизу, поле с полями 10 и 8, колонки 240 и остаток через линию 1:
    /// заголовок высотой 30 через 4, список по высоте содержимого, строка колонок — по большей.
    #[test]
    fn now_field_and_two_columns_stack_with_the_paddings_of_the_prototype() {
        let frames = switcher_body_layout(WIDTH, &spec(open(None), [108.0, 72.0]));
        assert_eq!(frames.now.label, Frame::new(12.0, 1.0, 50.0, 16.0));
        assert_eq!(frames.now.project, Some(Frame::new(68.0, 1.0, 60.0, 16.0)));
        assert_eq!(frames.now.dot, Some(Frame::new(134.0, 1.0, 5.0, 16.0)));
        assert_eq!(frames.now.area, Some(Frame::new(145.0, 1.0, 80.0, 16.0)));
        assert_eq!(frames.now.restore, None);
        assert_eq!(frames.field, Frame::new(10.0, 26.0, 498.0, 30.0));
        let [projects, areas] = &frames.columns;
        assert_eq!(projects.column, Frame::new(0.0, 64.0, 240.0, 142.0));
        assert_eq!(projects.title, Frame::new(12.0, 76.0, 216.0, 14.0));
        assert_eq!(projects.list, Frame::new(0.0, 98.0, 240.0, 108.0));
        assert_eq!(areas.column, Frame::new(241.0, 64.0, 277.0, 142.0));
        assert_eq!(areas.list, Frame::new(241.0, 98.0, 277.0, 72.0));
        assert!(!projects.scrolls && !areas.scrolls);
        assert_eq!(frames.divider, Frame::new(240.0, 64.0, 1.0, 142.0));
        assert_eq!(frames.height, 206.0);
    }

    /// Список длиннее 320 прокручивается в своей колонке; другая колонка не растёт.
    #[test]
    fn a_long_list_scrolls_inside_320_points() {
        let frames = switcher_body_layout(WIDTH, &spec(open(None), [2000.0, 36.0]));
        assert_eq!(frames.columns[0].list.height, 320.0);
        assert!(frames.columns[0].scrolls);
        assert_eq!(frames.columns[1].list.height, 36.0);
        assert!(!frames.columns[1].scrolls);
        assert_eq!(frames.divider.height, 354.0);
    }

    /// Убранный текущий: «· Убран» после области, «Вернуть» у правого края, строка высотой
    /// малой кнопки, текст по её середине.
    #[test]
    fn removed_current_puts_restore_at_the_right_edge() {
        let frames = switcher_body_layout(WIDTH, &spec(open(Some((44.0, 64.0))), [36.0, 36.0]));
        assert_eq!(frames.now.label, Frame::new(12.0, 3.0, 50.0, 16.0));
        assert_eq!(frames.now.removed, Some(Frame::new(231.0, 3.0, 44.0, 16.0)));
        assert_eq!(frames.now.restore, Some(Frame::new(442.0, 0.0, 64.0, 22.0)));
        assert_eq!(frames.field.y, 30.0);
    }

    /// Длинное имя проекта упирается в 45 % строки, имя области сжимается на остаток.
    #[test]
    fn long_names_shrink_the_project_to_45_percent_and_the_area_to_the_rest() {
        let now = SwitcherNowSpec::Open {
            label: 50.0,
            project: 400.0,
            dot: 5.0,
            area: 400.0,
            removed: None,
        };
        let frames = switcher_body_layout(WIDTH, &spec(now, [0.0, 0.0]));
        let project = frames.now.project.unwrap();
        assert_eq!(project.width, 494.0 * 0.45);
        let area = frames.now.area.unwrap();
        assert!((area.x + area.width - (12.0 + 494.0)).abs() < 1e-9);
    }

    /// Проект не открыт: одна подпись, колонки без строк — только заголовки.
    #[test]
    fn closed_place_is_one_label() {
        let frames = switcher_body_layout(
            WIDTH,
            &spec(SwitcherNowSpec::Closed { width: 120.0 }, [0.0, 0.0]),
        );
        assert_eq!(frames.now.label, Frame::new(12.0, 1.0, 120.0, 16.0));
        assert_eq!(frames.now.project, None);
        assert_eq!(frames.columns[0].list.height, 0.0);
        assert_eq!(frames.height, 64.0 + 34.0);
    }

    fn other(name: &str) -> PopoverKey {
        PopoverKey::Other(name.to_owned())
    }

    /// Клавиши `onKey` переключателя действуют и при вводе: поле стрелки и `Enter` не получает.
    #[test]
    fn switcher_keys_act_while_typing() {
        let field = PopoverFocus::Field;
        assert_eq!(
            switcher_key_intent(field, &other("Left")),
            SwitcherIntent::Column(SwitcherColumn::Projects)
        );
        assert_eq!(
            switcher_key_intent(field, &other("Right")),
            SwitcherIntent::Column(SwitcherColumn::Workbenches)
        );
        assert_eq!(
            switcher_key_intent(field, &PopoverKey::Down),
            SwitcherIntent::Step(true)
        );
        assert_eq!(
            switcher_key_intent(field, &other("Ctrl-p")),
            SwitcherIntent::Step(false)
        );
        assert_eq!(
            switcher_key_intent(field, &PopoverKey::Enter),
            SwitcherIntent::Open
        );
        assert_eq!(
            switcher_key_intent(field, &PopoverKey::Space),
            SwitcherIntent::Field
        );
        assert_eq!(
            switcher_key_intent(field, &other("j")),
            SwitcherIntent::Field
        );
        assert_eq!(
            switcher_key_intent(field, &other("Cmd-a")),
            SwitcherIntent::Field
        );
    }

    /// Контрол под фокусом нажимают `Enter` и `Space`; вне поля буквы проглочены, `Cmd` проходит.
    #[test]
    fn switcher_keys_outside_the_field() {
        let control = PopoverFocus::Control;
        assert_eq!(
            switcher_key_intent(control, &PopoverKey::Enter),
            SwitcherIntent::Press
        );
        assert_eq!(
            switcher_key_intent(control, &PopoverKey::Space),
            SwitcherIntent::Press
        );
        let plate = PopoverFocus::Plate;
        assert_eq!(
            switcher_key_intent(plate, &PopoverKey::Escape),
            SwitcherIntent::Cancel
        );
        assert_eq!(
            switcher_key_intent(plate, &PopoverKey::Tab),
            SwitcherIntent::FocusNext
        );
        assert_eq!(
            switcher_key_intent(plate, &PopoverKey::BackTab),
            SwitcherIntent::FocusPrevious
        );
        assert_eq!(
            switcher_key_intent(plate, &PopoverKey::Enter),
            SwitcherIntent::Open
        );
        assert_eq!(
            switcher_key_intent(plate, &PopoverKey::Space),
            SwitcherIntent::Swallow
        );
        assert_eq!(
            switcher_key_intent(plate, &other("j")),
            SwitcherIntent::Swallow
        );
        assert_eq!(
            switcher_key_intent(plate, &other("Cmd-1")),
            SwitcherIntent::Pass
        );
    }
}
