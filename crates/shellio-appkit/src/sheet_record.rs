//! Тело sheet «Записать сочетание» (`recordKey` прототипа, `settings.js:195`): место записи `.pad`
//! с плашками клавиш записи или подсказкой, пояснение `p.row-s`, баннер ошибки `K.banner` и строка
//! малых кнопок `.btn.small` через пробел. Чистая часть — раскладка [`sheet_record_layout`] и ключи
//! частей, вид — [`SheetRecordView`] в содержимом тела sheet.
//!
//! Кнопки тела фокус клавиатуры не берут: ввод остаётся у плашки sheet, нажатия получает слой
//! захвата. Нажатие кнопки — [`SheetFormIntent::RowButton`] с id [`RECORD_ROW`] и номером кнопки.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSControl, NSFont, NSFontWeightRegular, NSTextAlignment, NSTextField, NSView};
use objc2_foundation::{NSRect, NSString};
use shellio_theme::AppTheme;

use crate::app::App;
use crate::banner::{Banner, BannerState, BannerTone, banner_keys};
use crate::button::{
    ButtonKind, ButtonPress, ButtonSize, PushButton, SMALL_BUTTON_HEIGHT, button_paint,
};
use crate::chrome_bar::Frame;
use crate::crumb_bar::{BarButton, dress_small, place_small, small_width};
use crate::inspect::{self, InspectNode};
use crate::key_badge::{KEY_SIZE, KeyBadge, KeyMark};
use crate::layer;
use crate::own::{Callback, Detach, bind_target};
use crate::panel_stub::lined_text;
use crate::sheet_form::SheetFormIntent;
use crate::status_line::key_badges;
use crate::style;
use crate::toggle::PartKey;

/// Id строки кнопок тела в [`SheetFormIntent::RowButton`].
pub const RECORD_ROW: &str = "record";
/// Поле места записи (`.pad { padding: 12px }`).
const PAD: f64 = 12.0;
/// Промежуток соседних плашек записи (`kbd + kbd { margin-left: 3px }`).
const KEYS_GAP: f64 = 3.0;
/// Промежуток малых кнопок: пробел между ними кеглем `t-body`, как между плашками строки `.pad`
/// раздела «Оформление» (замер паспорта `settings-appearance`).
const BUTTON_SPACE: f64 = 3.585_937_5;

/// Состав тела записи.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetRecord {
    /// Записанные аккорды по порядку записью keymap; пусто — подсказка `hint`.
    pub chords: Vec<String>,
    pub hint: String,
    /// Пояснение под местом записи.
    pub note: String,
    /// Баннер ошибки; `None` — ошибки нет.
    pub error: Option<BannerState>,
    /// Малые кнопки по порядку; нажатие — [`SheetFormIntent::RowButton`] с [`RECORD_ROW`] и
    /// номером кнопки с нуля.
    pub buttons: Vec<BarButton>,
}

/// Измеренные части тела записи.
#[derive(Clone, Debug, PartialEq)]
pub struct SheetRecordSpec {
    /// Высота строки места записи: строка подсказки, плашки встают по её середине.
    pub line: f64,
    /// Ширины плашек записи без округления до пикселя; пусто — подсказка.
    pub keys: Vec<f64>,
    /// Поле пояснения сверху и снизу: `margin: 1em 0` абзаца кеглем `t-cap`.
    pub note_margin: f64,
    /// Высота набора пояснения.
    pub note: f64,
    /// Высота баннера ошибки; `None` — баннера нет.
    pub banner: Option<f64>,
    /// Ширины малых кнопок.
    pub buttons: Vec<f64>,
}

/// Кадры частей тела записи в содержимом тела sheet, начало сверху слева.
#[derive(Clone, Debug, PartialEq)]
pub struct SheetRecordLayout {
    /// Место записи во всю ширину.
    pub pad: Frame,
    /// Подсказка, пока записи нет.
    pub hint: Option<Frame>,
    pub keys: Vec<Frame>,
    pub note: Frame,
    pub banner: Option<Frame>,
    pub buttons: Vec<Frame>,
    pub height: f64,
}

