//! Командная строка `:` (ADR-0010, «Уточнено в P1.6 (планирование): наложения»): грамматика
//! прототипа (`overlays.js:488`–`:500`) с `theme system` и нечёткий откат на строки команд
//! палитры. `go` — переход в рабочую область активного воркспейса (план `navigator-panel`).

use crate::fuzzy::score;
use crate::palette::{Axis, Group, PaletteRow};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    Light,
    Dark,
    System,
}

/// Команда грамматики: приложение вызывает обработчик её действия.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CmdlineCommand {
    /// `q`, `close`: закрыть панель с фокусом.
    Close,
    /// `zoom`.
    Zoom,
    /// `vs`, `vsplit` — части рядом, `sp`, `split` — одна над другой.
    Split(Axis),
    /// `theme light|dark|system`.
    Theme(Theme),
}

/// Что выполнить по набранному тексту.
#[derive(Clone, Debug, PartialEq)]
pub enum Cmdline<'a> {
    /// Пустая строка: ничего.
    Empty,
    Command(CmdlineCommand),
    /// `go <текст>`: текст после `go` без пробелов по краям; разбирает его [`go`].
    Go(String),
    /// Лучшая по нечёткому совпадению строка команд палитры.
    Fallback(&'a PaletteRow),
    /// Ни грамматика, ни откат: текст для сообщения в строке статуса.
    Unknown(String),
}

/// Команда грамматики. Лишние слова и неизвестная тема грамматикой не разбираются.
pub fn parse(text: &str) -> Option<CmdlineCommand> {
    let words: Vec<&str> = text.split_whitespace().collect();
    match words.as_slice() {
        ["q" | "close"] => Some(CmdlineCommand::Close),
        ["zoom"] => Some(CmdlineCommand::Zoom),
        ["vs" | "vsplit"] => Some(CmdlineCommand::Split(Axis::Row)),
        ["sp" | "split"] => Some(CmdlineCommand::Split(Axis::Stack)),
        ["theme", "light"] => Some(CmdlineCommand::Theme(Theme::Light)),
        ["theme", "dark"] => Some(CmdlineCommand::Theme(Theme::Dark)),
        ["theme", "system"] => Some(CmdlineCommand::Theme(Theme::System)),
        _ => None,
    }
}

/// Разбор строки `text` с откатом на строки группы «Команды» из `rows` по названию и имени
/// действия; при равной оценке побеждает строка раньше по порядку.
pub fn resolve<'a>(text: &str, rows: &'a [PaletteRow]) -> Cmdline<'a> {
    let text = text.trim();
    if text.is_empty() {
        return Cmdline::Empty;
    }
    if let Some(command) = parse(text) {
        return Cmdline::Command(command);
    }
    if let Some(target) = text
        .strip_prefix("go")
        .filter(|rest| rest.starts_with(char::is_whitespace))
    {
        return Cmdline::Go(target.trim().to_owned());
    }
    let mut best: Option<(u32, &PaletteRow)> = None;
    for row in rows.iter().filter(|row| row.group == Group::Commands) {
        let found = score(&format!("{} {}", row.title, row.action), text);
        if found > 0 && best.is_none_or(|(top, _)| found > top) {
            best = Some((found, row));
        }
    }
    match best {
        Some((_, row)) => Cmdline::Fallback(row),
        None => Cmdline::Unknown(text.to_owned()),
    }
}

/// Рабочая область, в которую ведёт `:go`: id проводной формы, имя и имя её проекта.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GoCandidate {
    pub id: String,
    pub title: String,
    pub project: String,
}

