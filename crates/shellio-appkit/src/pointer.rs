//! Отклик элемента на указатель (`:hover` и `:active` прототипа): тон в покое, под указателем и
//! при нажатии. Чистая часть — выбор тона, вид — область слежения и окраска кнопки. Смена тона
//! мгновенная: у правил наведения прототипа нет `transition`.

use std::cell::Cell;

use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2_app_kit::{NSButton, NSTrackingArea, NSTrackingAreaOptions, NSView};
use objc2_foundation::NSRect;
use shellio_theme::{Colors, Srgb8};

use crate::button::ButtonPress;
use crate::layer::{self, without_actions};

/// Тон элемента: заливка, цвет значка или подписи и линия. `None` у заливки и линии — прозрачные,
/// у цвета — цвет оставляет владелец.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tone {
    pub fill: Option<Srgb8>,
    pub ink: Option<Srgb8>,
    pub line: Option<Srgb8>,
}

impl Tone {
    /// Тон с заливкой `fill` и цветом `ink`, без линии.
    pub fn new(fill: Option<Srgb8>, ink: Option<Srgb8>) -> Tone {
        Tone {
            fill,
            ink,
            line: None,
        }
    }
}

/// Тоны элемента по положению указателя.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tones {
    pub rest: Tone,
    pub hover: Tone,
    pub pressed: Tone,
}

impl Tones {
    /// Тоны элемента, у которого нажатие красится как наведение (правила без `:active`).
    pub fn hover_only(rest: Tone, hover: Tone) -> Tones {
        Tones {
            rest,
            hover,
            pressed: hover,
        }
    }

    /// Тон при положении указателя `press`. Недоступный элемент указатель не замечает
    /// (`pointer-events: none`) и остаётся в покое.
    pub fn tone(&self, press: ButtonPress, enabled: bool) -> Tone {
        match press {
            _ if !enabled => self.rest,
            ButtonPress::Rest => self.rest,
            ButtonPress::Hover => self.hover,
            ButtonPress::Pressed => self.pressed,
        }
    }
}

/// Состояние указателя над видом: положение и тоны. Вид передаёт сюда свои `mouseEntered:`,
/// `mouseExited:` и нажатие и красит себя полученным тоном.
#[derive(Debug, Default)]
pub(crate) struct Pointer {
    press: Cell<ButtonPress>,
    tones: Cell<Option<Tones>>,
}

impl Pointer {
    /// Вид `view` следит за указателем с тонами `tones`: первая передача добавляет область
    /// слежения. Положение берётся по текущему указателю — вид мог появиться прямо под ним.
    /// Возвращает тон, которым вид красится сейчас.
    pub(crate) fn track(&self, view: &NSView, tones: Tones, enabled: bool) -> Tone {
        if self.tones.replace(Some(tones)).is_none() {
            add_area(view);
        }
        if self.press.get() != ButtonPress::Pressed {
            self.press.set(if inside(view) {
                ButtonPress::Hover
            } else {
                ButtonPress::Rest
            });
        }
        tones.tone(self.press.get(), enabled)
    }

    /// Новое положение указателя. Возвращает тон, если вид следит за указателем и тон надо
    /// перекрасить.
    pub(crate) fn set(&self, press: ButtonPress, enabled: bool) -> Option<Tone> {
        let tones = self.tones.get()?;
        let before = self.press.replace(press);
        (before != press).then(|| tones.tone(press, enabled))
    }

    /// Нажатие закончилось: под указателем вид остаётся наведённым, за его пределами — в покое.
    pub(crate) fn release(&self, view: &NSView, enabled: bool) -> Option<Tone> {
        let press = if inside(view) {
            ButtonPress::Hover
        } else {
            ButtonPress::Rest
        };
        self.set(press, enabled)
    }

    /// Положение забыто: скрытие и переиспользование вида `mouseExited:` не присылают.
    pub(crate) fn reset(&self, enabled: bool) -> Option<Tone> {
        self.set(ButtonPress::Rest, enabled)
    }