/// Край на сетке экрана с масштабом 2.
fn snap(at: f64) -> f64 {
    (at * 2.0).round() / 2.0
}

/// Раскладка тела записи шириной `width`: место записи с полем 12, в нём подсказка или плашки
/// через 3, которые переносятся на следующую строку у правого поля, края плашек — на сетке экрана
/// от точного хода ряда (ширины `kbd` прототипа дробные); пояснение с полем `1em`
/// сверху и снизу; баннер во всю ширину; малые кнопки строкой через пробел. Верхнего поля, которое
/// схлопывается за край содержимого, у тела нет.
#[must_use]
pub fn sheet_record_layout(width: f64, spec: &SheetRecordSpec) -> SheetRecordLayout {
    let width = width.max(0.0);
    let room = (width - 2.0 * PAD).max(0.0);
    let line = spec.line.max(KEY_SIZE);
    let mut x = PAD;
    let mut row = PAD;
    let keys = spec
        .keys
        .iter()
        .map(|&key| {
            if x > PAD && x + key > PAD + room {
                x = PAD;
                row += line;
            }
            let left = snap(x);
            let frame = Frame::new(
                left,
                row + (line - KEY_SIZE) / 2.0,
                snap(x + key) - left,
                KEY_SIZE,
            );
            x += key + KEYS_GAP;
            frame
        })
        .collect();
    let pad = Frame::new(0.0, 0.0, width, row + line + PAD);
    let hint = spec
        .keys
        .is_empty()
        .then(|| Frame::new(PAD, PAD, room, spec.line));
    let mut y = pad.height + spec.note_margin;
    let note = Frame::new(0.0, y, width, spec.note);
    y += spec.note + spec.note_margin;
    let banner = spec.banner.map(|height| {
        let frame = Frame::new(0.0, y, width, height);
        y += height;
        frame
    });
    let mut at = 0.0;
    let buttons: Vec<Frame> = spec
        .buttons
        .iter()
        .map(|&button| {
            let frame = Frame::new(at, y, button, SMALL_BUTTON_HEIGHT);
            at += button + BUTTON_SPACE;
            frame
        })
        .collect();
    if !buttons.is_empty() {
        y += SMALL_BUTTON_HEIGHT;
    }
    SheetRecordLayout {
        pad,
        hint,
        keys,
        note,
        banner,
        buttons,
        height: y,
    }
}

/// Ключ плашки `n` из `total` с основой `base` по правилу `K.kbd`: одна плашка — сама основа,
/// несколько — с номером.
fn badge_key(base: &str, n: usize, total: usize) -> String {
    if total > 1 {
        format!("{base}.key.{}", n + 1)
    } else {
        format!("{base}.key")
    }
}

/// Id баннера ошибки в содержимом тела `parent`, он же его ключ: баннер тела sheet.
pub(crate) fn record_banner(parent: &str) -> String {
    format!("{parent}.banner")
}

/// Узлы тела записи без баннера в порядке чтения: место записи `<parent>.record` (`SheetRecord`),
/// подсказка `.hint` или плашки `.key[.<n>]` по `K.kbd`, пояснение `.note`, кнопки
/// `.action.<n>` с подписью `.label` и плашками `.key[.<n>]`. Ключ узла — его id. Плашки клавиш
/// записи считаются по `badges` — подписям плашек всех аккордов, а не по аккордам. Родитель
/// подсказки и плашек — место записи, пояснения и кнопок — содержимое тела `parent`: у прототипа
/// место записи — только `div.pad`.
pub(crate) fn record_keys(parent: &str, badges: usize, buttons: &[usize]) -> Vec<PartKey> {
    let base = format!("{parent}.record");
    let key = |id: String, class: &'static str| PartKey {
        ck: Some(id.clone()),
        id,
        class,
    };
    let mut keys = vec![key(base.clone(), "SheetRecord")];
    if badges == 0 {
        keys.push(key(format!("{base}.hint"), "Label"));
    }
    keys.extend((0..badges).map(|n| key(badge_key(&base, n, badges), "KeyBadge")));
    keys.push(key(format!("{base}.note"), "SheetNote"));
    for (n, &marks) in buttons.iter().enumerate() {
        let id = format!("{base}.action.{}", n + 1);
        keys.push(key(id.clone(), "Button"));
        keys.push(key(format!("{id}.label"), "Label"));
        keys.extend((0..marks).map(|mark| key(badge_key(&id, mark, marks), "KeyBadge")));
    }
    keys
}

