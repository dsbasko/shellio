//! Чистая часть редактора клавиш (ADR-0010, «Уточнено в P1.8 (планирование): редактор клавиш»):
//! цель и её слоты по контекстам `global`, `navigation`, `input`, контекст записи, проверки записи
//! в общем порядке и все конфликты новой последовательности по действующей таблице.
//!
//! Таблица целей редактора лежит в приложении: сюда она приходит проверкой «цель в таблице».

use serde_json::Value;

use crate::chord::{Chord, KeyCode, Mods};
use crate::defaults::DefaultsError;
use crate::keymap::{Binding, Context, Keymap};
use crate::sequence::{MAX_SEQUENCE, Sequence, overlaps};

/// Действие аккорда выхода из Ввода.
pub const EXIT_ACTION: &str = "mode.navigation";

/// Контексты, привязки которых показывает и меняет редактор, в порядке слотов.
pub const SLOTS: [Context; 3] = [Context::Global, Context::Navigation, Context::Input];

const CMD: Mods = Mods {
    cmd: true,
    ..Mods::NONE
};
const CTRL: Mods = Mods {
    ctrl: true,
    ..Mods::NONE
};

/// Сочетания системы и переключения источника ввода: в последовательность не входят ни в какой
/// позиции. `Cmd-Space`, `Ctrl-Space`, `Cmd-Tab`.
pub const SYSTEM_CHORDS: [Chord; 3] = [
    Chord::new(KeyCode(0x31), CMD),
    Chord::new(KeyCode(0x31), CTRL),
    Chord::new(KeyCode(0x30), CMD),
];

/// Проверка приложения: входит ли цель в таблицу целей редактора.
pub type Editable<'a> = &'a dyn Fn(&str, Option<&Value>) -> bool;

/// Строка редактора: действие вместе с `args`. Две оси `layout.split` — две цели.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub action: String,
    pub args: Option<Value>,
}

impl Target {
    pub fn new(action: impl Into<String>, args: Option<Value>) -> Self {
        Self {
            action: action.into(),
            args,
        }
    }

    /// Цель привязки.
    pub fn of(binding: &Binding) -> Self {
        Self::new(binding.action.clone(), binding.args.clone())
    }

    pub fn is_exit(&self) -> bool {
        self.action == EXIT_ACTION
    }

    pub fn matches(&self, binding: &Binding) -> bool {
        binding.action == self.action && binding.args == self.args
    }

    /// Контекст, в который пишется запись: аккорд выхода — всегда `input`, последовательность с
    /// `Cmd` в первом аккорде — `global`, остальные — `navigation`.
    pub fn record_context(&self, chords: &[Chord]) -> Context {
        if self.is_exit() {
            Context::Input
        } else if chords.first().is_some_and(|chord| chord.mods.cmd) {
            Context::Global
        } else {
            Context::Navigation
        }
    }
}

/// Название контекста редактора в интерфейсе.
pub fn context_title(context: &Context) -> Option<&'static str> {
    match context {
        Context::Global => Some("Везде"),
        Context::Navigation => Some("Навигация"),
        Context::Input => Some("Ввод"),
        Context::Panel(_) => None,
    }
}

/// Стоит ли контекст привязки в одной цепочке поиска с контекстом записи. Между `input` и
/// `navigation` конфликта нет: в одной цепочке они не стоят.
fn in_chain(write: &Context, context: &Context) -> bool {
    match (write, context) {
        (Context::Panel(_), _) | (_, Context::Panel(_)) => false,
        (Context::Global, _) | (_, Context::Global) => true,
        (write, context) => write == context,
    }
}

/// Действующие привязки цели в одном контексте.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot<'a> {
    pub context: Context,
    pub bindings: Vec<&'a Binding>,
}

/// Действующая привязка, которую снимет «Заменить».
#[derive(Clone, Debug, PartialEq)]
pub struct Conflict {
    pub binding: Binding,
    /// Своя привязка-препятствие: та же цель в соседнем контексте цепочки, начало новой
    /// последовательности или её продолжение.
    pub own: bool,
}

