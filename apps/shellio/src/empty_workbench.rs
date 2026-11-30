//! Пустая рабочая область: вне колонки навигатора панелей нет. На месте центра — значок, «Здесь
//! пока ничего нет» и три действия прототипа. «Терминал» исполняет действие keymap
//! `panel.open.terminal` тем же обработчиком, что клавиша и палитра. «Агент» и «nvim» — плагины
//! следующих фаз: кнопки видны недоступными с объяснением, действия у них нет (ADR-0037,
//! «Пустая рабочая область»).

use shellio_appkit::{EmptyAction, EmptyCard};
use shellio_keymap::{Context, Keymap};

/// Значок, заголовок и пояснение пустой рабочей области (`prototype/js/core/shell.js`).
pub const ICON: &str = "grid";
pub const TITLE: &str = "Здесь пока ничего нет";
pub const HINT: &str = "Откройте терминал или запустите агента. Они появятся в этой зоне.";

/// Действие keymap кнопки «Терминал».
pub const OPEN_TERMINAL: &str = "panel.open.terminal";
/// Объяснения недоступных действий: подсказка и `accessibilityHelp` кнопки.
pub const AGENT_LATER: &str = "Агенты появятся позже";
pub const NVIM_LATER: &str = "Встроенный nvim появится позже";

/// Кнопка пустой рабочей области, по порядку прототипа.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Terminal,
    Agent,
    Nvim,
}

/// Что делает нажатие кнопки.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handled {
    /// Действие keymap по имени: его исполняет общий обработчик действий окна.
    Action(&'static str),
    /// Возможности в этой версии нет: действие не вызывается, причина — в подсказке кнопки.
    Unavailable(&'static str),
}

impl Choice {
    pub const ALL: [Choice; 3] = [Choice::Terminal, Choice::Agent, Choice::Nvim];

    /// Кнопка по номеру действия вида с нуля.
    pub fn at(index: usize) -> Option<Choice> {
        Choice::ALL.get(index).copied()
    }

    /// Подпись кнопки.
    pub fn title(self) -> &'static str {
        match self {
            Choice::Terminal => "Терминал",
            Choice::Agent => "Агент",
            Choice::Nvim => "nvim",
        }
    }

    /// Обработчик кнопки.
    pub fn handle(self) -> Handled {
        match self {
            Choice::Terminal => Handled::Action(OPEN_TERMINAL),
            Choice::Agent => Handled::Unavailable(AGENT_LATER),
            Choice::Nvim => Handled::Unavailable(NVIM_LATER),
        }
    }
}