/// Ключи сверки тела записи `record` в содержимом тела `parent` в порядке чтения: части
/// [`record_keys`] и баннер ошибки, если он есть.
#[must_use]
pub fn sheet_record_keys(parent: &str, record: &SheetRecord) -> Vec<String> {
    let buttons: Vec<usize> = record
        .buttons
        .iter()
        .map(|button| key_badges(&button.keys).len())
        .collect();
    let keys = record_keys(parent, key_badges(&record.chords).len(), &buttons);
    let banner = record_banner(parent);
    let banner = record
        .error
        .iter()
        .flat_map(|state| banner_keys(&banner, Some(&banner), state));
    keys.into_iter()
        .chain(banner)
        .filter_map(|key| key.ck)
        .collect()
}

/// Тело записи на главном потоке в своём виде-хосте с перевёрнутой осью. Виды строятся один раз,
/// состав меняет [`SheetRecordView::set_record`]; плашки записи и кнопки пересобираются при смене
/// своего набора.
pub(crate) struct SheetRecordView {
    host: Retained<NSView>,
    targets: RefCell<Detach>,
    on_intent: Rc<Box<dyn Fn(SheetFormIntent)>>,
    /// Место записи: только кадр, части стоят в хосте.
    pad: Retained<NSView>,
    hint: Retained<NSTextField>,
    keys: RefCell<Vec<KeyBadge>>,
    note: Retained<NSTextField>,
    banner: Banner,
    buttons: RefCell<Vec<(Retained<PushButton>, Vec<KeyMark>)>>,
    record: RefCell<Option<SheetRecord>>,
    theme: Cell<AppTheme>,
}

impl SheetRecordView {
    /// `on_intent` получает нажатия кнопок на главном потоке изнутри AppKit и не должен синхронно
    /// трогать sheet.
    pub(crate) fn new(
        app: &App,
        host: Retained<NSView>,
        theme: &AppTheme,
        on_intent: &Rc<Box<dyn Fn(SheetFormIntent)>>,
    ) -> Self {
        let mtm = app.mtm();
        let pad = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        host.addSubview(&pad);
        let hint = NSTextField::labelWithString(&NSString::from_str(""), mtm);
        host.addSubview(&hint);
        let note = NSTextField::wrappingLabelWithString(&NSString::from_str(""), mtm);
        host.addSubview(&note);
        let banner = Banner::new(
            app,
            theme,
            BannerState {
                tone: BannerTone::Err,
                title: String::new(),
                text: None,
                actions: Vec::new(),
            },
            |_| {},
        );
        host.addSubview(banner.ns_view());
        banner.set_hidden(true);
        SheetRecordView {
            host,
            targets: RefCell::new(Detach::default()),
            on_intent: Rc::clone(on_intent),
            pad,
            hint,
            keys: RefCell::new(Vec::new()),
            note,
            banner,
            buttons: RefCell::new(Vec::new()),
            record: RefCell::new(None),
            theme: Cell::new(*theme),
        }
    }