/// Исход `:go` по кандидатам.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Go<'a> {
    /// Ровно одно совпадение.
    Open(&'a GoCandidate),
    /// Несколько совпадений одного шага, лучшие первыми: действия нет.
    Ambiguous(Vec<&'a GoCandidate>),
    /// Совпадений нет ни на одном шаге.
    Missing,
}

/// Сколько вариантов называет сообщение о неоднозначности.
pub const GO_SHOWN: usize = 5;

/// Цель `:go <text>` среди `candidates` по шагам: id, точное имя области, пара
/// «проект/область», нечёткое совпадение по имени области и проекта. Пара сверяется целиком со
/// всеми парами, текст по `/` не делится: имена проекта и области сами могут содержать `/`.
/// Несколько совпадений шага — неоднозначность, следующий шаг тогда не пробуется.
pub fn go<'a>(text: &str, candidates: &'a [GoCandidate]) -> Go<'a> {
    let text = text.trim();
    if text.is_empty() {
        return Go::Missing;
    }
    let exact: [&dyn Fn(&GoCandidate) -> bool; 3] = [
        &|candidate| candidate.id == text,
        &|candidate| candidate.title == text,
        &|candidate| {
            text.strip_prefix(candidate.project.as_str())
                .and_then(|rest| rest.strip_prefix('/'))
                == Some(candidate.title.as_str())
        },
    ];
    for step in exact {
        let found: Vec<&GoCandidate> = candidates.iter().filter(|c| step(c)).collect();
        if let Some(chosen) = settled(found) {
            return chosen;
        }
    }
    let mut scored: Vec<(u32, &GoCandidate)> = candidates
        .iter()
        .map(|c| (score(&format!("{} {}", c.title, c.project), text), c))
        .filter(|(found, _)| *found > 0)
        .collect();
    scored.sort_by_key(|(found, _)| std::cmp::Reverse(*found));
    settled(scored.into_iter().map(|(_, c)| c).collect()).unwrap_or(Go::Missing)
}

fn settled(found: Vec<&GoCandidate>) -> Option<Go<'_>> {
    match found.as_slice() {
        [] => None,
        [one] => Some(Go::Open(one)),
        _ => Some(Go::Ambiguous(found)),
    }
}

/// Сообщение строки статуса о нескольких областях: первые [`GO_SHOWN`] с проектом и id, остаток
/// числом.
pub fn go_ambiguous_message(text: &str, found: &[&GoCandidate]) -> String {
    let shown: Vec<String> = found
        .iter()
        .take(GO_SHOWN)
        .map(|c| format!("{} ({}) — {}", c.title, c.project, c.id))
        .collect();
    let rest = found.len().saturating_sub(GO_SHOWN);
    let more = if rest > 0 {
        format!("; и ещё {rest}")
    } else {
        String::new()
    };
    format!(
        "Несколько рабочих областей «{}»: {}{more}. Выберите: :go <id>",
        text.trim(),
        shown.join("; ")
    )
}

/// Сообщение строки статуса, когда `:go` не нашёл области.
pub fn go_missing_message(text: &str) -> String {
    format!("Нет рабочей области «{}»", text.trim())
}