/// Карточка пустой рабочей области по действующей таблице `keymap`: клавишу несёт только
/// доступное действие — первая последовательность в контекстах `navigation` и `global`, по
/// аккорду на плашку. У недоступного действия привязки нет, плашки тоже.
pub fn card(keymap: &Keymap) -> EmptyCard {
    let contexts = [Context::Navigation, Context::Global];
    let actions = Choice::ALL
        .into_iter()
        .map(|choice| match choice.handle() {
            Handled::Action(name) => EmptyAction {
                title: choice.title().to_owned(),
                keys: keymap
                    .key_for(&contexts, name, None)
                    .map(|sequence| sequence.to_string().split(' ').map(str::to_owned).collect())
                    .unwrap_or_default(),
                unavailable: None,
            },
            Handled::Unavailable(reason) => EmptyAction {
                title: choice.title().to_owned(),
                keys: Vec::new(),
                unavailable: Some(reason.to_owned()),
            },
        })
        .collect();
    EmptyCard {
        icon: ICON,
        title: TITLE.to_owned(),
        hint: HINT.to_owned(),
        actions,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use shellio_core::TERMINAL_PLUGIN;

    use super::*;
    use crate::key_actions::{KeyAction, recognize};
    use crate::keymap_service::Actions;
    use crate::scene::tests::registry;

    fn defaults() -> Keymap {
        let actions = Actions::of(Arc::new(registry()));
        Keymap::defaults(actions.panels()).unwrap()
    }

    /// «Терминал» — действие keymap `panel.open.terminal`: общий обработчик узнаёт в нём открытие
    /// панели заполнителя `terminal`, как у клавиши `Space t` и строки палитры.
    #[test]
    fn terminal_runs_the_keymap_action_that_opens_the_terminal_panel() {
        let Handled::Action(name) = Choice::Terminal.handle() else {
            panic!("«Терминал» доступен");
        };
        assert_eq!(name, OPEN_TERMINAL);
        assert_eq!(
            recognize(&registry(), name, None),
            Some(Ok(KeyAction::Open(TERMINAL_PLUGIN.to_owned())))
        );
        let keymap = defaults();
        let key = keymap.key_for(&[Context::Navigation, Context::Global], name, None);
        assert_eq!(key.map(ToString::to_string).as_deref(), Some("Space t"));
    }

    /// «Агент» действия не вызывает: плагина агентов в этой версии нет, кнопка несёт объяснение.
    #[test]
    fn agent_is_unavailable_with_its_reason() {
        assert_eq!(Choice::Agent.handle(), Handled::Unavailable(AGENT_LATER));
        assert_eq!(AGENT_LATER, "Агенты появятся позже");
    }

    /// «nvim» действия не вызывает: встроенного nvim в этой версии нет, кнопка несёт объяснение.
    #[test]
    fn nvim_is_unavailable_with_its_reason() {
        assert_eq!(Choice::Nvim.handle(), Handled::Unavailable(NVIM_LATER));
        assert_eq!(NVIM_LATER, "Встроенный nvim появится позже");
    }

    /// Карточка: три кнопки по порядку прототипа; клавиша `Space t` двумя плашками у «Терминала»,
    /// недоступные кнопки без плашек и с объяснением в подсказке и AX-help.
    #[test]
    fn card_lists_three_actions_with_the_key_of_the_available_one() {
        let card = card(&defaults());
        assert_eq!((card.icon, card.title.as_str()), (ICON, TITLE));
        assert_eq!(card.hint, HINT);
        let titles: Vec<&str> = card.actions.iter().map(|a| a.title.as_str()).collect();
        assert_eq!(titles, ["Терминал", "Агент", "nvim"]);
        let [terminal, agent, nvim] = &card.actions[..] else {
            panic!("три действия");
        };
        assert_eq!(terminal.keys, ["Space", "t"]);
        assert_eq!(terminal.unavailable, None);
        assert_eq!(terminal.help(), "Space t");
        for (action, reason) in [(agent, AGENT_LATER), (nvim, NVIM_LATER)] {
            assert!(action.keys.is_empty());
            assert_eq!(action.unavailable.as_deref(), Some(reason));
            assert_eq!(action.tooltip(), reason);
            assert_eq!(action.help(), reason);
        }
        assert_eq!(Choice::at(0), Some(Choice::Terminal));
        assert_eq!(Choice::at(2), Some(Choice::Nvim));
        assert_eq!(Choice::at(3), None);
    }

    /// Без привязки в таблице «Терминал» остаётся доступным и плашки не несёт.
    #[test]
    fn terminal_without_a_binding_has_no_key_badge() {
        let actions = Actions::of(Arc::new(registry()));
        let defaults = Keymap::defaults(actions.panels()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("keymap.toml");
        std::fs::write(&path, "[navigation]\n\"<leader>t\" = false\n").unwrap();
        let keymap = crate::keymap_service::load(&defaults, &path, &actions).unwrap();
        assert_eq!(keymap.diagnostics(), []);
        let card = card(&keymap);
        assert!(card.actions[0].keys.is_empty());
        assert_eq!(card.actions[0].unavailable, None);
        assert_eq!(card.actions[0].help(), "Клавиша не назначена");
    }
}
