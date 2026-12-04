//! Подпись в теле панели: заголовок `.sec` прототипа (`K.sec`, `app.css:221`) — высота 30, поле 12,
//! кегль `t-cap` весом 600 прописными с разрядкой 0,06 em цветом `text-3`; заметка `.row-s` в поле
//! `.pad` (`app.css:214`, `:237`) — кегль `t-cap` цветом `text-3`, поле 12 со всех сторон. Подпись в
//! одну строку, длинная обрезается. Кадр задаёт владелец через [`Caption::place`], высоту даёт
//! [`caption_height`].

use std::cell::{Cell, RefCell};

use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAccessibility, NSFont, NSFontWeightRegular, NSFontWeightSemibold, NSTextField, NSView,
};
use objc2_foundation::{NSRect, NSString};
use shellio_theme::AppTheme;

use crate::app::App;
use crate::chrome_bar::Frame;
use crate::crumb_bar::single;
use crate::inspect::{self, InspectNode};
use crate::layer::{self, without_actions};
use crate::overview::{SECTION_HEIGHT, SECTION_KERN, SECTION_PAD};
use crate::popover_rows::{put_in, typeset};
use crate::sheet_rows::lines;
use crate::style;
use crate::surface::Surface;
use crate::toggle::PartKey;

/// Поле заметки `.pad` со всех сторон.
pub const NOTE_PAD: f64 = 12.0;

/// Вид подписи.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CaptionKind {
    /// Заголовок `.sec`.
    Section,
    /// Заметка `.row-s` в поле `.pad`.
    Note,
}

/// Высота подписи вида `kind` при межстрочном интервале подписи `caption_line` (`--lh-cap`).
#[must_use]
pub fn caption_height(kind: CaptionKind, caption_line: f64) -> f64 {
    match kind {
        CaptionKind::Section => SECTION_HEIGHT,
        CaptionKind::Note => 2.0 * NOTE_PAD + caption_line,
    }
}

/// Поле подписи слева и справа.
fn caption_pad(kind: CaptionKind) -> f64 {
    match kind {
        CaptionKind::Section => SECTION_PAD,
        CaptionKind::Note => NOTE_PAD,
    }
}

/// Узлы подписи: место `Section` или `Note` без ключа и текст `Label` — у заголовка `<id>.title` с
/// ключом `<ck>.title` (`.sec-t`), у заметки `<id>.text` с ключом `<ck>`.
pub(crate) fn caption_keys(id: &str, ck: Option<&str>, kind: CaptionKind) -> Vec<PartKey> {
    let (class, part, key) = match kind {
        CaptionKind::Section => ("Section", "title", ck.map(|ck| format!("{ck}.title"))),
        CaptionKind::Note => ("Note", "text", ck.map(str::to_owned)),
    };
    vec![
        PartKey {
            id: id.to_owned(),
            class,
            ck: None,
        },
        PartKey {
            id: format!("{id}.{part}"),
            class: "Label",
            ck: key,
        },
    ]
}

/// Подпись на главном потоке. Владелец держит одну на место и меняет её текст.
pub struct Caption {
    view: Retained<NSView>,
    field: Retained<NSTextField>,
    kind: CaptionKind,
    text: RefCell<String>,
    theme: Cell<AppTheme>,
    frame: Cell<Frame>,
}

impl Caption {
    #[must_use]
    pub fn new(app: &App, theme: &AppTheme, kind: CaptionKind, text: &str) -> Caption {
        let mtm = app.mtm();
        let view = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        let field = single(mtm);
        field.setAccessibilityElement(true);
        view.addSubview(&field);
        let caption = Caption {
            view,
            field,
            kind,
            text: RefCell::new(String::new()),
            theme: Cell::new(*theme),
            frame: Cell::new(Frame::new(0.0, 0.0, 0.0, 0.0)),
        };
        caption.set_text(text);
        caption
    }

    pub(crate) fn ns_view(&self) -> &NSView {
        &self.view
    }

    #[must_use]
    pub fn kind(&self) -> CaptionKind {
        self.kind
    }

    #[must_use]
    pub fn text(&self) -> String {
        self.text.borrow().clone()
    }

    /// Высота подписи по теме.
    #[must_use]
    pub fn height(&self) -> f64 {
        caption_height(self.kind, lines(&self.theme.get()).caption)
    }