/// Запись прошла проверки: что и куда пишется и что снимет замена.
#[derive(Clone, Debug, PartialEq)]
pub struct Recording {
    pub target: Target,
    pub context: Context,
    pub sequence: Sequence,
    /// Все пересекающиеся привязки по порядку контекстов и последовательностей.
    pub conflicts: Vec<Conflict>,
}

/// Отказ записи или снятия без sheet конфликта.
#[derive(Clone, Debug, PartialEq)]
pub enum Refusal {
    Empty,
    /// Число аккордов записи.
    TooLong(usize),
    /// Сочетание системы в последовательности.
    System(Chord),
    /// Последовательность в `input` или `global` пересекается с действующим аккордом выхода.
    ExitOverlap(Binding),
    /// Аккорд выхода — не одно сочетание с `Cmd` или `Ctrl`.
    ExitChord,
    /// Последовательность пересекается с клавишей панели и не равна умолчанию цели.
    PanelKey(Binding),
    /// Пересекается привязка цели вне таблицы редактора: её правит только файл.
    Foreign(Binding),
    /// Привязку аккорда выхода снять нельзя.
    ExitUnbind,
}

impl Refusal {
    /// Текст отказа в sheet записи и в разделе.
    pub fn message(&self) -> String {
        match self {
            Self::Empty => "Нажмите сочетание или последовательность клавиш.".to_owned(),
            Self::TooLong(_) => {
                "Последовательность длиннее четырёх клавиш. Сократите её.".to_owned()
            }
            Self::System(_) | Self::ExitOverlap(_) => {
                "Сочетание занято системой или переключением режима. Запишите другое.".to_owned()
            }
            Self::ExitChord => "Аккорд выхода — одно сочетание с Cmd или Ctrl.".to_owned(),
            Self::PanelKey(_) => "Первую клавишу используют панели или режим ввода. Начните с \
                                  сочетания с модификатором или Space."
                .to_owned(),
            Self::Foreign(binding) => format!(
                "Сочетание занято привязкой, которую редактор не меняет: {}. Измените её в \
                 keymap.toml.",
                binding.action
            ),
            Self::ExitUnbind => "Аккорд выхода нельзя оставить без клавиши.".to_owned(),
        }
    }
}

/// Действующая таблица глазами редактора: умолчания хоста при действующем лидере, включая
/// скрытые строками файла, и проверка таблицы целей приложения.
pub struct Editor<'a> {
    keymap: &'a Keymap,
    defaults: Keymap,
    editable: Editable<'a>,
}

impl<'a> Editor<'a> {
    pub fn new(keymap: &'a Keymap, editable: Editable<'a>) -> Result<Self, DefaultsError> {
        Ok(Self {
            keymap,
            defaults: Keymap::defaults_with(keymap.leader(), &[])?,
            editable,
        })
    }

    pub fn keymap(&self) -> &Keymap {
        self.keymap
    }

    /// Умолчания хоста при действующем лидере, действующие и скрытые.
    pub fn defaults(&self) -> &[Binding] {
        self.defaults.bindings()
    }