    /// Тон по текущему положению; `None` — вид за указателем не следит.
    pub(crate) fn tone(&self, enabled: bool) -> Option<Tone> {
        Some(self.tones.get()?.tone(self.press.get(), enabled))
    }
}

/// Скругление кнопки-значка заголовка и панели (`.ib { border-radius: 5px }`).
pub(crate) const IB_RADIUS: f64 = 5.0;
/// Скругление кнопок строки навигатора и шеврона (`.tree-more`, `.tree-chev { border-radius: 4px }`).
pub(crate) const TREE_BUTTON_RADIUS: f64 = 4.0;

/// Кнопка-значок `.ib`: в покое `text-3` без заливки, нажатая (`.ib.on`) — `chrome-hi` и `text`;
/// под указателем `chrome-hi` и `text`, при нажатии `chrome-press`. У `.ib.on` заливка `chrome-hi`
/// держится и при нажатии: правило стоит в CSS позже `:active`.
pub fn ib(colors: &Colors, on: bool) -> Tones {
    let hi = Tone::new(Some(colors.chrome_hi), Some(colors.text));
    Tones {
        rest: if on {
            hi
        } else {
            Tone::new(None, Some(colors.text_3))
        },
        hover: hi,
        pressed: if on {
            hi
        } else {
            Tone::new(Some(colors.chrome_press), Some(colors.text))
        },
    }
}

/// Кнопка действия строки навигатора (`.tree-more`): в покое без заливки цвета `rest`, под
/// указателем `chrome-press` и `text`. Правила `:active` у неё нет.
pub fn tree_more(colors: &Colors, rest: Srgb8) -> Tones {
    Tones::hover_only(
        Tone::new(None, Some(rest)),
        Tone::new(Some(colors.chrome_press), Some(colors.text)),
    )
}

/// Плоская кнопка-значок (`.btn.flat.only`, кнопки раздела навигатора): в покое без заливки цвета
/// `rest`, под указателем и при нажатии `hover` и `text` (`.btn.flat:hover` точнее `.btn:active`).
pub fn flat_only(colors: &Colors, rest: Srgb8) -> Tones {
    Tones::hover_only(
        Tone::new(None, Some(rest)),
        Tone::new(Some(colors.hover), Some(colors.text)),
    )
}

/// Шеврон строки навигатора (`.tree-chev:hover`): заливка `chrome-press`, цвет значка не меняется.
pub fn tree_chev(colors: &Colors) -> Tones {
    Tones::hover_only(Tone::default(), Tone::new(Some(colors.chrome_press), None))
}

/// Кнопка воркспейса заголовка (`.ws-btn`): под указателем `hover`, при нажатии `chrome-press`;
/// цвета названия и шеврона не меняются.
pub fn ws_btn(colors: &Colors) -> Tones {
    Tones {
        rest: Tone::default(),
        hover: Tone::new(Some(colors.hover), None),
        pressed: Tone::new(Some(colors.chrome_press), None),
    }
}

/// Поле поиска заголовка (`.search`): в покое `surface`, линия `line`, подпись `text-3`; под
/// указателем линия `line-2` и подпись `text-2`; при нажатии ещё заливка `chrome-press`.
pub fn search(colors: &Colors) -> Tones {
    let hover = Tone {
        fill: Some(colors.surface),
        ink: Some(colors.text_2),
        line: Some(colors.line_2),
    };
    Tones {
        rest: Tone {
            fill: Some(colors.surface),
            ink: Some(colors.text_3),
            line: Some(colors.line),
        },
        hover,
        pressed: Tone {
            fill: Some(colors.chrome_press),
            ..hover
        },
    }
}

/// Сегмент переключателя (`.seg-i`): в покое `text-3` без заливки, выбранный (`.seg-i.on`) и под
/// указателем — `chrome-hi` и `text`. Правила `:active` нет.
pub fn seg_i(colors: &Colors, on: bool) -> Tones {
    let hi = Tone::new(Some(colors.chrome_hi), Some(colors.text));
    Tones::hover_only(
        if on {
            hi
        } else {
            Tone::new(None, Some(colors.text_3))
        },
        hi,
    )
}