    /// Новый состав.
    pub(crate) fn set_record(&self, record: &SheetRecord) {
        let previous = self.record.borrow().clone();
        if previous.as_ref() == Some(record) {
            return;
        }
        let mtm = MainThreadMarker::from(&*self.host);
        let badges = key_badges(&record.chords);
        {
            let mut keys = self.keys.borrow_mut();
            if keys.iter().map(KeyBadge::text).ne(badges.iter().cloned()) {
                for old in keys.drain(..) {
                    old.view().removeFromSuperview();
                }
                for text in &badges {
                    let badge = KeyBadge::new(mtm, text);
                    self.host.addSubview(badge.view());
                    keys.push(badge);
                }
            }
        }
        self.hint.setHidden(!badges.is_empty());
        match &record.error {
            Some(state) => {
                self.banner.set_state(state);
                self.banner.set_hidden(false);
            }
            None => self.banner.set_hidden(true),
        }
        if previous.as_ref().map(|old| &old.buttons) != Some(&record.buttons) {
            self.show_buttons(mtm, &record.buttons);
        }
        *self.record.borrow_mut() = Some(record.clone());
        self.apply_theme();
    }

    fn show_buttons(&self, mtm: MainThreadMarker, specs: &[BarButton]) {
        let mut buttons = self.buttons.borrow_mut();
        let mut targets = self.targets.borrow_mut();
        targets.run();
        for (button, _) in buttons.drain(..) {
            button.removeFromSuperview();
        }
        for (index, spec) in specs.iter().enumerate() {
            let button = PushButton::with_focus(mtm, &spec.title, false);
            self.host.addSubview(&button);
            let marks = dress_small(&button, spec);
            let callback = Callback::new(&self.on_intent, "SheetRecord.button");
            let control: &NSControl = &button;
            bind_target(
                &mut targets,
                mtm,
                control,
                Box::new(move || {
                    callback.call(|on_intent| {
                        on_intent(SheetFormIntent::RowButton {
                            row: RECORD_ROW.to_owned(),
                            button: index,
                        });
                    });
                }),
            );
            buttons.push((button, marks));
        }
    }

    pub(crate) fn set_theme(&self, theme: &AppTheme) {
        self.theme.set(*theme);
        self.banner.set_theme(theme);
        self.apply_theme();
    }

    fn spec(&self, width: f64) -> SheetRecordSpec {
        let theme = self.theme.get();
        let record = self.record.borrow();
        let error = record.as_ref().is_some_and(|record| record.error.is_some());
        SheetRecordSpec {
            line: theme.metrics.line_height.body,
            keys: self.keys.borrow().iter().map(KeyBadge::extent).collect(),
            note_margin: theme.metrics.font.caption,
            note: style::wrapped_height(&self.note, width + 2.0 * style::LABEL_INSET),
            banner: error.then(|| self.banner.height(width)),
            buttons: self
                .buttons
                .borrow()
                .iter()
                .map(|(button, marks)| {
                    small_width(ButtonKind::Plain, button.title_size().width, marks)
                })
                .collect(),
        }
    }

    /// Высота тела шириной `width`.
    pub(crate) fn height(&self, width: f64) -> f64 {
        sheet_record_layout(width, &self.spec(width)).height
    }

    /// Ставит части во всю ширину хоста.
    pub(crate) fn place(&self) {
        let width = self.host.frame().size.width;
        let frames = sheet_record_layout(width, &self.spec(width));
        self.pad.setFrame(frames.pad.rect());
        if let Some(hint) = frames.hint {
            self.hint
                .setFrame(style::label_field_rect(&self.host, hint));
        }
        for (badge, frame) in self.keys.borrow().iter().zip(&frames.keys) {
            badge.place_sized(frame.x, frame.y, frame.width);
        }
        self.note
            .setFrame(style::label_field_rect(&self.host, frames.note));
        if let Some(banner) = frames.banner {
            self.banner.ns_view().setFrame(banner.rect());
        }
        for ((button, marks), frame) in self.buttons.borrow().iter().zip(&frames.buttons) {
            button.setFrame(frame.rect());
            place_small(button, ButtonKind::Plain, button.title_size(), marks);
        }
    }

