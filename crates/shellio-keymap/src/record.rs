//! Сеанс записи сочетания (ADR-0010, «Уточнено в P1.8 (планирование): редактор клавиш», правило
//! «Сеанс записи»): аккорды по физической клавише, `Backspace`, `Ctrl-Enter`, очистка, сохранение
//! с проверками записи и текст ошибки, который показывает sheet «Записать сочетание».
//!
//! Проверки идут только при сохранении: пятый аккорд в запись попадает и даёт отказ на `Enter`.

use crate::chord::{Chord, KeyCode, Mods};
use crate::editor::{Editor, Recording, Target};

const ENTER: KeyCode = KeyCode(0x24);
const ESCAPE: KeyCode = KeyCode(0x35);
const BACKSPACE: KeyCode = KeyCode(0x33);

const CTRL: Mods = Mods {
    ctrl: true,
    ..Mods::NONE
};

/// Что делает нажатие в открытом сеансе записи. Сравнивается весь аккорд: `Cmd-Backspace` и
/// `Shift-Enter` записываются, как в прототипе.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordKey {
    /// Аккорд добавляется в запись.
    Add(Chord),
    /// `Ctrl-Enter`: в запись добавляется `Enter`.
    AddEnter,
    /// `Backspace`: убирается последний аккорд.
    Backspace,
    /// `Enter`: запись сохраняется.
    Save,
    /// `Esc`: sheet закрывается без изменения.
    Cancel,
    /// Автоповтор или нажатие при составлении текста в IME: в запись не попадает.
    Ignore,
}

impl RecordKey {
    /// Нажатие `chord`; `repeat` — автоповтор, `composing` — первый ответчик составляет текст.
    pub fn of(chord: Chord, repeat: bool, composing: bool) -> Self {
        if repeat || composing {
            return Self::Ignore;
        }
        match (chord.key, chord.mods) {
            (ESCAPE, Mods::NONE) => Self::Cancel,
            (ENTER, Mods::NONE) => Self::Save,
            (ENTER, CTRL) => Self::AddEnter,
            (BACKSPACE, Mods::NONE) => Self::Backspace,
            _ => Self::Add(chord),
        }
    }
}

/// Исход нажатия для владельца sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordStep {
    /// Запись или ошибка изменились: sheet перерисовывается.
    Changed,
    /// Нажатие ничего не изменило.
    Unchanged,
    /// Владелец сохраняет запись: [`RecordSession::save`].
    Save,
    /// Владелец закрывает sheet без изменения.
    Cancel,
}

/// Открытый сеанс записи одной цели.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordSession {
    target: Target,
    chords: Vec<Chord>,
    error: Option<String>,
}

impl RecordSession {
    pub fn new(target: Target) -> Self {
        Self {
            target,
            chords: Vec::new(),
            error: None,
        }
    }

    pub fn target(&self) -> &Target {
        &self.target
    }

    /// Записанные аккорды по порядку; их может быть больше четырёх.
    pub fn chords(&self) -> &[Chord] {
        &self.chords
    }

    /// Текст баннера «Сочетание не записано».
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Нажатие в открытом сеансе. Любая правка записи снимает ошибку.
    pub fn press(&mut self, key: RecordKey) -> RecordStep {
        match key {
            RecordKey::Add(chord) => self.push(chord),
            RecordKey::AddEnter => self.push(Chord::new(ENTER, Mods::NONE)),
            RecordKey::Backspace => self.pop(),
            RecordKey::Save => return RecordStep::Save,
            RecordKey::Cancel => return RecordStep::Cancel,
            RecordKey::Ignore => return RecordStep::Unchanged,
        }
        RecordStep::Changed
    }

    pub fn push(&mut self, chord: Chord) {
        self.chords.push(chord);
        self.error = None;
    }

    /// Убрать последний аккорд; в пустой записи снимает только ошибку.
    pub fn pop(&mut self) {
        self.chords.pop();
        self.error = None;
    }

    /// «Очистить запись».
    pub fn clear(&mut self) {
        self.chords.clear();
        self.error = None;
    }

    /// Сохранение: проверки записи в общем порядке по действующей таблице. Отказ остаётся
    /// ошибкой сеанса, запись не меняется.
    pub fn save(&mut self, editor: &Editor<'_>) -> Result<Recording, String> {
        editor
            .record(&self.target, &self.chords)
            .map_err(|refusal| {
                let message = refusal.message();
                self.error = Some(message.clone());
                message
            })
    }