/// Ссылка-кнопка (`.lnk`): в покое `text-2` без заливки, под указателем `hover` и `text`, при
/// нажатии `chrome-press`.
pub fn lnk(colors: &Colors) -> Tones {
    Tones {
        rest: Tone::new(None, Some(colors.text_2)),
        hover: Tone::new(Some(colors.hover), Some(colors.text)),
        pressed: Tone::new(Some(colors.chrome_press), Some(colors.text)),
    }
}

/// Счётчик уведомлений строки статуса (`.toast .toast-n`): в покое `text-3`, под указателем
/// `hover` и `text`.
pub fn toast_n(colors: &Colors) -> Tones {
    Tones::hover_only(
        Tone::new(None, Some(colors.text_3)),
        Tone::new(Some(colors.hover), Some(colors.text)),
    )
}

/// Добавляет виду область слежения за входом и выходом указателя по видимой части вида.
pub(crate) fn add_area(view: &NSView) {
    area(view, false);
}

/// Параметры области слежения. Область, созданная с указателем внутри без `AssumeInside`,
/// считает его снаружи: выход из неё не придёт.
fn area_options(assume_inside: bool) -> NSTrackingAreaOptions {
    let options = NSTrackingAreaOptions::MouseEnteredAndExited
        | NSTrackingAreaOptions::ActiveInKeyWindow
        | NSTrackingAreaOptions::InVisibleRect;
    if assume_inside {
        options | NSTrackingAreaOptions::AssumeInside
    } else {
        options
    }
}

/// Добавляет виду область слежения по видимой части вида и возвращает её; `assume_inside` —
/// указатель уже над видом, и первым событием области будет выход.
pub(crate) fn area(view: &NSView, assume_inside: bool) -> Retained<NSTrackingArea> {
    let options = area_options(assume_inside);
    let owner: &NSObject = view;
    // SAFETY: владелец области — сам вид, он держит область до освобождения; область не держит
    // владельца, и после освобождения вида события ей не приходят.
    let area = unsafe {
        NSTrackingArea::initWithRect_options_owner_userInfo(
            NSTrackingArea::alloc(),
            NSRect::ZERO,
            options,
            Some(owner.as_ref()),
            None,
        )
    };
    view.addTrackingArea(&area);
    area
}

/// Указатель внутри видимого вида `view` его окна.
pub(crate) fn inside(view: &NSView) -> bool {
    if view.isHiddenOrHasHiddenAncestor() {
        return false;
    }
    view.window().is_some_and(|window| {
        let point = view.convertPoint_fromView(window.mouseLocationOutsideOfEventStream(), None);
        let bounds = view.bounds();
        point.x >= 0.0
            && point.y >= 0.0
            && point.x < bounds.size.width
            && point.y < bounds.size.height
    })
}

