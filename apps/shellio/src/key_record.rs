//! Оконная модель записи сочетания (ADR-0010 и ADR-0007, «Уточнено в P1.8 (планирование): редактор
//! клавиш», правила плана «Сеанс записи» и «Поверхности записи — оконные»): sheet «Записать
//! сочетание» со слоем захвата, сеанс записи, запись службой keymap и sheet «Конфликт клавиш».
//!
//! Модель без интерфейса: службу она не зовёт и вид не строит. Каждый переход возвращает окну
//! эффекты [`Effect`]: какой sheet показать, когда закрыть, какое изменение отдать службе и кому
//! отдать сообщение «Сохранено». Исход службы возвращается [`Recorder::resolve`] с номером запроса:
//! исход чужого или закрытого сеанса sheet не меняет. Начатая запись живёт по своим правилам:
//! закрытие sheet, окна или панели её не отменяет.

use shellio_control::{KeymapSheetView, SheetOwnerView};
use shellio_core::PanelId;
use shellio_keymap::{Editor, Effects, RecordKey, RecordSession, RecordStep, Replace, Target};

use crate::bodies::SheetBody;
use crate::keymap_service::{KeymapChange, KeymapEditError, Written, effects_view};

/// Ключ сверки плашки sheet записи.
pub const CK: &str = "sheet";
/// Значок шапки sheet записи и конфликта.
pub const ICON: &str = "keys";
/// Заголовок и ширина sheet «Записать сочетание» (`recordKey` прототипа); пояснение под
/// заголовком — название цели.
pub const RECORD_TITLE: &str = "Записать сочетание";
pub const RECORD_WIDTH: f64 = 480.0;
/// Подсказка места записи, пока аккордов нет.
pub const RECORD_HINT: &str = "Нажмите клавиши по порядку.";
/// Пояснение под местом записи.
pub const RECORD_NOTE: &str = "Enter сохраняет запись, Backspace удаляет последнюю клавишу. Ctrl-Enter добавляет Enter в последовательность.";
/// Заголовок баннера ошибки записи; текст баннера — ошибка сеанса.
pub const RECORD_ERROR: &str = "Сочетание не записано";

/// Заголовок и ширина sheet «Конфликт клавиш» (`settings.js:183` прототипа).
pub const CONFLICT_TITLE: &str = "Конфликт клавиш";
pub const CONFLICT_WIDTH: f64 = 480.0;
/// Заголовок раздела с изменяемой командой.
pub const CONFLICT_CHANGED: &str = "Изменяемая команда";
/// Заголовок раздела с привязками, которые снимает замена.
pub const CONFLICT_REMOVED: &str = "Будут сняты пересекающиеся привязки";

/// Пояснение под заголовком sheet конфликта.
pub fn conflict_sub(sequence: &str) -> String {
    format!("Последовательность {sequence} пересекается с существующими привязками.")
}

/// Малая кнопка тела sheet записи по порядку слева направо.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordButton {
    /// «Добавить Enter» — [`Recorder::add_enter`].
    AddEnter,
    /// «Очистить запись» — [`Recorder::clear`].
    Clear,
}

impl RecordButton {
    pub const ALL: [RecordButton; 2] = [RecordButton::AddEnter, RecordButton::Clear];

    /// Кнопка по номеру слева направо.
    pub fn at(index: usize) -> Option<RecordButton> {
        Self::ALL.get(index).copied()
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::AddEnter => "Добавить Enter",
            Self::Clear => "Очистить запись",
        }
    }

    /// Клавиша кнопки записью keymap.
    pub const fn key(self) -> Option<&'static str> {
        match self {
            Self::AddEnter => Some("Ctrl-Enter"),
            Self::Clear => None,
        }
    }
}

/// Кнопка подвала sheet записи по порядку.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordAction {
    /// «Отменить», `Esc` — [`Recorder::cancel`].
    Cancel,
    /// «Сохранить», `Enter`, главная — [`Recorder::save`].
    Save,
}

impl RecordAction {
    pub const ALL: [RecordAction; 2] = [RecordAction::Cancel, RecordAction::Save];