/// Сообщение строки статуса о неизвестной команде. `key` — запись действующей привязки
/// `palette.open` для показа; без привязки называется команда без клавиши.
pub fn unknown_message(text: &str, key: Option<&str>) -> String {
    match key {
        Some(key) => format!("Неизвестная команда: {text}. Откройте поиск {key}"),
        None => format!("Неизвестная команда: {text}. Откройте поиск"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, group: Group, title: &str, action: &str) -> PaletteRow {
        PaletteRow {
            id: id.to_owned(),
            group,
            icon: "cmd".to_owned(),
            title: title.to_owned(),
            detail: String::new(),
            keys: None,
            action: action.to_owned(),
            args: None,
        }
    }

    fn rows() -> Vec<PaletteRow> {
        vec![
            row(
                "mode.toggle",
                Group::Commands,
                "Режим «Ввод»",
                "mode.toggle",
            ),
            row(
                "ui.appearance.cycle",
                Group::Commands,
                "Тёмная тема",
                "ui.appearance.cycle",
            ),
            row(
                "layout.toggle.bottom",
                Group::Commands,
                "Скрыть нижнюю зону",
                "layout.toggle.bottom",
            ),
            row(
                "layout.equal",
                Group::Commands,
                "Выровнять размеры",
                "layout.equal",
            ),
            row(
                "open:terminal",
                Group::Panels,
                "Открыть: Терминал",
                "panel.open.terminal",
            ),
        ]
    }

    #[test]
    fn grammar_names_the_commands() {
        assert_eq!(parse("q"), Some(CmdlineCommand::Close));
        assert_eq!(parse("close"), Some(CmdlineCommand::Close));
        assert_eq!(parse("zoom"), Some(CmdlineCommand::Zoom));
        assert_eq!(parse("vs"), Some(CmdlineCommand::Split(Axis::Row)));
        assert_eq!(parse("vsplit"), Some(CmdlineCommand::Split(Axis::Row)));
        assert_eq!(parse("sp"), Some(CmdlineCommand::Split(Axis::Stack)));
        assert_eq!(parse("split"), Some(CmdlineCommand::Split(Axis::Stack)));
        assert_eq!(
            parse("theme light"),
            Some(CmdlineCommand::Theme(Theme::Light))
        );
        assert_eq!(
            parse("theme  dark "),
            Some(CmdlineCommand::Theme(Theme::Dark))
        );
        assert_eq!(
            parse("theme system"),
            Some(CmdlineCommand::Theme(Theme::System))
        );
        for text in [
            "",
            "theme",
            "theme blue",
            "q now",
            "zoom 2",
            "go main",
            "Q",
            "vs x",
        ] {
            assert_eq!(parse(text), None, "{text}");
        }
    }

    #[test]
    fn resolve_runs_grammar_then_the_fuzzy_fallback() {
        let rows = rows();
        assert_eq!(resolve("", &rows), Cmdline::Empty);
        assert_eq!(resolve("   ", &rows), Cmdline::Empty);
        assert_eq!(
            resolve(" zoom ", &rows),
            Cmdline::Command(CmdlineCommand::Zoom)
        );
        // Откат идёт по всему тексту, а не по первому слову.
        assert_eq!(resolve("нижнюю зону", &rows), Cmdline::Fallback(&rows[2]));
        assert_eq!(resolve("тёмная", &rows), Cmdline::Fallback(&rows[1]));
        // Имя действия тоже участвует.
        assert_eq!(resolve("layout.equal", &rows), Cmdline::Fallback(&rows[3]));
        // Подстрока ближе к началу выше рассеянного совпадения.
        assert_eq!(resolve("режим", &rows), Cmdline::Fallback(&rows[0]));
        // Строки панелей в откат не входят.
        assert_eq!(
            resolve("терминал", &rows),
            Cmdline::Unknown("терминал".to_owned())
        );
        assert_eq!(
            resolve(" нет такой ", &rows),
            Cmdline::Unknown("нет такой".to_owned())
        );
        assert_eq!(resolve("go main", &[]), Cmdline::Go("main".to_owned()));
        // Имя с пробелами и `/` идёт целиком; `go` без цели и `gopher` — не переход.
        assert_eq!(
            resolve(" go  shellio/feature sso ", &rows),
            Cmdline::Go("shellio/feature sso".to_owned())
        );
        assert_eq!(resolve("go", &[]), Cmdline::Unknown("go".to_owned()));
        assert_eq!(
            resolve("gopher", &[]),
            Cmdline::Unknown("gopher".to_owned())
        );
        assert_eq!(
            resolve("theme blue", &[]),
            Cmdline::Unknown("theme blue".to_owned())
        );
    }

    #[test]
    fn equal_scores_keep_the_earlier_row() {
        let rows = vec![
            row("a", Group::Commands, "Развернуть", "a"),
            row("b", Group::Commands, "Развернуть", "b"),
        ];
        assert_eq!(resolve("развернуть", &rows), Cmdline::Fallback(&rows[0]));
    }

    fn candidate(id: &str, project: &str, title: &str) -> GoCandidate {
        GoCandidate {
            id: id.to_owned(),
            title: title.to_owned(),
            project: project.to_owned(),
        }
    }

    fn opened<'a>(found: &Go<'a>) -> Option<&'a str> {
        match found {
            Go::Open(candidate) => Some(candidate.id.as_str()),
            Go::Ambiguous(_) | Go::Missing => None,
        }
    }

    fn choices<'a>(found: &Go<'a>) -> Vec<&'a str> {
        match found {
            Go::Ambiguous(found) => found.iter().map(|c| c.id.as_str()).collect(),
            Go::Open(_) | Go::Missing => Vec::new(),
        }
    }

    /// Мир строк пункта `cmdline-go`: область с именем ветки, столкновение пар `a` + `b/c` и
    /// `a/b` + `c`, одно имя в двух проектах.
    fn world() -> Vec<GoCandidate> {
        vec![
            candidate("w1", "shellio", "main"),
            candidate("w2", "shellio", "feature/sso"),
            candidate("w3", "feature", "sso"),
            candidate("w4", "a", "b/c"),
            candidate("w5", "a/b", "c"),
            candidate("w6", "notes", "main"),
            candidate("w7", "notes", "drafts"),
        ]
    }

    #[test]
    fn go_takes_the_id_then_the_name_then_the_pair() {
        let world = world();
        assert_eq!(opened(&go("w6", &world)), Some("w6"));
        assert_eq!(opened(&go(" drafts ", &world)), Some("w7"));
        // Имя области с `/` побеждает пару «проект/область» с тем же текстом.
        assert_eq!(opened(&go("feature/sso", &world)), Some("w2"));
        assert_eq!(opened(&go("shellio/main", &world)), Some("w1"));
        assert_eq!(opened(&go("notes/main", &world)), Some("w6"));
        // Точное имя различает регистр; иначе решает нечёткий шаг.
        assert_eq!(opened(&go("Drafts", &world)), Some("w7"));
    }

    #[test]
    fn go_with_an_ambiguous_name_lists_the_choices_without_an_action() {
        let world = world();
        assert_eq!(choices(&go("main", &world)), ["w1", "w6"]);
        // `a` + `b/c` и `a/b` + `c` дают одну пару: ни одна не выбрана.
        assert_eq!(choices(&go("a/b/c", &world)), ["w4", "w5"]);
        // Выбранный id из списка открывает свою область.
        for id in choices(&go("a/b/c", &world)) {
            assert_eq!(opened(&go(id, &world)), Some(id));
        }
        // Нечёткий шаг: все совпавшие, лучшие первыми. Точное имя до него не доходит.
        assert_eq!(choices(&go("feat", &world)), ["w2", "w3"]);
        assert_eq!(opened(&go("sso", &world)), Some("w3"));
        assert_eq!(opened(&go("drf", &world)), Some("w7"));
        assert_eq!(go("нет такой", &world), Go::Missing);
        assert_eq!(go("  ", &world), Go::Missing);
        assert_eq!(go("main", &[]), Go::Missing);
    }

    #[test]
    fn go_messages_name_the_choices_and_their_ids() {
        let world = world();
        let found: Vec<&GoCandidate> = world.iter().take(2).collect();
        assert_eq!(
            go_ambiguous_message(" main ", &found),
            "Несколько рабочих областей «main»: main (shellio) — w1; feature/sso (shellio) — w2. \
             Выберите: :go <id>"
        );
        let all: Vec<&GoCandidate> = world.iter().collect();
        let message = go_ambiguous_message("x", &all);
        assert!(message.contains("c (a/b) — w5; и ещё 2."), "{message}");
        assert!(!message.contains("w6"), "{message}");
        assert_eq!(go_missing_message(" x "), "Нет рабочей области «x»");
    }

    #[test]
    fn unknown_message_names_the_palette_key() {
        assert_eq!(
            unknown_message("нет такой", Some("⌘K")),
            "Неизвестная команда: нет такой. Откройте поиск ⌘K"
        );
        assert_eq!(
            unknown_message("нет такой", None),
            "Неизвестная команда: нет такой. Откройте поиск"
        );
    }
}