    /// Умолчания цели в одном контексте.
    pub fn defaults_of<'s>(
        &'s self,
        target: &'s Target,
        context: &'s Context,
    ) -> impl Iterator<Item = &'s Binding> {
        self.defaults()
            .iter()
            .filter(move |binding| binding.context == *context && target.matches(binding))
    }

    /// Привязки цели по слотам `global`, `navigation`, `input` в порядке таблицы.
    pub fn slots(&self, target: &Target) -> Vec<Slot<'a>> {
        let keymap = self.keymap;
        SLOTS
            .iter()
            .map(|context| Slot {
                context: context.clone(),
                bindings: keymap
                    .bindings()
                    .iter()
                    .filter(|binding| binding.context == *context && target.matches(binding))
                    .collect(),
            })
            .collect()
    }

    /// Проверки записи в общем порядке: пустая запись, длина, сочетание системы, аккорд выхода,
    /// клавиша панели, привязка вне редактора. Прошедшая запись несёт все конфликты.
    pub fn record(&self, target: &Target, chords: &[Chord]) -> Result<Recording, Refusal> {
        if chords.is_empty() {
            return Err(Refusal::Empty);
        }
        if chords.len() > MAX_SEQUENCE {
            return Err(Refusal::TooLong(chords.len()));
        }
        if let Some(&chord) = chords.iter().find(|chord| SYSTEM_CHORDS.contains(chord)) {
            return Err(Refusal::System(chord));
        }
        let context = target.record_context(chords);
        let sequence = Sequence::new(chords.to_vec()).map_err(|_| Refusal::Empty)?;
        let bindings = self.keymap.bindings();

        if target.is_exit() {
            let [chord] = chords else {
                return Err(Refusal::ExitChord);
            };
            if !(chord.mods.cmd || chord.mods.ctrl) {
                return Err(Refusal::ExitChord);
            }
        } else if matches!(context, Context::Input | Context::Global)
            && let Some(exit) = bindings.iter().find(|binding| {
                binding.action == EXIT_ACTION
                    && matches!(binding.context, Context::Input | Context::Global)
                    && binding.sequence.overlaps(&sequence)
            })
        {
            return Err(Refusal::ExitOverlap(exit.clone()));
        }

        if matches!(context, Context::Navigation | Context::Global)
            && self
                .defaults_of(target, &context)
                .all(|default| default.sequence != sequence)
            && let Some(panel) = bindings.iter().find(|binding| {
                matches!(binding.context, Context::Panel(_)) && binding.sequence.overlaps(&sequence)
            })
        {
            return Err(Refusal::PanelKey(panel.clone()));
        }

        let conflicts = self.conflicts(target, &context, &sequence);
        if let Some(foreign) = conflicts.iter().find(|conflict| {
            !conflict.own
                && !(self.editable)(&conflict.binding.action, conflict.binding.args.as_ref())
        }) {
            return Err(Refusal::Foreign(foreign.binding.clone()));
        }
        Ok(Recording {
            target: target.clone(),
            context,
            sequence,
            conflicts,
        })
    }

    /// Проверка снятия привязок цели.
    pub fn unbind(&self, target: &Target) -> Result<(), Refusal> {
        if target.is_exit() {
            Err(Refusal::ExitUnbind)
        } else {
            Ok(())
        }
    }

    /// Все действующие привязки контекста записи и его цепочки, которые совпадают с новой
    /// последовательностью или пересекаются с ней по префиксу. Свои привязки контекста записи
    /// заменяет сама запись, своя такая же последовательность в соседнем контексте не мешает.
    fn conflicts(&self, target: &Target, context: &Context, sequence: &Sequence) -> Vec<Conflict> {
        let mut found: Vec<Conflict> = self
            .keymap
            .bindings()
            .iter()
            .filter(|binding| in_chain(context, &binding.context))
            .filter(|binding| overlaps(binding.sequence.chords(), sequence.chords()))
            .filter_map(|binding| {
                let own = target.matches(binding);
                let harmless =
                    own && (binding.context == *context || binding.sequence == *sequence);
                (!harmless).then(|| Conflict {
                    binding: binding.clone(),
                    own,
                })
            })
            .collect();
        found.sort_by(|a, b| {
            (&a.binding.context, &a.binding.sequence)
                .cmp(&(&b.binding.context, &b.binding.sequence))
        });
        found
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::defaults::{KeyDefault, PanelKeys};
    use crate::toml::ActionError;

    fn panels() -> Vec<PanelKeys> {
        vec![PanelKeys {
            plugin: "demo-list".to_owned(),
            list_keys: true,
            defaults: vec![KeyDefault {
                sequence: "o".to_owned(),
                action: "demo-list.details".to_owned(),
            }],
        }]
    }

    /// Таблица по умолчанию с файлом. Каждая строка файла обязана действовать: иначе тест
    /// проверял бы таблицу без неё.
    fn keymap(file: Option<&str>) -> Keymap {
        let accept =
            |_: &Context, _: &str, _: Option<&Value>| -> Result<(), ActionError> { Ok(()) };
        let keymap = Keymap::defaults(&panels())
            .unwrap()
            .apply(file, &panels(), &accept)
            .unwrap();
        assert!(
            keymap.diagnostics().is_empty(),
            "{:?}",
            keymap.diagnostics()
        );
        keymap
    }

    /// Таблица целей тестов: семейства по номеру, действия панелей и `args` вне таблицы в неё
    /// не входят.
    fn editable(action: &str, args: Option<&Value>) -> bool {
        match action {
            "tab.select" | "workspace.focus.index" | "keymap.bind" => false,
            "layout.split" => {
                args == Some(&json!({"axis": "row"})) || args == Some(&json!({"axis": "stack"}))
            }
            _ => !action.starts_with("demo-list.") && args.is_none(),
        }
    }

    fn editor(keymap: &Keymap) -> Editor<'_> {
        Editor::new(keymap, &editable).unwrap()
    }

    fn chords(text: &str) -> Vec<Chord> {
        text.split(' ')
            .filter(|token| !token.is_empty())
            .map(|token| Chord::parse(token).unwrap())
            .collect()
    }

    fn target(action: &str) -> Target {
        Target::new(action, None)
    }

    fn split(axis: &str) -> Target {
        Target::new("layout.split", Some(json!({ "axis": axis })))
    }

    fn slots(keymap: &Keymap, target: &Target) -> Vec<(String, Vec<String>)> {
        editor(keymap)
            .slots(target)
            .into_iter()
            .map(|slot| {
                let keys = slot
                    .bindings
                    .iter()
                    .map(|b| b.sequence.to_string())
                    .collect();
                (slot.context.to_string(), keys)
            })
            .collect()
    }

    fn named(pairs: [(&str, &[&str]); 3]) -> Vec<(String, Vec<String>)> {
        pairs
            .into_iter()
            .map(|(context, keys)| {
                (
                    context.to_owned(),
                    keys.iter().map(|key| (*key).to_owned()).collect(),
                )
            })
            .collect()
    }

    fn record(keymap: &Keymap, target: &Target, text: &str) -> Result<Recording, Refusal> {
        editor(keymap).record(target, &chords(text))
    }

    /// Конфликты записи строками «контекст последовательность действие», своя — со звёздочкой.
    fn conflicts(keymap: &Keymap, target: &Target, text: &str) -> Vec<String> {
        record(keymap, target, text)
            .unwrap()
            .conflicts
            .iter()
            .map(|c| {
                let b = &c.binding;
                let own = if c.own { "*" } else { "" };
                format!("{} {} {}{own}", b.context, b.sequence, b.action)
            })
            .collect()
    }

    #[test]
    fn slots_hold_the_target_bindings_by_context() {
        let keymap = keymap(None);
        assert_eq!(
            slots(&keymap, &target("palette.open")),
            named([
                ("global", &["Cmd-k"]),
                ("navigation", &["Space Space"]),
                ("input", &[])
            ])
        );
        assert_eq!(
            slots(&keymap, &target("mode.input")),
            named([
                ("global", &[]),
                ("navigation", &["i", "Enter"]),
                ("input", &[])
            ])
        );
        assert_eq!(
            slots(&keymap, &target("panel.focus.left")),
            named([
                ("global", &[]),
                ("navigation", &["Ctrl-w h", "h"]),
                ("input", &[])
            ])
        );
        assert_eq!(
            slots(&keymap, &split("row")),
            named([
                ("global", &[]),
                ("navigation", &["Ctrl-w v"]),
                ("input", &[])
            ])
        );
        assert_eq!(
            slots(&keymap, &split("stack")),
            named([
                ("global", &[]),
                ("navigation", &["Ctrl-w s"]),
                ("input", &[])
            ])
        );
        assert_eq!(
            slots(&keymap, &target("layout.split")),
            named([("global", &[]), ("navigation", &[]), ("input", &[])])
        );
        // Привязки контекста панели в слоты не входят.
        assert_eq!(
            slots(&keymap, &target("list.down")),
            named([("global", &[]), ("navigation", &[]), ("input", &[])])
        );
    }

    #[test]
    fn exit_target_keeps_writing_to_input_beside_a_manual_navigation_line() {
        let keymap = keymap(Some("[navigation]\n\"Ctrl-y\" = \"mode.navigation\"\n"));
        let exit = target(EXIT_ACTION);
        assert_eq!(
            slots(&keymap, &exit),
            named([
                ("global", &[]),
                ("navigation", &["Ctrl-y"]),
                ("input", &["Ctrl-\\"])
            ])
        );
        for text in ["Ctrl-y", "Cmd-e", "Ctrl-\\"] {
            assert_eq!(exit.record_context(&chords(text)), Context::Input);
        }
        let recording = record(&keymap, &exit, "Ctrl-y").unwrap();
        assert_eq!(recording.context, Context::Input);
        // Ручная строка `navigation` — своя и в одной цепочке с `input` не стоит.
        assert!(recording.conflicts.is_empty());
    }

    #[test]
    fn target_without_bindings_picks_the_context_by_the_first_chord() {
        let keymap = keymap(None);
        let free = target("ui.appearance.set");
        assert_eq!(
            slots(&keymap, &free),
            named([("global", &[]), ("navigation", &[]), ("input", &[])])
        );
        let context = |text| free.record_context(&chords(text));
        assert_eq!(context("Cmd-e"), Context::Global);
        assert_eq!(context("Cmd-e x"), Context::Global);
        assert_eq!(context("Cmd-Alt-e"), Context::Global);
        assert_eq!(context("Ctrl-e"), Context::Navigation);
        assert_eq!(context("x Cmd-e"), Context::Navigation);
        assert_eq!(context("Space q"), Context::Navigation);
        let recording = record(&keymap, &free, "Space q").unwrap();
        assert_eq!(recording.sequence.to_string(), "Space q");
        assert_eq!(recording.context, Context::Navigation);
        assert!(recording.conflicts.is_empty());
    }

    #[test]
    fn shared_exit_chord_is_no_conflict() {
        let keymap = keymap(None);
        assert_eq!(
            conflicts(&keymap, &target(EXIT_ACTION), "Ctrl-\\"),
            Vec::<String>::new()
        );
        assert_eq!(
            conflicts(&keymap, &target("mode.toggle"), "Ctrl-\\"),
            Vec::<String>::new()
        );
        // Чужая цель в `navigation` с тем же аккордом конфликтует только с `mode.toggle`.
        assert_eq!(
            conflicts(&keymap, &target("layout.zoom"), "Ctrl-\\"),
            ["navigation Ctrl-\\ mode.toggle"]
        );
    }

    #[test]
    fn every_continuation_of_a_shared_prefix_conflicts() {
        let keymap = keymap(None);
        let found = conflicts(&keymap, &target("layout.zoom"), "Ctrl-w");
        // Восемнадцать продолжений `Ctrl-w`, своё `Ctrl-w z` запись заменяет.
        assert_eq!(found.len(), 17, "{found:?}");
        assert!(
            found
                .iter()
                .all(|line| line.starts_with("navigation Ctrl-w "))
        );
        assert!(found.contains(&"navigation Ctrl-w v layout.split".to_owned()));
        assert!(found.contains(&"navigation Ctrl-w s layout.split".to_owned()));
        assert!(!found.iter().any(|line| line.ends_with("layout.zoom")));
        let mut sorted = found.clone();
        sorted.sort_by_key(|line| {
            let sequence = line.split(' ').nth(2).unwrap_or_default().to_owned();
            Chord::parse(&sequence).unwrap()
        });
        assert_eq!(found, sorted, "конфликты идут по последовательностям");

        // Короткая привязка — начало новой.
        assert_eq!(
            conflicts(&keymap, &target("layout.zoom"), "Space z j x"),
            ["navigation Space z j layout.toggle.bottom"]
        );
        assert_eq!(
            conflicts(&keymap, &target("layout.zoom"), "Ctrl-w v"),
            ["navigation Ctrl-w v layout.split"]
        );
        // Ось — часть цели: запись другой оси конфликтует с первой.
        assert_eq!(
            conflicts(&keymap, &split("stack"), "Ctrl-w v"),
            ["navigation Ctrl-w v layout.split"]
        );
    }

    #[test]
    fn conflicts_follow_the_lookup_chain_of_the_write_context() {
        let file = "[navigation]\n\"Cmd-e\" = \"layout.only\"\n\"Ctrl-y\" = \"layout.equal\"\n\
                    [input]\n\"Cmd-u\" = \"layout.grow\"\n";
        let keymap = keymap(Some(file));
        let zoom = target("layout.zoom");
        assert_eq!(
            conflicts(&keymap, &zoom, "Cmd-k"),
            ["global Cmd-k palette.open"]
        );
        assert_eq!(
            conflicts(&keymap, &zoom, "Cmd-k x"),
            ["global Cmd-k palette.open"]
        );
        // Запись в `global` видит и `navigation`, и `input`.
        assert_eq!(
            conflicts(&keymap, &zoom, "Cmd-e"),
            ["navigation Cmd-e layout.only"]
        );
        assert_eq!(
            conflicts(&keymap, &zoom, "Cmd-u x"),
            ["input Cmd-u layout.grow"]
        );
        // Запись в `input` не видит `navigation`.
        assert_eq!(
            conflicts(&keymap, &target(EXIT_ACTION), "Ctrl-y"),
            Vec::<String>::new()
        );
        // Запись в `navigation` не видит `input`, но видит `global`.
        let file =
            "[global]\n\"Ctrl-t\" = \"layout.only\"\n[input]\n\"Ctrl-r\" = \"layout.grow\"\n";
        let keymap = keymap_from(file);
        assert_eq!(conflicts(&keymap, &zoom, "Ctrl-r"), Vec::<String>::new());
        assert_eq!(
            conflicts(&keymap, &zoom, "Ctrl-t x"),
            ["global Ctrl-t layout.only"]
        );
    }

    fn keymap_from(file: &str) -> Keymap {
        keymap(Some(file))
    }

    #[test]
    fn own_binding_in_the_neighbour_context_blocks_a_longer_sequence() {
        let keymap = keymap(Some("[navigation]\n\"Cmd-g\" = \"palette.open\"\n"));
        let palette = target("palette.open");
        assert_eq!(
            conflicts(&keymap, &palette, "Cmd-g x"),
            ["navigation Cmd-g palette.open*"]
        );
        let recording = record(&keymap, &palette, "Cmd-g x").unwrap();
        assert_eq!(recording.context, Context::Global);
        assert!(recording.conflicts[0].own);
        // Та же последовательность своей цели в соседнем контексте не мешает, своя привязка
        // контекста записи заменяется.
        assert_eq!(conflicts(&keymap, &palette, "Cmd-g"), Vec::<String>::new());
        assert_eq!(
            conflicts(&keymap, &palette, "Cmd-k x"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn number_families_and_foreign_args_are_refused_without_a_conflict_sheet() {
        let keymap = keymap(Some(
            "[navigation]\n\"Ctrl-e\" = { action = \"layout.split\", args = { axis = \"diag\" } }\n",
        ));
        let zoom = target("layout.zoom");
        for text in ["Cmd-1", "Cmd-1 x"] {
            let Err(Refusal::Foreign(binding)) = record(&keymap, &zoom, text) else {
                panic!("{text}: ожидался отказ привязки вне редактора");
            };
            assert_eq!(binding.action, "workspace.focus.index");
            assert_eq!(binding.args, Some(json!({"index": 1})));
            assert_eq!(binding.context, Context::Global);
        }
        let Err(Refusal::Foreign(binding)) = record(&keymap, &zoom, "Ctrl-e x") else {
            panic!("ожидался отказ привязки с args вне таблицы");
        };
        assert_eq!(binding.args, Some(json!({"axis": "diag"})));
        assert_eq!(binding.context, Context::Navigation);
        // Другой набор модификаторов — другое сочетание.
        assert!(record(&keymap, &zoom, "Cmd-Alt-1").is_ok());
    }

    #[test]
    fn checks_refuse_in_the_shared_order() {
        let keymap = keymap(Some("[input]\n\"Cmd-e\" = \"mode.navigation\"\n"));
        let zoom = target("layout.zoom");
        let refusal = |target: &Target, text: &str| record(&keymap, target, text).unwrap_err();

        assert_eq!(editor(&keymap).record(&zoom, &[]), Err(Refusal::Empty));
        assert_eq!(refusal(&zoom, "a b c d e"), Refusal::TooLong(5));
        // Длина идёт раньше клавиши панели и сочетания системы.
        assert_eq!(refusal(&zoom, "j j j j Cmd-Space"), Refusal::TooLong(5));
        assert!(record(&keymap, &zoom, "Cmd-y a b c").is_ok());

        let space = Chord::parse("Cmd-Space").unwrap();
        assert_eq!(refusal(&zoom, "Cmd-Space"), Refusal::System(space));
        assert_eq!(refusal(&zoom, "Cmd-y Cmd-Space"), Refusal::System(space));
        assert_eq!(
            refusal(&zoom, "j Ctrl-Space"),
            Refusal::System(Chord::parse("Ctrl-Space").unwrap())
        );
        assert_eq!(
            refusal(&zoom, "Cmd-Tab"),
            Refusal::System(Chord::parse("Cmd-Tab").unwrap())
        );
        assert!(record(&keymap, &zoom, "Cmd-Alt-Space").is_ok());

        // Аккорд выхода `Cmd-e` из ручной строки `input`.
        for text in ["Cmd-e", "Cmd-e x"] {
            let Refusal::ExitOverlap(exit) = refusal(&zoom, text) else {
                panic!("{text}: ожидалось пересечение с аккордом выхода");
            };
            assert_eq!(exit.action, EXIT_ACTION);
            assert_eq!(exit.sequence.to_string(), "Cmd-e");
        }

        let Refusal::PanelKey(panel) = refusal(&zoom, "j") else {
            panic!("ожидался отказ клавиши панели");
        };
        assert_eq!(panel.action, "list.down");
        assert_eq!(panel.context, Context::Panel("demo-list".to_owned()));
        let Refusal::PanelKey(panel) = refusal(&zoom, "g") else {
            panic!("ожидался отказ клавиши панели по префиксу");
        };
        assert_eq!(panel.action, "list.top");
        assert!(matches!(refusal(&zoom, "o"), Refusal::PanelKey(_)));
        assert!(matches!(refusal(&zoom, "Ctrl-d x"), Refusal::PanelKey(_)));
        // Клавиша панели идёт раньше конфликта: `h` занят и `panel.focus.left`.
        assert!(matches!(refusal(&zoom, "h"), Refusal::PanelKey(_)));
    }

    #[test]
    fn return_to_a_default_passes_the_panel_key_check() {
        let freed = keymap(Some("[navigation]\n\"h\" = false\n\"Ctrl-w h\" = false\n"));
        assert!(slots(&freed, &target("panel.focus.left"))[1].1.is_empty());
        let recording = record(&freed, &target("panel.focus.left"), "h").unwrap();
        assert_eq!(recording.context, Context::Navigation);
        assert!(recording.conflicts.is_empty());
        // Действующее умолчание тоже проходит, чужое умолчание — нет.
        let keymap = keymap(None);
        assert!(record(&keymap, &target("panel.focus.down"), "j").is_ok());
        assert!(matches!(
            record(&keymap, &target("panel.focus.up"), "j"),
            Err(Refusal::PanelKey(_))
        ));
    }

    #[test]
    fn panel_key_check_reads_the_live_table() {
        let keymap = keymap(Some("[panel.demo-list]\n\"Cmd-u\" = \"demo-list.open\"\n"));
        assert!(matches!(
            record(&keymap, &target("layout.zoom"), "Cmd-u"),
            Err(Refusal::PanelKey(_))
        ));
        let keymap = keymap_from("[panel.demo-list]\n\"o\" = false\n");
        assert!(record(&keymap, &target("layout.zoom"), "o").is_ok());
    }

    #[test]
    fn exit_target_takes_one_chord_with_cmd_or_ctrl() {
        let keymap = keymap(None);
        let exit = target(EXIT_ACTION);
        let refusal = |text: &str| record(&keymap, &exit, text).unwrap_err();
        // `Alt-j` печатает в поле и до маршрутизатора не доходит.
        assert!(Chord::parse("Alt-j").unwrap().types_text());
        assert_eq!(refusal("Alt-j"), Refusal::ExitChord);
        assert_eq!(refusal("j"), Refusal::ExitChord);
        // Именованная клавиша без `Cmd` и `Ctrl` поле не печатает, но правило требует модификатор.
        assert!(!Chord::parse("F5").unwrap().types_text());
        assert_eq!(refusal("F5"), Refusal::ExitChord);
        assert_eq!(refusal("Ctrl-y Ctrl-u"), Refusal::ExitChord);
        // Сочетание системы проверяется раньше правила аккорда выхода.
        assert!(matches!(refusal("Cmd-y Cmd-Space"), Refusal::System(_)));
        assert!(matches!(refusal("Ctrl-Space"), Refusal::System(_)));
        for text in ["Ctrl-y", "Cmd-e", "Ctrl-Alt-y"] {
            let recording = record(&keymap, &exit, text).unwrap();
            assert_eq!(recording.context, Context::Input);
        }
        // Аккорд выхода, совпавший с привязкой `global`, — обычный конфликт.
        assert_eq!(
            conflicts(&keymap, &exit, "Cmd-k"),
            ["global Cmd-k palette.open"]
        );
    }

    #[test]
    fn exit_binding_cannot_be_removed() {
        let keymap = keymap(None);
        let editor = editor(&keymap);
        assert_eq!(
            editor.unbind(&target(EXIT_ACTION)),
            Err(Refusal::ExitUnbind)
        );
        assert_eq!(editor.unbind(&target("palette.open")), Ok(()));
    }

    #[test]
    fn defaults_include_the_ones_hidden_by_file_lines_and_move_with_the_leader() {
        let keymap = keymap(Some(
            "leader = \";\"\n[navigation]\n\"h\" = \"layout.zoom\"\n",
        ));
        let editor = editor(&keymap);
        let left = target("panel.focus.left");
        let defaults: Vec<String> = editor
            .defaults_of(&left, &Context::Navigation)
            .map(|binding| binding.sequence.to_string())
            .collect();
        assert_eq!(defaults, ["Ctrl-w h", "h"]);
        let settings: Vec<String> = editor
            .defaults_of(&target("panel.open.settings"), &Context::Navigation)
            .map(|binding| binding.sequence.to_string())
            .collect();
        assert_eq!(settings, ["; ,"]);
        assert!(
            editor
                .defaults()
                .iter()
                .all(|b| !matches!(b.context, Context::Panel(_)))
        );
    }

    #[test]
    fn refusal_texts_follow_the_prototype() {
        let keymap = keymap(None);
        let foreign = keymap
            .bindings()
            .iter()
            .find(|binding| binding.action == "workspace.focus.index")
            .unwrap()
            .clone();
        let cases = [
            (
                Refusal::Empty,
                "Нажмите сочетание или последовательность клавиш.",
            ),
            (
                Refusal::TooLong(5),
                "Последовательность длиннее четырёх клавиш. Сократите её.",
            ),
            (
                Refusal::ExitOverlap(foreign.clone()),
                "Сочетание занято системой или переключением режима. Запишите другое.",
            ),
            (
                Refusal::ExitChord,
                "Аккорд выхода — одно сочетание с Cmd или Ctrl.",
            ),
            (
                Refusal::PanelKey(foreign.clone()),
                "Первую клавишу используют панели или режим ввода. Начните с сочетания с \
                 модификатором или Space.",
            ),
            (
                Refusal::Foreign(foreign),
                "Сочетание занято привязкой, которую редактор не меняет: workspace.focus.index. \
                 Измените её в keymap.toml.",
            ),
            (
                Refusal::ExitUnbind,
                "Аккорд выхода нельзя оставить без клавиши.",
            ),
        ];
        for (refusal, text) in cases {
            assert_eq!(refusal.message(), text);
        }
        assert_eq!(
            Refusal::System(SYSTEM_CHORDS[2]).message(),
            Refusal::ExitOverlap(keymap.bindings()[0].clone()).message()
        );
        assert_eq!(
            SYSTEM_CHORDS.map(|chord| chord.to_string()),
            ["Cmd-Space", "Ctrl-Space", "Cmd-Tab"]
        );
        assert_eq!(context_title(&Context::Global), Some("Везде"));
        assert_eq!(context_title(&Context::Navigation), Some("Навигация"));
        assert_eq!(context_title(&Context::Input), Some("Ввод"));
        assert_eq!(context_title(&Context::Panel("p".to_owned())), None);
    }
}