    /// Действие по номеру кнопки подвала.
    pub fn at(index: usize) -> Option<RecordAction> {
        Self::ALL.get(index).copied()
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::Cancel => "Отменить",
            Self::Save => "Сохранить",
        }
    }

    /// Клавиша кнопки записью keymap.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Cancel => "Esc",
            Self::Save => "Enter",
        }
    }

    pub const fn primary(self) -> bool {
        matches!(self, Self::Save)
    }
}

/// Кнопка подвала sheet конфликта по порядку.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictAction {
    /// «Отменить», `Esc` — [`Recorder::cancel`].
    Cancel,
    /// «Записать другое», `r` — [`Recorder::record_other`].
    RecordOther,
    /// «Заменить», `Enter`, главная — [`Recorder::replace`].
    Replace,
}

impl ConflictAction {
    pub const ALL: [ConflictAction; 3] = [
        ConflictAction::Cancel,
        ConflictAction::RecordOther,
        ConflictAction::Replace,
    ];

    /// Действие по номеру кнопки подвала.
    pub fn at(index: usize) -> Option<ConflictAction> {
        Self::ALL.get(index).copied()
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::Cancel => "Отменить",
            Self::RecordOther => "Записать другое",
            Self::Replace => "Заменить",
        }
    }

    /// Клавиша кнопки записью keymap.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Cancel => "Esc",
            Self::RecordOther => "r",
            Self::Replace => "Enter",
        }
    }

    pub const fn primary(self) -> bool {
        matches!(self, Self::Replace)
    }
}

/// Открытый sheet записи.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    /// «Записать сочетание»: нажатия получает слой захвата.
    Record,
    /// «Конфликт клавиш»: набор эффектов записи для подтверждения.
    Conflict,
}

impl Surface {
    /// Владелец sheet в `ui.overlay`.
    pub const fn owner(self) -> SheetOwnerView {
        match self {
            Self::Record => SheetOwnerView::KeymapRecord,
            Self::Conflict => SheetOwnerView::KeymapConflict,
        }
    }
}

/// Запрос записи к службе: номер, панель-источник своего поколения и название цели для
/// сообщения. Исход сверяется с номером открытого сеанса.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ticket {
    id: u64,
    origin: Option<SheetBody>,
    title: String,
}

/// Что окно делает после перехода модели, по порядку.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// Показать sheet вместо открытого: прежний sheet записи закрывается раньше, чем открывается
    /// новый, двух sheet одновременно нет. У [`Surface::Record`] окно открывает слой захвата.
    Show(Surface),
    /// Состав открытого sheet изменился.
    Redraw,
    /// Закрыть sheet записи и слой захвата, вернуть ввод источнику.
    Close,
    /// Отдать изменение службе keymap; исход вернуть [`Recorder::resolve`] с этим номером.
    Submit(Ticket, KeymapChange),
    /// Сообщение «Сохранено» виду панели-источника того же поколения.
    Saved { origin: SheetBody, message: String },
}

#[derive(Clone, Debug)]
enum Stage {
    Record {
        session: RecordSession,
        pending: Option<u64>,
    },
    Conflict {
        session: RecordSession,
        effects: Box<Effects>,
        error: Option<String>,
        pending: Option<u64>,
    },
}

#[derive(Clone, Debug)]
struct Open {
    origin: Option<SheetBody>,
    title: String,
    stage: Stage,
}

/// Запись сочетания окна: не больше одного сеанса.
#[derive(Clone, Debug, Default)]
pub struct Recorder {
    open: Option<Open>,
    last: u64,
}

/// Сообщение раздела после записи.
fn saved_message(title: &str, sequence: &str) -> String {
    format!("Команда «{title}»: {sequence}. Привязка уже действует.")
}

