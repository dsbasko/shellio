//! Чистая модель клавиатуры (ADR-0010, «Уточнено в P1.6 (планирование)»): аккорды по физической
//! клавише, последовательности, контексты и их порядок, привязки по умолчанию, разбор
//! `keymap.toml`, автомат аккорда выхода, история переходов и чистые модели наложений: выдача
//! палитры, продолжения which-key, метки `f` и командная строка `:`, а также чистая часть
//! редактора клавиш: слоты цели, проверки записи, конфликты и правка `keymap.toml` с сохранением
//! формата, сеанс записи сочетания.
//!
//! Имена действий здесь строки: их проверяет приложение по реестру плагинов и командам хоста.

#![forbid(unsafe_code)]

mod chord;
mod cmdline;
mod defaults;
mod edit;
mod editor;
mod exit_chord;
mod fuzzy;
mod hints;
mod jump_list;
mod keymap;
mod palette;
mod record;
mod sequence;
mod toml;
mod which_key;

pub use chord::{Chord, ChordError, KeyCode, Mods};
pub use cmdline::{
    Cmdline, CmdlineCommand, GO_SHOWN, Go, GoCandidate, Theme, go as resolve_go,
    go_ambiguous_message, go_missing_message, parse as parse_cmdline, resolve as resolve_cmdline,
    unknown_message,
};
pub use defaults::{DefaultsError, KeyDefault, LIST_KEYS, PanelKeys, reserved};
pub use edit::{Change, Edit, EditError, Effects, Replace, Write, edit};
pub use editor::{
    Conflict, EXIT_ACTION, Editable, Editor, Recording, Refusal, SLOTS, SYSTEM_CHORDS, Slot,
    Target, context_title,
};
pub use exit_chord::{Cancel, ExitChord, KeyDown};
pub use hints::{HINT_ALPHABET, HintLabels, HintStep, MAX_HINT_TARGETS, hint_labels};
pub use jump_list::{JUMP_DEPTH, JumpList};
pub use keymap::{Binding, Context, Diagnostic, DiagnosticKind, Keymap, Lookup, Mode, Source};
pub use palette::{
    Args, Axis, COMMANDS as PALETTE_COMMANDS, Candidate, Category, Group, PALETTE_LIMIT,
    PANELS as PALETTE_PANELS, Palette, PaletteRow, PaletteSource, PaletteView, Section, ViewGroup,
};
pub use record::{RecordKey, RecordSession, RecordStep};
pub use sequence::{MAX_SEQUENCE, Match, Overlap, Sequence, SequenceError, SequenceTree};
pub use toml::{ActionCheck, ActionError};
pub use which_key::{
    WHICH_KEY_LONG, WHICH_KEY_SHORT, WhichItem, WhichKey, group_title, which_key, which_key_delay,
};
