//! Названия продолжений which-key из общей таблицы названий и целей ([`crate::targets`]): строка
//! без признака which-key скрыта, как `hidden` прототипа (размеры, вкладки, режим и движения
//! списка), действие плагина получает название палитры.

use serde_json::Value;
use shellio_keymap::Binding;
use shellio_plugin_api::Registry;

use crate::targets;

const PANEL_OPEN: &str = "panel.open.";

/// Название продолжения: строка таблицы с признаком which-key, открытие панели плагина реестра
/// (и с `args` из файла) и действие плагина с названием палитры.
pub fn title(binding: &Binding, registry: &Registry) -> Option<String> {
    let action = binding.action.as_str();
    let args: Option<&Value> = binding.args.as_ref();
    let row = targets::find(registry, action, args).or_else(|| {
        action
            .starts_with(PANEL_OPEN)
            .then(|| targets::find(registry, action, None))
            .flatten()
    });
    if let Some(row) = row {
        return row.which_key.then_some(row.title);
    }
    registry
        .iter()
        .map(|plugin| plugin.manifest())
        .flat_map(|manifest| manifest.commands.iter())
        .find(|spec| spec.name == action && !spec.title.is_empty())
        .map(|spec| spec.title.to_owned())
}

#[cfg(test)]
mod tests {
    use shellio_keymap::{Chord, Keymap, Mode, which_key};

    use super::*;

    fn items(prefix: &str) -> Vec<(String, String, bool)> {
        let registry = crate::plugins::registry().unwrap();
        let keymap = Keymap::defaults(&[]).unwrap();
        let pending: Vec<Chord> = prefix
            .split(' ')
            .map(|chord| Chord::parse(chord).unwrap())
            .collect();
        let contexts = Keymap::contexts(Mode::Navigation, Some("terminal"));
        let found = which_key(&keymap, &contexts, &pending, &|binding| {
            title(binding, &registry)
        })
        .unwrap();
        found
            .items
            .into_iter()
            .map(|item| (item.key, item.label, item.group))
            .collect()
    }

    fn row(key: &str, label: &str, group: bool) -> (String, String, bool) {
        (key.to_owned(), label.to_owned(), group)
    }

    #[test]
    fn leader_continuations_follow_the_prototype() {
        assert_eq!(
            items("Space"),
            [
                row("Space", "Поиск и команды", false),
                row("t", "Открыть: Терминал", false),
                row(",", "Открыть: Настройки", false),
                row("w", "Рабочая область", true),
                row("z", "Зоны", true),
                row("W", "Переключить воркспейс", false),
            ]
        );
        assert_eq!(
            items("Space w"),
            [
                row("n", "Новая рабочая область", false),
                row("w", "Переключить проект или рабочую область", false),
            ]
        );
        assert_eq!(
            items("Space z"),
            [
                row("h", "Показать или скрыть навигацию", false),
                row("j", "Показать или скрыть нижнюю зону", false),
                row("l", "Показать или скрыть правую зону", false),
            ]
        );
    }

    #[test]
    fn ctrl_w_continuations_follow_the_prototype_and_hide_sizes() {
        let labels: Vec<(String, String)> = items("Ctrl-w")
            .into_iter()
            .map(|(key, label, group)| {
                assert!(!group);
                (key, label)
            })
            .collect();
        let expected = [
            ("h", "Фокус влево"),
            ("H", "В зону: слева"),
            ("j", "Фокус вниз"),
            ("J", "В зону: снизу"),
            ("k", "Фокус вверх"),
            ("K", "В зону: центр"),
            ("l", "Фокус вправо"),
            ("L", "В зону: справа"),
            ("v", "Разделить зону: части рядом"),
            ("s", "Разделить зону: части одна над другой"),
            ("q", "Закрыть панель"),
            ("o", "Только эта панель"),
            ("=", "Выровнять размеры"),
            ("z", "Развернуть панель"),
        ];
        let expected: Vec<(String, String)> = expected
            .iter()
            .map(|(key, label)| ((*key).to_owned(), (*label).to_owned()))
            .collect();
        assert_eq!(labels, expected);
    }

    #[test]
    fn remapped_continuations_keep_the_title_of_their_action() {
        let registry = crate::plugins::registry().unwrap();
        let file = "[navigation]\n\"Ctrl-w m\" = \"layout.zoom\"\n\"Ctrl-w z\" = false\n\
                    \"<leader>t\" = \"panel.open.demo-list\"\n";
        let any = |_: &shellio_keymap::Context,
                   _: &str,
                   _: Option<&Value>|
         -> Result<(), shellio_keymap::ActionError> { Ok(()) };
        let keymap = Keymap::defaults(&[])
            .unwrap()
            .apply(Some(file), &[], &any)
            .unwrap();
        let contexts = Keymap::contexts(Mode::Navigation, Some("terminal"));
        let found = |prefix: &str| {
            let pending: Vec<Chord> = prefix
                .split(' ')
                .map(|chord| Chord::parse(chord).unwrap())
                .collect();
            which_key(&keymap, &contexts, &pending, &|binding| {
                title(binding, &registry)
            })
            .unwrap()
            .items
            .into_iter()
            .map(|item| (item.key, item.label, item.group))
            .collect::<Vec<_>>()
        };
        let ctrl_w = found("Ctrl-w");
        assert!(ctrl_w.contains(&row("m", "Развернуть панель", false)));
        assert!(ctrl_w.iter().all(|(key, _, _)| key != "z"));
        // Строка файла встаёт после строк таблицы по умолчанию: порядок продолжений — порядок таблицы.
        assert_eq!(
            found("Space"),
            [
                row("Space", "Поиск и команды", false),
                row(",", "Открыть: Настройки", false),
                row("w", "Рабочая область", true),
                row("z", "Зоны", true),
                row("W", "Переключить воркспейс", false),
                row("t", "Открыть: Демо: список", false),
            ]
        );
    }