    fn apply_theme(&self) {
        let theme = self.theme.get();
        let colors = &theme.colors;
        let record = self.record.borrow();
        let Some(record) = record.as_ref() else {
            return;
        };
        // SAFETY: вес шрифта — неизменяемая константа AppKit.
        let regular = unsafe { NSFontWeightRegular };
        let texts = [
            (
                &self.hint,
                record.hint.as_str(),
                theme.metrics.font.body,
                theme.metrics.line_height.body,
                colors.text,
            ),
            (
                &self.note,
                record.note.as_str(),
                theme.metrics.font.caption,
                theme.metrics.line_height.caption,
                colors.text_3,
            ),
        ];
        for (field, text, size, line, color) in texts {
            let font = NSFont::systemFontOfSize_weight(size, regular);
            let ink = layer::ns_color(color);
            field.setFont(Some(&font));
            field.setTextColor(Some(&ink));
            field.setAttributedStringValue(&lined_text(
                text,
                &font,
                &ink,
                line,
                NSTextAlignment::Natural,
            ));
        }
        for badge in self.keys.borrow().iter() {
            badge.apply_theme(colors);
        }
        // Кнопки стоят на плашке sheet: фон их поверхности — `surface`, как у кнопок формы.
        let paint = button_paint(
            ButtonKind::Plain,
            ButtonPress::Rest,
            true,
            colors.surface,
            colors,
        );
        for (button, marks) in self.buttons.borrow().iter() {
            button.apply_sized(&paint, &theme, ButtonSize::Small);
            button.track_pointer_sized(
                ButtonKind::Plain,
                ButtonSize::Small,
                colors.surface,
                &theme,
            );
            for mark in marks {
                mark.apply_theme(
                    colors,
                    paint.text,
                    theme.metrics.font.small,
                    theme.metrics.line_height.body,
                );
            }
        }
    }

    /// Узлы тела для `ui.inspect` внутри содержимого тела `parent` по [`record_keys`], баннер
    /// ошибки — между пояснением и кнопками.
    pub(crate) fn inspect(&self, parent: &str) -> Vec<InspectNode> {
        let record = self.record.borrow();
        let Some(record) = record.as_ref() else {
            return Vec::new();
        };
        let keys = self.keys.borrow();
        let buttons = self.buttons.borrow();
        let marks: Vec<usize> = buttons.iter().map(|(_, marks)| marks.len()).collect();
        let mut parts = record_keys(parent, keys.len(), &marks).into_iter();
        let mut nodes = Vec::new();
        let base = format!("{parent}.record");
        let mut push = |build: &dyn Fn(&PartKey) -> InspectNode| {
            if let Some(part) = parts.next() {
                let node = build(&part);
                nodes.push(part.keyed(node));
            }
        };
        push(&|part| inspect::node(&part.id, part.class, Some(parent), &self.pad, None, None));
        if keys.is_empty() {
            push(&|part| inspect::typeset_node(&part.id, part.class, &base, &self.hint));
        }
        for badge in keys.iter() {
            push(&|part| badge.node(&part.id, &base));
        }
        push(&|part| inspect::typeset_node(&part.id, part.class, parent, &self.note));
        let mut tail = Vec::new();
        for (index, (button, button_marks)) in buttons.iter().enumerate() {
            let id = format!("{base}.action.{}", index + 1);
            push(&|part| {
                inspect::node(
                    &part.id,
                    part.class,
                    Some(parent),
                    button,
                    Some(button.isEnabled()),
                    None,
                )
            });
            push(&|part| inspect::typeset_node(&part.id, part.class, &id, button.label()));
            for mark in button_marks {
                push(&|part| mark.node(&part.id, &id));
            }
        }
        if record.error.is_some() {
            let banner = record_banner(parent);
            tail = self
                .banner
                .inspect_keyed(&banner, Some(parent), Some(&banner));
        }
        // Баннер в порядке чтения стоит между пояснением и кнопками.
        let at = nodes
            .iter()
            .position(|node| node.id == format!("{base}.note"))
            .map_or(nodes.len(), |at| at + 1);
        nodes.splice(at..at, tail);
        nodes
    }
}

impl Drop for SheetRecordView {
    fn drop(&mut self) {
        self.targets.borrow_mut().run();
    }
}

#[cfg(test)]
mod tests {
    use shellio_theme::{Appearance, Cell as ThemeCell, Contrast};

    use super::*;