    /// Отказ, пришедший позже проверок: нечитаемый файл, ошибка записи, правка не удалась.
    pub fn fail(&mut self, message: impl Into<String>) {
        self.error = Some(message.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::{Context, Keymap};

    fn chord(name: &str) -> Chord {
        Chord::parse(name).unwrap()
    }

    fn key(name: &str) -> RecordKey {
        RecordKey::of(chord(name), false, false)
    }

    fn names(session: &RecordSession) -> Vec<String> {
        session.chords().iter().map(ToString::to_string).collect()
    }

    fn session() -> RecordSession {
        RecordSession::new(Target::new("palette.open", None))
    }

    #[test]
    fn keys_classify_by_the_whole_chord() {
        assert_eq!(key("Esc"), RecordKey::Cancel);
        assert_eq!(key("Enter"), RecordKey::Save);
        assert_eq!(key("Ctrl-Enter"), RecordKey::AddEnter);
        assert_eq!(key("Backspace"), RecordKey::Backspace);
        for name in [
            "Cmd-Backspace",
            "Shift-Enter",
            "Cmd-Enter",
            "Ctrl-Esc",
            "Cmd-q",
            "Space",
        ] {
            assert_eq!(key(name), RecordKey::Add(chord(name)), "{name}");
        }
    }

    #[test]
    fn autorepeat_and_composition_never_reach_the_record() {
        let mut session = session();
        for (repeat, composing) in [(true, false), (false, true), (true, true)] {
            for name in ["j", "Enter", "Esc", "Backspace", "Ctrl-Enter"] {
                let key = RecordKey::of(chord(name), repeat, composing);
                assert_eq!(key, RecordKey::Ignore, "{name}");
                assert_eq!(session.press(key), RecordStep::Unchanged);
            }
        }
        assert!(session.chords().is_empty());
    }

    #[test]
    fn chords_add_backspace_removes_and_ctrl_enter_adds_enter() {
        let mut session = session();
        assert_eq!(session.press(key("Space")), RecordStep::Changed);
        assert_eq!(session.press(key("g")), RecordStep::Changed);
        assert_eq!(session.press(key("Ctrl-Enter")), RecordStep::Changed);
        assert_eq!(names(&session), ["Space", "g", "Enter"]);
        assert_eq!(session.press(key("Backspace")), RecordStep::Changed);
        assert_eq!(names(&session), ["Space", "g"]);
        session.clear();
        assert!(session.chords().is_empty());
        // `Backspace` в пустой записи ничего не ломает.
        assert_eq!(session.press(key("Backspace")), RecordStep::Changed);
        assert!(session.chords().is_empty());
    }

    #[test]
    fn enter_and_esc_go_to_the_owner_and_leave_the_record() {
        let mut session = session();
        session.press(key("Cmd-g"));
        assert_eq!(session.press(key("Enter")), RecordStep::Save);
        assert_eq!(session.press(key("Esc")), RecordStep::Cancel);
        assert_eq!(names(&session), ["Cmd-g"]);
    }

    #[test]
    fn save_checks_the_record_and_keeps_the_refusal_until_the_next_edit() {
        let keymap = Keymap::defaults(&[]).unwrap();
        let editable = |_: &str, _: Option<&serde_json::Value>| true;
        let editor = Editor::new(&keymap, &editable).unwrap();
        let mut session = session();

        assert_eq!(
            session.save(&editor).unwrap_err(),
            "Нажмите сочетание или последовательность клавиш."
        );
        assert_eq!(
            session.error(),
            Some("Нажмите сочетание или последовательность клавиш.")
        );
        session.press(key("Cmd-y"));
        assert_eq!(session.error(), None);

        // Пятый аккорд попадает в запись и даёт отказ только при сохранении.
        for name in ["Cmd-y", "x", "y", "z"] {
            session.press(key(name));
        }
        assert_eq!(session.chords().len(), 5);
        assert_eq!(session.error(), None);
        assert_eq!(
            session.save(&editor).unwrap_err(),
            "Последовательность длиннее четырёх клавиш. Сократите её."
        );
        assert_eq!(session.chords().len(), 5);
        session.press(key("Backspace"));
        assert_eq!(session.error(), None);

        session.clear();
        session.press(key("Cmd-y"));
        let recording = session.save(&editor).unwrap();
        assert_eq!(recording.context, Context::Global);
        assert_eq!(recording.sequence.chords(), [chord("Cmd-y")]);
        assert_eq!(session.error(), None);
    }

    #[test]
    fn a_late_refusal_shows_in_the_same_session() {
        let mut session = session();
        session.press(key("Cmd-y"));
        session.fail("keymap.toml не читается.");
        assert_eq!(session.error(), Some("keymap.toml не читается."));
        assert_eq!(names(&session), ["Cmd-y"]);
        session.press(key("Ctrl-Enter"));
        assert_eq!(session.error(), None);
    }
}