/// Красит кнопку-значок тоном `tone`: заливка слоя со скруглением `radius` и цвет значка.
/// Линию кнопка-значок не рисует.
pub(crate) fn paint_button(button: &NSButton, tone: Tone, radius: f64) {
    if let Some(ink) = tone.ink {
        button.setContentTintColor(Some(&layer::ns_color(ink)));
    }
    if tone.fill.is_some() && !button.wantsLayer() {
        button.setWantsLayer(true);
    }
    let Some(fill) = button.layer() else {
        return;
    };
    without_actions(|| {
        match tone.fill {
            Some(color) => layer::set_fill(&fill, color),
            None => fill.setBackgroundColor(None),
        }
        layer::set_radius(&fill, radius);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Область над указателем считает его внутри, иначе — снаружи; остальное у обеих одно.
    #[test]
    fn area_assumes_the_pointer_inside_only_when_asked() {
        assert!(area_options(true).contains(NSTrackingAreaOptions::AssumeInside));
        assert!(!area_options(false).contains(NSTrackingAreaOptions::AssumeInside));
        assert_eq!(
            area_options(true) & !NSTrackingAreaOptions::AssumeInside,
            area_options(false)
        );
    }

    const A: Srgb8 = Srgb8::new(1, 2, 3);
    const B: Srgb8 = Srgb8::new(4, 5, 6);
    const C: Srgb8 = Srgb8::new(7, 8, 9);

    fn tones() -> Tones {
        Tones {
            rest: Tone::new(None, Some(A)),
            hover: Tone::new(Some(B), Some(C)),
            pressed: Tone::new(Some(C), Some(C)),
        }
    }

    #[test]
    fn tone_follows_the_pointer() {
        let tones = tones();
        assert_eq!(tones.tone(ButtonPress::Rest, true), tones.rest);
        assert_eq!(tones.tone(ButtonPress::Hover, true), tones.hover);
        assert_eq!(tones.tone(ButtonPress::Pressed, true), tones.pressed);
    }

    #[test]
    fn disabled_element_stays_at_rest() {
        let tones = tones();
        assert_eq!(tones.tone(ButtonPress::Hover, false), tones.rest);
        assert_eq!(tones.tone(ButtonPress::Pressed, false), tones.rest);
    }

    #[test]
    fn hover_only_presses_like_hover() {
        let tones = Tones::hover_only(Tone::default(), Tone::new(Some(B), None));
        assert_eq!(tones.pressed, tones.hover);
    }

    #[test]
    fn pointer_repaints_only_on_change_and_only_when_tracking() {
        let pointer = Pointer::default();
        assert_eq!(pointer.set(ButtonPress::Hover, true), None);
        pointer.tones.set(Some(tones()));
        assert_eq!(pointer.set(ButtonPress::Hover, true), Some(tones().hover));
        assert_eq!(pointer.set(ButtonPress::Hover, true), None);
        assert_eq!(pointer.reset(true), Some(tones().rest));
        assert_eq!(pointer.tone(true), Some(tones().rest));
    }

    fn colors() -> Colors {
        use shellio_theme::{AppTheme, Appearance, Cell as ThemeCell, Contrast};
        AppTheme::for_cell(ThemeCell::new(Appearance::Dark, Contrast::Normal)).colors
    }

    #[test]
    fn ib_hover_lights_the_chrome_and_the_icon() {
        let c = colors();
        let off = ib(&c, false);
        assert_eq!(off.rest, Tone::new(None, Some(c.text_3)));
        assert_eq!(off.hover, Tone::new(Some(c.chrome_hi), Some(c.text)));
        assert_eq!(off.pressed, Tone::new(Some(c.chrome_press), Some(c.text)));
        let on = ib(&c, true);
        assert_eq!(on.rest, on.hover);
        assert_eq!(on.pressed, on.hover);
    }

    #[test]
    fn navigator_buttons_follow_their_rules() {
        let c = colors();
        let more = tree_more(&c, c.text_3);
        assert_eq!(more.hover, Tone::new(Some(c.chrome_press), Some(c.text)));
        let flat = flat_only(&c, c.text_3);
        assert_eq!(flat.hover, Tone::new(Some(c.hover), Some(c.text)));
        assert_eq!(tree_chev(&c).hover, Tone::new(Some(c.chrome_press), None));
        assert_eq!(tree_chev(&c).rest, Tone::default());
    }

    #[test]
    fn search_hover_changes_the_line_and_the_label() {
        let c = colors();
        let tones = search(&c);
        assert_eq!(tones.rest.line, Some(c.line));
        assert_eq!(tones.hover.line, Some(c.line_2));
        assert_eq!(tones.hover.ink, Some(c.text_2));
        assert_eq!(tones.hover.fill, Some(c.surface));
        assert_eq!(tones.pressed.fill, Some(c.chrome_press));
    }

    #[test]
    fn chosen_segment_keeps_its_fill_and_links_light_up() {
        let c = colors();
        assert_eq!(seg_i(&c, true).rest, seg_i(&c, true).hover);
        assert_eq!(
            seg_i(&c, false).hover,
            Tone::new(Some(c.chrome_hi), Some(c.text))
        );
        assert_eq!(lnk(&c).pressed.fill, Some(c.chrome_press));
        assert_eq!(toast_n(&c).hover, Tone::new(Some(c.hover), Some(c.text)));
        assert_eq!(ws_btn(&c).pressed.fill, Some(c.chrome_press));
    }
}