    #[test]
    fn plugin_commands_use_their_palette_title() {
        let registry = crate::plugins::registry().unwrap();
        let keymap = Keymap::defaults(&[]).unwrap();
        let binding = keymap
            .bindings()
            .iter()
            .find(|binding| binding.action == "palette.open")
            .unwrap();
        let mut set = binding.clone();
        set.action = "demo-native.set".to_owned();
        assert_eq!(title(&set, &registry).as_deref(), Some("Применить поле"));
        set.action = "panel.open.demo-list".to_owned();
        assert_eq!(
            title(&set, &registry).as_deref(),
            Some("Открыть: Демо: список")
        );
        set.action = "panel.open.none".to_owned();
        assert_eq!(title(&set, &registry), None);
        set.action = "layout.grow".to_owned();
        assert_eq!(title(&set, &registry), None);
    }

    /// Названия продолжений до общей таблицы: which-key называет ровно эти цели.
    #[test]
    fn titled_targets_stay_as_before_the_shared_table() {
        let registry = crate::plugins::registry().unwrap();
        let keymap = Keymap::defaults(&[]).unwrap();
        let mut binding = keymap.bindings()[0].clone();
        let mut names: Vec<(String, Option<Value>)> = crate::keymap_service::host_action_names()
            .map(|name| (name.to_owned(), None))
            .collect();
        for axis in ["row", "stack"] {
            names.push((
                "layout.split".to_owned(),
                Some(serde_json::json!({ "axis": axis })),
            ));
        }
        for plugin in registry.iter() {
            names.push((format!("panel.open.{}", plugin.id().as_str()), None));
            names.push((
                format!("panel.open.{}", plugin.id().as_str()),
                Some(serde_json::json!({})),
            ));
            for spec in plugin.manifest().commands {
                names.push((spec.name.to_owned(), None));
            }
        }
        let titled: Vec<(String, Option<Value>, String)> = names
            .into_iter()
            .filter_map(|(action, args)| {
                binding.action = action.clone();
                binding.args = args.clone();
                title(&binding, &registry).map(|title| (action, args, title))
            })
            .collect();
        let row = |action: &str, title: &str| (action.to_owned(), None, title.to_owned());
        let split = |axis: &str, title: &str| {
            (
                "layout.split".to_owned(),
                Some(serde_json::json!({ "axis": axis })),
                title.to_owned(),
            )
        };
        let open = |plugin: &str, title: &str| {
            [
                (format!("panel.open.{plugin}"), None, title.to_owned()),
                (
                    format!("panel.open.{plugin}"),
                    Some(serde_json::json!({})),
                    title.to_owned(),
                ),
            ]
        };
        let mut expected = vec![
            row("app.quit", "Выйти из shellio"),
            row("layout.equal", "Выровнять размеры"),
            row("layout.only", "Только эта панель"),
            row("layout.toggle.bottom", "Показать или скрыть нижнюю зону"),
            row("layout.toggle.navigator", "Показать или скрыть навигацию"),
            row("layout.toggle.side", "Показать или скрыть правую зону"),
            row("layout.zoom", "Развернуть панель"),
            row("mode.toggle", "Переключить режим"),
            row("palette.open", "Поиск и команды"),
            row("panel.close", "Закрыть панель"),
            row("panel.focus.down", "Фокус вниз"),
            row("panel.focus.left", "Фокус влево"),
            row("panel.focus.right", "Фокус вправо"),
            row("panel.focus.up", "Фокус вверх"),
            row("panel.move.down", "В зону: снизу"),
            row("panel.move.left", "В зону: слева"),
            row("panel.move.right", "В зону: справа"),
            row("panel.move.up", "В зону: центр"),
            row("panel.move_part.next", "В соседнюю часть"),
            row("ui.appearance.cycle", "Сменить тему"),
            row("workbench.new", "Новая рабочая область"),
            row(
                "workbench.switcher",
                "Переключить проект или рабочую область",
            ),
            row("workspace.popover", "Переключить воркспейс"),
            split("row", "Разделить зону: части рядом"),
            split("stack", "Разделить зону: части одна над другой"),
        ];
        let mut opens = Vec::new();
        opens.extend(open("terminal", "Открыть: Терминал"));
        opens.extend(open("navigator", "Открыть: Навигатор"));
        opens.extend(open("projects", "Открыть: Все проекты"));
        opens.extend(open("settings", "Открыть: Настройки"));
        opens.extend(open("demo-list", "Открыть: Демо: список"));
        opens.extend(open("demo-native", "Открыть: Демо: поле"));
        expected.extend(opens);
        expected.push(row("demo-native.set", "Применить поле"));
        assert_eq!(titled, expected);
    }
}