    pub fn set_text(&self, text: &str) {
        text.clone_into(&mut self.text.borrow_mut());
        self.field
            .setAccessibilityLabel(Some(&NSString::from_str(text)));
        self.paint();
    }

    pub fn set_theme(&self, theme: &AppTheme) {
        if self.theme.get() == *theme {
            return;
        }
        self.theme.set(*theme);
        self.paint();
    }

    /// Прячет или показывает подпись без неявных анимаций.
    pub fn set_hidden(&self, hidden: bool) {
        if self.view.isHidden() != hidden {
            without_actions(|| self.view.setHidden(hidden));
        }
    }

    /// Ставит подпись в подложку `surface` кадром `frame`; текст встаёт по середине высоты.
    pub fn place(&self, surface: &Surface, frame: Frame) {
        surface.place(self, frame);
        self.frame.set(frame);
        self.layout();
    }

    /// Узлы `ui.inspect` по [`caption_keys`].
    #[must_use]
    pub fn inspect_keyed(
        &self,
        id: &str,
        parent: Option<&str>,
        ck: Option<&str>,
    ) -> Vec<InspectNode> {
        let keys = caption_keys(id, ck, self.kind);
        let (place, text) = (&keys[0], &keys[1]);
        let mut label = inspect::typeset_node(&text.id, text.class, id, &self.field);
        label.facts.label = Some(self.text.borrow().clone());
        vec![
            place.keyed(inspect::node(
                &place.id,
                place.class,
                parent,
                &self.view,
                None,
                None,
            )),
            text.keyed(label),
        ]
    }

    fn paint(&self) {
        let theme = self.theme.get();
        let sizes = &theme.metrics.font;
        // SAFETY: веса шрифта — неизменяемые константы AppKit.
        let (regular, semibold) = unsafe { (NSFontWeightRegular, NSFontWeightSemibold) };
        let (weight, kern, shown) = match self.kind {
            CaptionKind::Section => (
                semibold,
                SECTION_KERN * sizes.caption,
                self.text.borrow().to_uppercase(),
            ),
            CaptionKind::Note => (regular, 0.0, self.text.borrow().clone()),
        };
        let font = NSFont::systemFontOfSize_weight(sizes.caption, weight);
        let color = layer::ns_color(theme.colors.text_3);
        self.field.setFont(Some(&font));
        self.field.setTextColor(Some(&color));
        self.field
            .setAttributedStringValue(&style::typeset_text(&shown, &font, &color, kern));
        self.layout();
    }

    fn layout(&self) {
        let frame = self.frame.get();
        let pad = caption_pad(self.kind);
        let room = (frame.width - 2.0 * pad).max(0.0);
        let slot = Frame::new(pad, 0.0, typeset(&self.field).min(room), frame.height);
        without_actions(|| put_in(&self.field, &self.view, slot, frame.height));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn section_is_the_prototype_sec_and_note_wraps_one_caption_line_in_the_pad() {
        assert_eq!(caption_height(CaptionKind::Section, 14.0), 30.0);
        assert_eq!(caption_height(CaptionKind::Note, 14.0), 38.0);
        assert_eq!(caption_pad(CaptionKind::Section), 12.0);
        assert_eq!(caption_pad(CaptionKind::Note), 12.0);
    }

    #[test]
    fn section_keys_its_title_and_note_keys_its_text() {
        let section = caption_keys("p.body.preview", Some("b.section.1"), CaptionKind::Section);
        assert_eq!(
            section,
            [
                PartKey {
                    id: "p.body.preview".to_owned(),
                    class: "Section",
                    ck: None,
                },
                PartKey {
                    id: "p.body.preview.title".to_owned(),
                    class: "Label",
                    ck: Some("b.section.1.title".to_owned()),
                },
            ]
        );
        let note = caption_keys("p.body.note", Some("b.note.1"), CaptionKind::Note);
        assert_eq!(note[0].ck, None);
        assert_eq!(note[1].id, "p.body.note.text");
        assert_eq!(note[1].ck.as_deref(), Some("b.note.1"));
        let bare = caption_keys("p.body.note", None, CaptionKind::Note);
        assert!(bare.iter().all(|key| key.ck.is_none()));
    }
}