    fn spec(keys: &[f64], banner: Option<f64>) -> SheetRecordSpec {
        SheetRecordSpec {
            line: 18.0,
            keys: keys.to_vec(),
            note_margin: 11.0,
            note: 28.0,
            banner,
            buttons: vec![121.0, 112.0],
        }
    }

    /// Пустая запись в 442: подсказка в поле 12 места высотой 42, пояснение с полями 11, кнопки
    /// строкой через пробел у левого края.
    #[test]
    fn empty_record_shows_the_hint_and_the_buttons() {
        let frames = sheet_record_layout(442.0, &spec(&[], None));
        assert_eq!(frames.pad, Frame::new(0.0, 0.0, 442.0, 42.0));
        assert_eq!(frames.hint, Some(Frame::new(12.0, 12.0, 418.0, 18.0)));
        assert!(frames.keys.is_empty());
        assert_eq!(frames.note, Frame::new(0.0, 53.0, 442.0, 28.0));
        assert_eq!(frames.banner, None);
        assert_eq!(
            frames.buttons,
            [
                Frame::new(0.0, 92.0, 121.0, 22.0),
                Frame::new(124.585_937_5, 92.0, 112.0, 22.0)
            ]
        );
        assert_eq!(frames.height, 114.0);
    }

    /// Два аккорда `Ctrl-w h`: три плашки через 3 по середине строки вместо подсказки; баннер
    /// ошибки во всю ширину между пояснением и кнопками.
    #[test]
    fn keys_replace_the_hint_and_the_banner_precedes_the_buttons() {
        let frames = sheet_record_layout(442.0, &spec(&[29.0, 17.0, 17.0], Some(51.0)));
        assert_eq!(frames.hint, None);
        assert_eq!(
            frames.keys,
            [
                Frame::new(12.0, 12.5, 29.0, 17.0),
                Frame::new(44.0, 12.5, 17.0, 17.0),
                Frame::new(64.0, 12.5, 17.0, 17.0),
            ]
        );
        assert_eq!(frames.pad.height, 42.0);
        assert_eq!(frames.banner, Some(Frame::new(0.0, 92.0, 442.0, 51.0)));
        assert_eq!(frames.buttons[0].y, 143.0);
        assert_eq!(frames.height, 165.0);
    }

    /// Плашки, которые не помещаются до правого поля, переносятся на следующую строку места
    /// записи, и место растёт на строку.
    #[test]
    fn keys_wrap_at_the_right_padding() {
        let frames = sheet_record_layout(100.0, &spec(&[40.0, 40.0], None));
        assert_eq!(frames.keys[0], Frame::new(12.0, 12.5, 40.0, 17.0));
        assert_eq!(frames.keys[1], Frame::new(12.0, 30.5, 40.0, 17.0));
        assert_eq!(frames.pad.height, 12.0 + 36.0 + 12.0);
        let one = sheet_record_layout(100.0, &spec(&[90.0], None));
        assert_eq!(
            one.keys[0].x, 12.0,
            "первая плашка остаётся на строке и шире места"
        );
        assert_eq!(one.pad.height, 42.0);
    }

    /// Десять плашек `Ctrl ⌥Z…` с дробными ширинами `kbd` (35,2 и 22,6): края на сетке экрана,
    /// каждый не дальше четверти точки от точного хода ряда прототипа — округление ширин к концу
    /// ряда не копится.
    #[test]
    fn plate_edges_snap_without_drift() {
        let widths: Vec<f64> = (0..10)
            .map(|n| if n % 2 == 0 { 35.2 } else { 22.6 })
            .collect();
        let frames = sheet_record_layout(442.0, &spec(&widths, None));
        let mut exact = PAD;
        for (frame, width) in frames.keys.iter().zip(&widths) {
            assert_eq!(frame.y, 12.5);
            assert_eq!(frame.x * 2.0, (frame.x * 2.0).round(), "{frame:?}");
            assert_eq!(frame.width * 2.0, (frame.width * 2.0).round(), "{frame:?}");
            assert!((frame.x - exact).abs() <= 0.25, "{frame:?} от {exact}");
            assert!(
                (frame.x + frame.width - (exact + width)).abs() <= 0.25,
                "{frame:?} до {}",
                exact + width
            );
            exact += width + KEYS_GAP;
        }
        assert_eq!(frames.pad.height, 42.0, "ряд в одну строку");
    }