impl Recorder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Открытый sheet записи.
    pub fn surface(&self) -> Option<Surface> {
        self.open.as_ref().map(|open| match open.stage {
            Stage::Record { .. } => Surface::Record,
            Stage::Conflict { .. } => Surface::Conflict,
        })
    }

    /// Панель-источник открытого сеанса; без неё сеанс открыт CLI или клавишей вне панели.
    pub fn origin(&self) -> Option<SheetBody> {
        self.open.as_ref().and_then(|open| open.origin)
    }

    /// Открыть запись цели `target` с названием `title` из общей таблицы. Прежний сеанс
    /// закрывается без изменения: его начатая запись остаётся поздним исходом.
    pub fn open(
        &mut self,
        origin: Option<SheetBody>,
        target: Target,
        title: impl Into<String>,
    ) -> Vec<Effect> {
        self.open = Some(Open {
            origin,
            title: title.into(),
            stage: Stage::Record {
                session: RecordSession::new(target),
                pending: None,
            },
        });
        vec![Effect::Show(Surface::Record)]
    }

    /// Нажатие, которое получил слой захвата. Пока запись ждёт службу, сеанс не меняется, а
    /// повторный `Enter` запись не повторяет.
    pub fn press(&mut self, key: RecordKey, editor: &Editor<'_>) -> Vec<Effect> {
        let Some(Open {
            stage: Stage::Record { session, pending },
            ..
        }) = self.open.as_mut()
        else {
            return Vec::new();
        };
        if pending.is_some() {
            return match key {
                RecordKey::Cancel => self.cancel(),
                _ => Vec::new(),
            };
        }
        match session.press(key) {
            RecordStep::Changed => vec![Effect::Redraw],
            RecordStep::Unchanged => Vec::new(),
            RecordStep::Save => self.save(editor),
            RecordStep::Cancel => self.cancel(),
        }
    }

    /// Кнопка «Добавить Enter».
    pub fn add_enter(&mut self, editor: &Editor<'_>) -> Vec<Effect> {
        self.press(RecordKey::AddEnter, editor)
    }

    /// Кнопка «Очистить запись».
    pub fn clear(&mut self) -> Vec<Effect> {
        match self.open.as_mut() {
            Some(Open {
                stage:
                    Stage::Record {
                        session,
                        pending: None,
                    },
                ..
            }) => {
                session.clear();
                vec![Effect::Redraw]
            }
            _ => Vec::new(),
        }
    }

    /// «Сохранить» и `Enter`: проверки записи по действующей таблице, затем запись без замены.
    /// Отказ проверок остаётся ошибкой в том же sheet.
    pub fn save(&mut self, editor: &Editor<'_>) -> Vec<Effect> {
        let Some(open) = self.open.as_mut() else {
            return Vec::new();
        };
        let Stage::Record {
            session,
            pending: pending @ None,
        } = &mut open.stage
        else {
            return Vec::new();
        };
        let recording = match session.save(editor) {
            Ok(recording) => recording,
            Err(_) => return vec![Effect::Redraw],
        };
        self.last += 1;
        *pending = Some(self.last);
        let change = KeymapChange::Bind {
            target: session.target().clone(),
            sequence: recording.sequence.to_string(),
            replace: Replace::No,
        };
        let ticket = Ticket {
            id: self.last,
            origin: open.origin,
            title: open.title.clone(),
        };
        vec![Effect::Submit(ticket, change), Effect::Redraw]
    }

    /// «Отменить» и `Esc` любого sheet записи: закрыть без изменения. Начатая запись не
    /// отменяется, её исход придёт поздним.
    pub fn cancel(&mut self) -> Vec<Effect> {
        match self.open.take() {
            Some(_) => vec![Effect::Close],
            None => Vec::new(),
        }
    }

    /// «Записать другое» sheet конфликта: новая запись той же цели. Пока подтверждение ждёт
    /// службу, действие ничего не делает.
    pub fn record_other(&mut self) -> Vec<Effect> {
        let Some(open) = self.open.as_mut() else {
            return Vec::new();
        };
        let Stage::Conflict {
            session,
            pending: None,
            ..
        } = &open.stage
        else {
            return Vec::new();
        };
        open.stage = Stage::Record {
            session: RecordSession::new(session.target().clone()),
            pending: None,
        };
        vec![Effect::Show(Surface::Record)]
    }

    /// «Заменить» sheet конфликта: подтверждение с отпечатком набора. Пока подтверждение ждёт
    /// службу, повтор его не повторяет.
    pub fn replace(&mut self) -> Vec<Effect> {
        let Some(open) = self.open.as_mut() else {
            return Vec::new();
        };
        let Stage::Conflict {
            session,
            effects,
            error,
            pending: pending @ None,
        } = &mut open.stage
        else {
            return Vec::new();
        };
        let sequence = match &effects.write {
            Some(write) => write.sequence.to_string(),
            None => return Vec::new(),
        };
        self.last += 1;
        *pending = Some(self.last);
        *error = None;
        let change = KeymapChange::Bind {
            target: session.target().clone(),
            sequence,
            replace: Replace::Base(effects.fingerprint()),
        };
        let ticket = Ticket {
            id: self.last,
            origin: open.origin,
            title: open.title.clone(),
        };
        vec![Effect::Submit(ticket, change), Effect::Redraw]
    }

    /// Кнопка подвала sheet конфликта `action`.
    pub fn conflict_action(&mut self, action: ConflictAction) -> Vec<Effect> {
        match action {
            ConflictAction::Cancel => self.cancel(),
            ConflictAction::RecordOther => self.record_other(),
            ConflictAction::Replace => self.replace(),
        }
    }

    /// Окно закрыто или пересоздано: сеанс закрывается без изменения. `true` — сеанс был.
    pub fn dismiss(&mut self) -> bool {
        self.open.take().is_some()
    }

    /// Панель ушла из вида или закрыта: её сеанс закрывается без изменения.
    pub fn panel_gone(&mut self, panel: PanelId) -> Vec<Effect> {
        match self.origin() {
            Some(origin) if origin.panel == panel => self.cancel(),
            _ => Vec::new(),
        }
    }

    /// Исход записи службы по запросу `ticket`. `live` отвечает, живо ли тело панели этого
    /// поколения: сообщение «Сохранено» получает только оно, а не панель, открытая заново.
    pub fn resolve(
        &mut self,
        ticket: &Ticket,
        outcome: Result<Written, KeymapEditError>,
        live: impl Fn(SheetBody) -> bool,
    ) -> Vec<Effect> {
        let current = self.open.as_ref().is_some_and(|open| match open.stage {
            Stage::Record { pending, .. } | Stage::Conflict { pending, .. } => {
                pending == Some(ticket.id)
            }
        });
        let saved = |written: &Written| {
            let origin = ticket.origin.filter(|origin| live(*origin))?;
            let sequence = written.effects.write.as_ref()?.sequence.to_string();
            Some(Effect::Saved {
                origin,
                message: saved_message(&ticket.title, &sequence),
            })
        };
        if !current {
            // Поздний исход: sheet закрыт или открыт другой сеанс. Запись прошла — сообщение
            // получает живое тело своего поколения, отказ показывать негде.
            return match &outcome {
                Ok(written) => saved(written).into_iter().collect(),
                Err(_) => Vec::new(),
            };
        }
        let Some(open) = self.open.as_mut() else {
            return Vec::new();
        };
        match outcome {
            Ok(written) => {
                self.open = None;
                let mut effects = vec![Effect::Close];
                effects.extend(saved(&written));
                effects
            }
            Err(KeymapEditError::Conflict(fresh) | KeymapEditError::Stale(fresh)) => {
                match &mut open.stage {
                    Stage::Record { session, .. } => {
                        open.stage = Stage::Conflict {
                            session: session.clone(),
                            effects: fresh,
                            error: None,
                            pending: None,
                        };
                        vec![Effect::Show(Surface::Conflict)]
                    }
                    Stage::Conflict {
                        effects,
                        error,
                        pending,
                        ..
                    } => {
                        *effects = fresh;
                        *error = None;
                        *pending = None;
                        vec![Effect::Redraw]
                    }
                }
            }
            Err(refusal) => {
                let message = refusal.message();
                match &mut open.stage {
                    Stage::Record { session, pending } => {
                        *pending = None;
                        session.fail(message);
                    }
                    Stage::Conflict { error, pending, .. } => {
                        *pending = None;
                        *error = Some(message);
                    }
                }
                vec![Effect::Redraw]
            }
        }
    }

    /// Состав открытого sheet для `ui.overlay`: владелец и запись сеанса.
    pub fn view(&self) -> Option<(SheetOwnerView, KeymapSheetView)> {
        let open = self.open.as_ref()?;
        let (surface, session, effects, error, pending) = match &open.stage {
            Stage::Record { session, pending } => (
                Surface::Record,
                session,
                None,
                session.error().map(str::to_owned),
                pending.is_some(),
            ),
            Stage::Conflict {
                session,
                effects,
                error,
                pending,
            } => (
                Surface::Conflict,
                session,
                Some(effects_view(effects)),
                error.clone(),
                pending.is_some(),
            ),
        };
        let target = session.target();
        Some((
            surface.owner(),
            KeymapSheetView {
                action: target.action.clone(),
                args: target.args.clone(),
                title: open.title.clone(),
                chords: session.chords().iter().map(ToString::to_string).collect(),
                error,
                effects,
                pending,
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::{Value, json};
    use shellio_keymap::{Binding, Chord, Conflict, Context, Keymap, Sequence, Source, Write};

    use super::*;
    use crate::keymap_service::KeymapSnapshot;

    const TITLE: &str = "Палитра команд";

    fn chord(name: &str) -> Chord {
        Chord::parse(name).unwrap()
    }

    fn key(name: &str) -> RecordKey {
        RecordKey::of(chord(name), false, false)
    }

    fn target() -> Target {
        Target::new("palette.open", None)
    }

    fn panel(n: u8) -> PanelId {
        serde_json::from_value(json!(format!("00000000-0000-0000-0000-0000000000{n:02x}"))).unwrap()
    }

    fn body(generation: u64) -> SheetBody {
        SheetBody {
            panel: panel(9),
            generation,
        }
    }

    fn keymap() -> Keymap {
        Keymap::defaults(&[]).unwrap()
    }

    fn any(_: &str, _: Option<&Value>) -> bool {
        true
    }

    fn binding(sequence: &str, action: &str) -> Binding {
        Binding {
            context: Context::Global,
            sequence: Sequence::new(sequence.split(' ').map(chord).collect()).unwrap(),
            action: action.to_owned(),
            args: None,
            source: Source::Default,
        }
    }

    fn effects(sequence: &str, others: &[&str]) -> Box<Effects> {
        Box::new(Effects {
            target: target(),
            write: Some(Write {
                context: Context::Global,
                sequence: Sequence::new(sequence.split(' ').map(chord).collect()).unwrap(),
            }),
            replaced: Vec::new(),
            conflicts: others
                .iter()
                .map(|action| Conflict {
                    binding: binding(sequence, action),
                    own: false,
                })
                .collect(),
        })
    }

    fn written(sequence: &str) -> Result<Written, KeymapEditError> {
        Ok(Written {
            effects: *effects(sequence, &[]),
            snapshot: Arc::new(KeymapSnapshot::of(keymap())),
        })
    }

    /// Номер и изменение запроса записи из эффектов перехода.
    fn submitted(effects: &[Effect]) -> (Ticket, KeymapChange) {
        match effects {
            [Effect::Submit(ticket, change), Effect::Redraw] => (ticket.clone(), change.clone()),
            other => panic!("ожидался запрос записи: {other:?}"),
        }
    }

    fn view(recorder: &Recorder) -> KeymapSheetView {
        recorder.view().unwrap().1
    }

    fn opened(origin: Option<SheetBody>) -> Recorder {
        let mut recorder = Recorder::new();
        assert_eq!(
            recorder.open(origin, target(), TITLE),
            [Effect::Show(Surface::Record)]
        );
        recorder
    }

    fn saved(origin: SheetBody, sequence: &str) -> Effect {
        Effect::Saved {
            origin,
            message: format!("Команда «{TITLE}»: {sequence}. Привязка уже действует."),
        }
    }

    #[test]
    fn the_record_sheet_follows_the_session_and_reads_in_the_overlay() {
        let keymap = keymap();
        let editor = Editor::new(&keymap, &any).unwrap();
        let mut recorder = opened(Some(body(1)));
        assert_eq!(recorder.surface(), Some(Surface::Record));
        assert_eq!(recorder.origin(), Some(body(1)));
        let (owner, state) = recorder.view().unwrap();
        assert_eq!(owner, SheetOwnerView::KeymapRecord);
        assert_eq!(
            state,
            KeymapSheetView {
                action: "palette.open".to_owned(),
                args: None,
                title: TITLE.to_owned(),
                chords: Vec::new(),
                error: None,
                effects: None,
                pending: false,
            }
        );

        for name in ["Space", "g", "x"] {
            assert_eq!(recorder.press(key(name), &editor), [Effect::Redraw]);
        }
        assert_eq!(recorder.press(key("Backspace"), &editor), [Effect::Redraw]);
        assert_eq!(recorder.add_enter(&editor), [Effect::Redraw]);
        assert_eq!(view(&recorder).chords, ["Space", "g", "Enter"]);
        assert_eq!(
            recorder.press(RecordKey::of(chord("j"), true, false), &editor),
            []
        );
        assert_eq!(recorder.clear(), [Effect::Redraw]);
        assert!(view(&recorder).chords.is_empty());

        // Пустая запись — отказ в том же sheet, службе ничего не уходит.
        assert_eq!(recorder.press(key("Enter"), &editor), [Effect::Redraw]);
        assert_eq!(
            view(&recorder).error.as_deref(),
            Some("Нажмите сочетание или последовательность клавиш.")
        );
        assert_eq!(recorder.press(key("Esc"), &editor), [Effect::Close]);
        assert_eq!(recorder.surface(), None);
        assert_eq!(recorder.view(), None);
    }

    #[test]
    fn a_free_sequence_is_saved_once_and_the_panel_of_its_generation_gets_the_message() {
        let keymap = keymap();
        let editor = Editor::new(&keymap, &any).unwrap();
        let mut recorder = opened(Some(body(1)));
        recorder.press(key("Cmd-y"), &editor);
        let (ticket, change) = submitted(&recorder.press(key("Enter"), &editor));
        assert_eq!(
            change,
            KeymapChange::Bind {
                target: target(),
                sequence: "Cmd-y".to_owned(),
                replace: Replace::No,
            }
        );
        assert!(view(&recorder).pending);
        // Повторный `Enter`, кнопки и аккорды запись не повторяют и сеанс не меняют.
        assert_eq!(recorder.press(key("Enter"), &editor), []);
        assert_eq!(recorder.save(&editor), []);
        assert_eq!(recorder.press(key("x"), &editor), []);
        assert_eq!(recorder.clear(), []);
        assert_eq!(view(&recorder).chords, ["Cmd-y"]);

        assert_eq!(
            recorder.resolve(&ticket, written("Cmd-y"), |_| true),
            [Effect::Close, saved(body(1), "Cmd-y")]
        );
        assert_eq!(recorder.surface(), None);
        // Повтор того же исхода ничего не открывает.
        assert_eq!(
            recorder.resolve(&ticket, Err(KeymapEditError::Unavailable), |_| true),
            []
        );
    }

    #[test]
    fn a_conflict_replaces_the_record_sheet_and_replace_confirms_with_the_fingerprint() {
        let keymap = keymap();
        let editor = Editor::new(&keymap, &any).unwrap();
        let mut recorder = opened(Some(body(1)));
        recorder.press(key("Cmd-y"), &editor);
        let (ticket, _) = submitted(&recorder.press(key("Enter"), &editor));
        let first = effects("Cmd-y", &["layout.equal"]);
        assert_eq!(
            recorder.resolve(
                &ticket,
                Err(KeymapEditError::Conflict(first.clone())),
                |_| true
            ),
            [Effect::Show(Surface::Conflict)]
        );
        let (owner, state) = recorder.view().unwrap();
        assert_eq!(owner, SheetOwnerView::KeymapConflict);
        assert_eq!(state.chords, ["Cmd-y"]);
        assert_eq!(state.effects, Some(effects_view(&first)));
        assert!(!state.pending);
        // Слой захвата у sheet конфликта не открыт: нажатия сеанса ничего не меняют.
        assert_eq!(recorder.press(key("x"), &editor), []);

        let (ticket, change) = submitted(&recorder.replace());
        assert_eq!(
            change,
            KeymapChange::Bind {
                target: target(),
                sequence: "Cmd-y".to_owned(),
                replace: Replace::Base(first.fingerprint()),
            }
        );
        assert_eq!(recorder.replace(), [], "подтверждение не повторяется");
        assert_eq!(
            recorder.record_other(),
            [],
            "пока подтверждение ждёт службу"
        );

        // Набор по файлу на момент записи другой: новый набор в том же sheet.
        let second = effects("Cmd-y", &["layout.equal", "layout.zoom"]);
        assert_ne!(first.fingerprint(), second.fingerprint());
        assert_eq!(
            recorder.resolve(&ticket, Err(KeymapEditError::Stale(second.clone())), |_| {
                true
            }),
            [Effect::Redraw]
        );
        assert_eq!(recorder.surface(), Some(Surface::Conflict));
        assert_eq!(view(&recorder).effects, Some(effects_view(&second)));
        let (ticket, change) = submitted(&recorder.replace());
        assert_eq!(
            change,
            KeymapChange::Bind {
                target: target(),
                sequence: "Cmd-y".to_owned(),
                replace: Replace::Base(second.fingerprint()),
            }
        );
        assert_eq!(
            recorder.resolve(&ticket, written("Cmd-y"), |_| true),
            [Effect::Close, saved(body(1), "Cmd-y")]
        );
    }

    #[test]
    fn record_other_opens_a_fresh_record_and_cancel_leaves_everything() {
        let keymap = keymap();
        let editor = Editor::new(&keymap, &any).unwrap();
        let mut recorder = opened(None);
        recorder.press(key("Cmd-y"), &editor);
        let (ticket, _) = submitted(&recorder.press(key("Enter"), &editor));
        recorder.resolve(
            &ticket,
            Err(KeymapEditError::Conflict(effects(
                "Cmd-y",
                &["layout.equal"],
            ))),
            |_| true,
        );
        assert_eq!(recorder.record_other(), [Effect::Show(Surface::Record)]);
        let state = view(&recorder);
        assert!(state.chords.is_empty() && state.error.is_none() && state.effects.is_none());
        assert_eq!(recorder.press(key("Cmd-u"), &editor), [Effect::Redraw]);
        let (ticket, _) = submitted(&recorder.press(key("Enter"), &editor));
        recorder.resolve(
            &ticket,
            Err(KeymapEditError::Conflict(effects(
                "Cmd-u",
                &["layout.zoom"],
            ))),
            |_| true,
        );
        assert_eq!(recorder.cancel(), [Effect::Close]);
        assert_eq!(recorder.view(), None);
        assert_eq!(recorder.replace(), []);
    }

    #[test]
    fn refusals_of_the_service_stay_in_the_open_sheet() {
        let keymap = keymap();
        let editor = Editor::new(&keymap, &any).unwrap();
        let mut recorder = opened(Some(body(1)));
        recorder.press(key("Cmd-y"), &editor);
        let (ticket, _) = submitted(&recorder.press(key("Enter"), &editor));
        let unreadable = KeymapEditError::Unreadable("TOML не разобран".to_owned());
        let text = unreadable.message();
        assert_eq!(
            recorder.resolve(&ticket, Err(unreadable), |_| true),
            [Effect::Redraw]
        );
        let state = view(&recorder);
        assert_eq!(state.error, Some(text));
        assert_eq!(state.chords, ["Cmd-y"]);
        assert!(!state.pending);
        // Запись можно сохранить снова.
        let (ticket, _) = submitted(&recorder.press(key("Enter"), &editor));
        recorder.resolve(
            &ticket,
            Err(KeymapEditError::Conflict(effects(
                "Cmd-y",
                &["layout.equal"],
            ))),
            |_| true,
        );

        // Отказ после «Заменить» показывает sheet конфликта, набор прежний, замена доступна.
        let (ticket, _) = submitted(&recorder.replace());
        let failed = KeymapEditError::WriteFailed("нет места".to_owned());
        let text = failed.message();
        assert_eq!(
            recorder.resolve(&ticket, Err(failed), |_| true),
            [Effect::Redraw]
        );
        let state = view(&recorder);
        assert_eq!(recorder.surface(), Some(Surface::Conflict));
        assert_eq!(state.error, Some(text));
        assert!(!state.pending);
        assert!(state.effects.is_some());
        let (_, change) = submitted(&recorder.replace());
        assert!(matches!(
            change,
            KeymapChange::Bind {
                replace: Replace::Base(_),
                ..
            }
        ));
        assert_eq!(view(&recorder).error, None);
    }

    #[test]
    fn a_late_outcome_reaches_only_the_live_panel_of_its_generation() {
        let keymap = keymap();
        let editor = Editor::new(&keymap, &any).unwrap();

        // `Esc` при ждущей записи закрывает sheet, запись не отменяется: сообщение получает
        // живая панель того же поколения, отказ показывать негде.
        let mut recorder = opened(Some(body(1)));
        recorder.press(key("Cmd-y"), &editor);
        let (ticket, _) = submitted(&recorder.press(key("Enter"), &editor));
        assert_eq!(recorder.press(key("Esc"), &editor), [Effect::Close]);
        assert_eq!(
            recorder.resolve(&ticket, written("Cmd-y"), |origin| origin == body(1)),
            [saved(body(1), "Cmd-y")]
        );
        assert_eq!(
            recorder.resolve(&ticket, Err(KeymapEditError::Unavailable), |_| true),
            []
        );

        // Панель закрыта: сеанс закрыт без изменения, исход записи никому не идёт.
        let mut recorder = opened(Some(body(1)));
        recorder.press(key("Cmd-y"), &editor);
        let (ticket, _) = submitted(&recorder.press(key("Enter"), &editor));
        assert_eq!(recorder.panel_gone(panel(8)), []);
        assert_eq!(recorder.panel_gone(body(1).panel), [Effect::Close]);
        assert_eq!(recorder.resolve(&ticket, written("Cmd-y"), |_| false), []);

        // Панель открыта заново: живо только новое поколение, чужое сообщение оно не получает.
        let mut recorder = opened(Some(body(1)));
        recorder.press(key("Cmd-y"), &editor);
        let (ticket, _) = submitted(&recorder.press(key("Enter"), &editor));
        recorder.panel_gone(body(1).panel);
        assert_eq!(
            recorder.resolve(&ticket, written("Cmd-y"), |origin| origin == body(2)),
            []
        );

        // Исход прежнего сеанса не трогает открытый новый сеанс.
        let mut recorder = opened(Some(body(1)));
        recorder.press(key("Cmd-y"), &editor);
        let (old, _) = submitted(&recorder.press(key("Enter"), &editor));
        recorder.open(Some(body(2)), target(), TITLE);
        recorder.press(key("Cmd-u"), &editor);
        let (fresh, _) = submitted(&recorder.press(key("Enter"), &editor));
        assert_eq!(
            recorder.resolve(
                &old,
                Err(KeymapEditError::Conflict(effects(
                    "Cmd-y",
                    &["layout.equal"]
                ))),
                |_| true
            ),
            []
        );
        assert_eq!(recorder.surface(), Some(Surface::Record));
        assert!(view(&recorder).pending);
        assert_eq!(
            recorder.resolve(&old, written("Cmd-y"), |origin| origin == body(2)),
            [],
            "панель прежнего поколения не жива"
        );
        assert_eq!(
            recorder.resolve(&fresh, written("Cmd-u"), |_| true),
            [Effect::Close, saved(body(2), "Cmd-u")]
        );
    }

    #[test]
    fn a_session_without_a_panel_saves_without_a_message_and_the_window_dismisses_it() {
        let keymap = keymap();
        let editor = Editor::new(&keymap, &any).unwrap();
        let mut recorder = opened(None);
        assert_eq!(recorder.origin(), None);
        recorder.press(key("Cmd-y"), &editor);
        let (ticket, _) = submitted(&recorder.press(key("Enter"), &editor));
        assert_eq!(
            recorder.resolve(&ticket, written("Cmd-y"), |_| true),
            [Effect::Close]
        );

        let mut recorder = opened(None);
        assert_eq!(recorder.panel_gone(body(1).panel), []);
        assert!(recorder.dismiss());
        assert!(!recorder.dismiss());
        assert_eq!(recorder.view(), None);
    }

    #[test]
    fn a_target_with_args_reads_its_args_in_the_overlay() {
        let mut recorder = Recorder::new();
        let split = Target::new("layout.split", Some(json!({ "axis": "row" })));
        recorder.open(None, split, "Разделить по горизонтали");
        let state = view(&recorder);
        assert_eq!(state.action, "layout.split");
        assert_eq!(state.args, Some(json!({ "axis": "row" })));
    }
}