    /// В обеих темах и при повышенном контрасте строки тела берутся из метрик темы, а у баннера
    /// ошибки — заливка и значок тона ошибки ячейки.
    #[test]
    fn layout_follows_the_theme_of_each_cell() {
        for appearance in [Appearance::Light, Appearance::Dark] {
            for contrast in [Contrast::Normal, Contrast::Increased] {
                let theme = AppTheme::for_cell(ThemeCell::new(appearance, contrast));
                let spec = SheetRecordSpec {
                    line: theme.metrics.line_height.body,
                    keys: Vec::new(),
                    note_margin: theme.metrics.font.caption,
                    note: theme.metrics.line_height.caption,
                    banner: None,
                    buttons: Vec::new(),
                };
                let frames = sheet_record_layout(444.0, &spec);
                let line = theme.metrics.line_height.body.max(KEY_SIZE);
                assert_eq!(frames.pad.height, 2.0 * PAD + line, "{appearance:?}");
                assert_eq!(
                    frames.note.y,
                    frames.pad.height + theme.metrics.font.caption
                );
                assert_eq!(
                    frames.height,
                    frames.note.y + frames.note.height + theme.metrics.font.caption
                );
                let tone = BannerTone::Err;
                assert_eq!(tone.fill(&theme.colors), theme.colors.status_error_tint);
                assert_eq!(tone.ink(&theme.colors), theme.colors.status_error);
            }
        }
    }

    /// Узлы чтения: место записи, подсказка без плашек, плашки по `K.kbd`, пояснение, кнопки с
    /// подписью и плашками; ключ узла — его id.
    #[test]
    fn keys_follow_the_parts() {
        let parent = "sheet.body.content";
        let ids = |keys: Vec<PartKey>| -> Vec<(String, &'static str)> {
            keys.into_iter()
                .map(|key| {
                    assert_eq!(key.ck.as_deref(), Some(key.id.as_str()));
                    (key.id, key.class)
                })
                .collect()
        };
        let owned = |pairs: &[(&str, &'static str)]| -> Vec<(String, &'static str)> {
            pairs
                .iter()
                .map(|(id, class)| ((*id).to_owned(), *class))
                .collect()
        };
        assert_eq!(
            ids(record_keys(parent, 0, &[2, 0])),
            owned(&[
                ("sheet.body.content.record", "SheetRecord"),
                ("sheet.body.content.record.hint", "Label"),
                ("sheet.body.content.record.note", "SheetNote"),
                ("sheet.body.content.record.action.1", "Button"),
                ("sheet.body.content.record.action.1.label", "Label"),
                ("sheet.body.content.record.action.1.key.1", "KeyBadge"),
                ("sheet.body.content.record.action.1.key.2", "KeyBadge"),
                ("sheet.body.content.record.action.2", "Button"),
                ("sheet.body.content.record.action.2.label", "Label"),
            ])
        );
        assert_eq!(
            ids(record_keys(parent, 1, &[1])),
            owned(&[
                ("sheet.body.content.record", "SheetRecord"),
                ("sheet.body.content.record.key", "KeyBadge"),
                ("sheet.body.content.record.note", "SheetNote"),
                ("sheet.body.content.record.action.1", "Button"),
                ("sheet.body.content.record.action.1.label", "Label"),
                ("sheet.body.content.record.action.1.key", "KeyBadge"),
            ])
        );
        let three = ids(record_keys(parent, 3, &[]));
        assert_eq!(
            three[1..4]
                .iter()
                .map(|(id, _)| id.as_str())
                .collect::<Vec<_>>(),
            [
                "sheet.body.content.record.key.1",
                "sheet.body.content.record.key.2",
                "sheet.body.content.record.key.3",
            ]
        );
        assert_eq!(record_banner(parent), "sheet.body.content.banner");
    }
}
