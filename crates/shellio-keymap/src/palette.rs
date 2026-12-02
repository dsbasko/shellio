//! Выдача палитры (ADR-0010, «Уточнено в P1.6 (планирование): наложения» и «Уточнено в P1.7»):
//! группы источника, категории `Tab` по непустым группам, сужение запросом, порядок групп по
//! лучшему совпадению, предел строк и выбранная строка.
//!
//! Порядок групп и строк без запроса задаёт источник: группы провайдеров поиска в порядке
//! прототипа или две группы P1.6 «Команды» и «Панели».

use std::cmp::Reverse;
use std::collections::HashSet;

use serde::{Serialize, Serializer};
use serde_json::{Value, json};

use crate::fuzzy::score;
use crate::keymap::{Context, Keymap};
use crate::sequence::Sequence;

/// Предел строк выдачи (прототип `overlays.js:221`).
pub const PALETTE_LIMIT: usize = 60;

const SPLIT: &str = "layout.split";

/// Id группы «Команды»: имя категории на проводе (прототип `GROUPS`, `overlays.js:136`).
pub const COMMANDS: &str = "cmd";
/// Id группы «Панели».
pub const PANELS: &str = "panel";

const ALL: &str = "all";

/// Группа выдачи: id — имя её категории на проводе и в CLI, подпись — заголовок группы и плашки
/// категории. Порядок групп задаёт источник.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
pub struct Group {
    pub id: String,
    pub title: String,
}

impl Group {
    pub fn new(id: &str, title: &str) -> Self {
        Self {
            id: id.to_owned(),
            title: title.to_owned(),
        }
    }
}

/// Категория выдачи: «Всё» или одна группа. `Tab` перебирает «Всё» и непустые группы.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Category {
    #[default]
    All,
    Group(String),
}

impl Category {
    /// Имя категории на проводе и в CLI: `all` или id группы — строчные латинские буквы, цифры
    /// и `-`, первой идёт буква.
    pub fn parse(name: &str) -> Option<Self> {
        if name == ALL {
            return Some(Self::All);
        }
        let mut chars = name.chars();
        let head = chars.next()?;
        (head.is_ascii_lowercase()
            && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'))
        .then(|| Self::Group(name.to_owned()))
    }

    pub fn name(&self) -> &str {
        match self {
            Self::All => ALL,
            Self::Group(id) => id,
        }
    }

    fn admits(&self, row: &PaletteRow, typed: bool) -> bool {
        match self {
            Self::All => typed || !row.quiet,
            Self::Group(id) => row.group == *id,
        }
    }
}

impl Serialize for Category {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

/// Ось деления зоны с фокусом: палитра показывает только строку `layout.split` этой оси.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Axis {
    Row,
    Stack,
}

impl Axis {
    pub fn name(self) -> &'static str {
        match self {
            Self::Row => "row",
            Self::Stack => "stack",
        }
    }
}

/// Аргументы строки.
#[derive(Clone, Debug, PartialEq)]
pub enum Args {
    None,
    Fixed(Value),
    /// Аргументы даёт вид панели с фокусом (`resolve_args`): без них строки нет.
    View(Option<Value>),
}

/// Кандидат в строку палитры.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    /// Устойчивый id строки: его называет чтение `ui.overlay`.
    pub id: String,
    /// Значок набора: строка показывает его, id строки его не задаёт.
    pub icon: String,
    pub title: String,
    pub detail: String,
    pub action: String,
    pub args: Args,
    /// Действие, чья привязка подписывает строку, если оно другое (прототип `S.keyFor(id, …)`):
    /// строка темы выполняет `ui.appearance.dark`, а клавиша у `ui.appearance.cycle`.
    pub key_action: Option<String>,
    /// Привычная клавиша: подпись берёт её, пока она назначена, иначе первую из назначенных.
    pub usual: Option<String>,
    /// Строка не показывается в «Всё» без запроса (прототип `near: false` и `QUIET`,
    /// `overlays.js:237`): запрос или категория её группы её находят.
    pub quiet: bool,
}

/// Группа источника со своими кандидатами в порядке выдачи.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub group: Group,
    pub rows: Vec<Candidate>,
}

/// Кандидаты палитры, собранные приложением в момент открытия.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PaletteSource {
    /// Группы в порядке выдачи без запроса. Группы с одним id объединяются в первой из них.
    pub sections: Vec<Section>,
    /// Ось деления зоны с фокусом; без неё строк деления нет.
    pub split_axis: Option<Axis>,
    /// Контексты панели-источника сверху вниз: из них берётся клавиша строки.
    pub contexts: Vec<Context>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PaletteRow {
    pub id: String,
    /// Id группы строки.
    pub group: String,
    pub icon: String,
    pub title: String,
    pub detail: String,
    /// Первая последовательность действия в контекстах источника.
    pub keys: Option<String>,
    pub action: String,
    pub args: Option<Value>,
    #[serde(skip)]
    pub quiet: bool,
}

/// Группа выдачи: номера строк из [`Palette::rows`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewGroup {
    pub group: Group,
    pub rows: Vec<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PaletteView {
    pub groups: Vec<ViewGroup>,
    /// Совпавших строк до предела.
    pub matched: usize,
}

impl PaletteView {
    /// Номера показанных строк по порядку выдачи.
    pub fn flat(&self) -> impl Iterator<Item = usize> + '_ {
        self.groups
            .iter()
            .flat_map(|group| group.rows.iter().copied())
    }

    pub fn len(&self) -> usize {
        self.groups.iter().map(|group| group.rows.len()).sum()
    }

    /// «Ничего не найдено».
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }
}

/// Открытая палитра: группы, строки, запрос, категория и выбор.
#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    groups: Vec<Group>,
    rows: Vec<PaletteRow>,
    query: String,
    category: Category,
    selected: usize,
    view: PaletteView,
}

fn shown(candidate: &Candidate, axis: Option<Axis>) -> Option<Option<Value>> {
    if candidate.title.is_empty() {
        return None;
    }
    let args = match &candidate.args {
        Args::None => None,
        Args::Fixed(args) => Some(args.clone()),
        Args::View(args) => Some(args.clone()?),
    };
    if candidate.action == SPLIT {
        let axis = axis?;
        if args.as_ref() != Some(&json!({ "axis": axis.name() })) {
            return None;
        }
    }
    Some(args)
}

impl Palette {
    pub fn new(source: &PaletteSource, keymap: &Keymap, query: &str, category: Category) -> Self {
        let mut groups: Vec<Group> = Vec::new();
        for section in &source.sections {
            if groups.iter().all(|group| group.id != section.group.id) {
                groups.push(section.group.clone());
            }
        }
        let mut ids = HashSet::new();
        let mut rows = Vec::new();
        for section in &source.sections {
            for candidate in &section.rows {
                let Some(args) = shown(candidate, source.split_axis) else {
                    continue;
                };
                if !ids.insert(candidate.id.as_str()) {
                    continue;
                }
                // Привязка действия, аргументы которого даёт вид, записана без `args`.
                let bound = match candidate.args {
                    Args::View(_) => None,
                    _ => args.as_ref(),
                };
                let key_action = candidate.key_action.as_deref().unwrap_or(&candidate.action);
                let all = keymap.sequences_for(&source.contexts, key_action, bound);
                let usual = candidate
                    .usual
                    .as_deref()
                    .and_then(|text| Sequence::parse(text, keymap.leader()).ok());
                let keys = usual
                    .as_ref()
                    .filter(|usual| all.contains(usual))
                    .or(all.first().copied())
                    .map(ToString::to_string);
                rows.push(PaletteRow {
                    id: candidate.id.clone(),
                    group: section.group.id.clone(),
                    icon: candidate.icon.clone(),
                    title: candidate.title.clone(),
                    detail: candidate.detail.clone(),
                    keys,
                    action: candidate.action.clone(),
                    args,
                    quiet: candidate.quiet,
                });
            }
        }
        let mut palette = Self {
            groups,
            rows,
            query: query.to_owned(),
            category,
            selected: 0,
            view: PaletteView::default(),
        };
        palette.refresh();
        palette
    }

    /// Все строки палитры до запроса и категории.
    pub fn rows(&self) -> &[PaletteRow] {
        &self.rows
    }

    /// Группы источника в порядке выдачи без запроса.
    pub fn groups(&self) -> &[Group] {
        &self.groups
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn category(&self) -> &Category {
        &self.category
    }

    /// Подпись плашки категории: заголовок её группы; у «Всё» плашки нет.
    pub fn category_title(&self) -> Option<&str> {
        match &self.category {
            Category::All => None,
            Category::Group(id) => Some(
                self.groups
                    .iter()
                    .find(|group| group.id == *id)
                    .map_or(id.as_str(), |group| group.title.as_str()),
            ),
        }
    }

    pub fn view(&self) -> &PaletteView {
        &self.view
    }

    /// Номер выбранной строки в выдаче; при пустой выдаче выбора нет.
    pub fn selected(&self) -> Option<usize> {
        (!self.view.is_empty()).then_some(self.selected)
    }

    pub fn selected_row(&self) -> Option<&PaletteRow> {
        let index = self.view.flat().nth(self.selected()?)?;
        self.rows.get(index)
    }

    pub fn set_query(&mut self, query: &str) {
        if self.query != query {
            query.clone_into(&mut self.query);
            self.selected = 0;
            self.refresh();
        }
    }

    pub fn set_category(&mut self, category: Category) {
        self.category = category;
        self.selected = 0;
        self.refresh();
    }

    /// Категории, которые перебирает `Tab`: «Всё» и группы со строками, совпавшими с запросом,
    /// в порядке групп источника. Категория группы без совпадений пуста и пропускается.
    pub fn categories(&self) -> Vec<Category> {
        let scored = self.scored();
        std::iter::once(Category::All)
            .chain(
                self.groups
                    .iter()
                    .filter(|group| {
                        scored
                            .iter()
                            .any(|(index, _)| self.rows[*index].group == group.id)
                    })
                    .map(|group| Category::Group(group.id.clone())),
            )
            .collect()
    }

    pub fn next_category(&mut self) {
        self.step_category(true);
    }

    pub fn prev_category(&mut self) {
        self.step_category(false);
    }

    /// Шаг по кругу «Всё» и групп источника к ближайшей непустой категории. Текущая категория
    /// может быть пустой: шаг идёт от её места в круге.
    fn step_category(&mut self, forward: bool) {
        let open = self.categories();
        let ring: Vec<Category> = std::iter::once(Category::All)
            .chain(
                self.groups
                    .iter()
                    .map(|group| Category::Group(group.id.clone())),
            )
            .collect();
        let at = ring
            .iter()
            .position(|category| *category == self.category)
            .unwrap_or(0);
        let len = ring.len();
        let next = (1..=len)
            .map(|step| {
                if forward {
                    (at + step) % len
                } else {
                    (at + len - step % len) % len
                }
            })
            .map(|index| &ring[index])
            .find(|category| open.contains(category))
            .cloned()
            .unwrap_or_default();
        self.set_category(next);
    }

    pub fn select_next(&mut self) {
        self.selected = (self.selected + 1).min(self.view.len().saturating_sub(1));
    }

    pub fn select_prev(&mut self) {
        self.selected = self.selected.saturating_sub(1);
    }

    /// Выбор строки выдачи по номеру: наведение курсора.
    pub fn select(&mut self, position: usize) {
        if position < self.view.len() {
            self.selected = position;
        }
    }

    /// Строки, совпавшие с запросом, без учёта категории, с оценкой. Без запроса совпадают все
    /// строки с оценкой ноль: стабильная сортировка сохраняет порядок источника.
    fn scored(&self) -> Vec<(usize, i64)> {
        let query = self.query.trim();
        if query.is_empty() {
            return (0..self.rows.len()).map(|index| (index, 0)).collect();
        }
        self.rows
            .iter()
            .enumerate()
            .map(|(index, row)| {
                let text = format!("{} {}", row.title, row.detail);
                (index, i64::from(score(&text, query)))
            })
            .filter(|(_, score)| *score > 0)
            .collect()
    }

    fn refresh(&mut self) {
        let typed = !self.query.trim().is_empty();
        let scored: Vec<(usize, i64)> = self
            .scored()
            .into_iter()
            .filter(|(index, _)| self.category.admits(&self.rows[*index], typed))
            .collect();
        let mut groups: Vec<(ViewGroup, i64)> = self
            .groups
            .iter()
            .filter_map(|group| {
                let mut rows: Vec<(usize, i64)> = scored
                    .iter()
                    .copied()
                    .filter(|(index, _)| self.rows[*index].group == group.id)
                    .collect();
                rows.sort_by_key(|(_, score)| Reverse(*score));
                let best = rows.first()?.1;
                let rows = rows.into_iter().map(|(index, _)| index).collect();
                Some((
                    ViewGroup {
                        group: group.clone(),
                        rows,
                    },
                    best,
                ))
            })
            .collect();
        if typed {
            groups.sort_by_key(|(_, best)| Reverse(*best));
        }
        let mut left = PALETTE_LIMIT;
        let groups = groups
            .into_iter()
            .filter_map(|(mut group, _)| {
                group.rows.truncate(left);
                left -= group.rows.len();
                (!group.rows.is_empty()).then_some(group)
            })
            .collect();
        self.view = PaletteView {
            groups,
            matched: scored.len(),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chord::Chord;
    use crate::keymap::{Binding, Source};

    fn leader() -> Chord {
        Chord::parse("Space").unwrap()
    }

    fn keymap() -> Keymap {
        let bind = |context: Context, sequence: &str, action: &str, args: Option<Value>| Binding {
            context,
            sequence: Sequence::parse(sequence, leader()).unwrap(),
            action: action.to_owned(),
            args,
            source: Source::Default,
        };
        Keymap::build(
            1,
            leader(),
            vec![
                bind(Context::Global, "Cmd-Alt-t", "ui.appearance.cycle", None),
                bind(Context::Global, "Cmd-j", "layout.toggle.bottom", None),
                bind(Context::Navigation, "Ctrl-\\", "mode.toggle", None),
                bind(
                    Context::Navigation,
                    "Ctrl-w v",
                    SPLIT,
                    Some(json!({"axis": "row"})),
                ),
                bind(
                    Context::Navigation,
                    "Ctrl-w s",
                    SPLIT,
                    Some(json!({"axis": "stack"})),
                ),
                bind(Context::Navigation, "Ctrl-w z", "layout.zoom", None),
                bind(
                    Context::Panel("demo-list".to_owned()),
                    "o",
                    "demo-list.details",
                    None,
                ),
                bind(
                    Context::Panel("demo-native".to_owned()),
                    "s",
                    "demo-native.set",
                    None,
                ),
            ],
            Vec::new(),
        )
        .unwrap()
    }

    fn cand(id: &str, title: &str, detail: &str, action: &str) -> Candidate {
        Candidate {
            id: id.to_owned(),
            icon: "cmd".to_owned(),
            title: title.to_owned(),
            detail: detail.to_owned(),
            action: action.to_owned(),
            args: Args::None,
            key_action: None,
            usual: None,
            quiet: false,
        }
    }

    /// Кандидаты двух групп P1.6 по спискам источника приложения.
    #[derive(Default)]
    struct Lists {
        pinned: Vec<Candidate>,
        panel: Vec<Candidate>,
        commands: Vec<Candidate>,
        open: Vec<Candidate>,
        plugins: Vec<Candidate>,
    }

    impl Lists {
        fn sections(self) -> Vec<Section> {
            vec![
                Section {
                    group: commands(),
                    rows: [self.pinned, self.panel, self.commands].concat(),
                },
                Section {
                    group: panels(),
                    rows: [self.open, self.plugins].concat(),
                },
            ]
        }
    }

    fn commands() -> Group {
        Group::new(COMMANDS, "Команды")
    }

    fn panels() -> Group {
        Group::new(PANELS, "Панели")
    }

    fn cmd() -> Category {
        Category::Group(COMMANDS.to_owned())
    }

    fn panel() -> Category {
        Category::Group(PANELS.to_owned())
    }

    fn split(axis: &str, title: &str) -> Candidate {
        Candidate {
            args: Args::Fixed(json!({ "axis": axis })),
            ..cand(&format!("split.{axis}"), title, "панели", SPLIT)
        }
    }

    fn source() -> PaletteSource {
        PaletteSource {
            sections: lists().sections(),
            split_axis: Some(Axis::Row),
            contexts: Keymap::contexts(crate::keymap::Mode::Navigation, Some("demo-list")),
        }
    }

    fn lists() -> Lists {
        Lists {
            pinned: vec![
                cand(
                    "mode.toggle",
                    "Режим «Ввод»",
                    "клавиши идут в терминал",
                    "mode.toggle",
                ),
                cand(
                    "ui.appearance.cycle",
                    "Тёмная тема",
                    "оформление",
                    "ui.appearance.cycle",
                ),
                cand(
                    "layout.toggle.bottom",
                    "Скрыть нижнюю зону",
                    "Терминал",
                    "layout.toggle.bottom",
                ),
            ],
            panel: vec![cand(
                "demo-list.details",
                "Подробности строки",
                "в панели «Демо: список»",
                "demo-list.details",
            )],
            commands: vec![
                // Закреплённая команда в остальных не повторяется.
                cand("mode.toggle", "Переключить режим", "", "mode.toggle"),
                split("row", "Разделить зону: части рядом"),
                split("stack", "Разделить зону: части одна над другой"),
                cand("layout.zoom", "Развернуть панель", "панели", "layout.zoom"),
                // Действие без названия в палитру не попадает.
                cand("history.back", "", "", "history.back"),
            ],
            open: vec![
                cand("panel:1", "Демо: список", "панель · центр", "panel.select"),
                cand("panel:2", "Терминал", "панель · снизу", "panel.select"),
            ],
            plugins: vec![
                cand(
                    "open:terminal",
                    "Открыть: Терминал",
                    "новая панель",
                    "panel.open.terminal",
                ),
                cand(
                    "open:demo-native",
                    "Открыть: Демо: поле",
                    "панель",
                    "panel.open.demo-native",
                ),
            ],
        }
    }

    fn ids(palette: &Palette) -> Vec<(String, String)> {
        palette
            .view()
            .flat()
            .map(|index| {
                let row = &palette.rows()[index];
                (row.group.clone(), row.id.clone())
            })
            .collect()
    }

    fn names(palette: &Palette) -> Vec<String> {
        ids(palette).into_iter().map(|(_, id)| id).collect()
    }

    #[test]
    fn empty_query_shows_groups_in_source_order_with_the_first_row_selected() {
        let palette = Palette::new(&source(), &keymap(), "", Category::All);
        assert_eq!(
            names(&palette),
            [
                "mode.toggle",
                "ui.appearance.cycle",
                "layout.toggle.bottom",
                "demo-list.details",
                "split.row",
                "layout.zoom",
                "panel:1",
                "panel:2",
                "open:terminal",
                "open:demo-native",
            ]
        );
        let groups: Vec<Group> = palette
            .view()
            .groups
            .iter()
            .map(|g| g.group.clone())
            .collect();
        assert_eq!(groups, [commands(), panels()]);
        assert_eq!(palette.view().matched, 10);
        assert_eq!(palette.selected(), Some(0));
        assert_eq!(palette.selected_row().unwrap().id, "mode.toggle");
    }

    #[test]
    fn rows_take_their_keys_from_the_source_contexts() {
        let palette = Palette::new(&source(), &keymap(), "", Category::All);
        let key = |id: &str| {
            palette
                .rows()
                .iter()
                .find(|row| row.id == id)
                .unwrap()
                .keys
                .clone()
        };
        assert_eq!(key("ui.appearance.cycle").as_deref(), Some("Cmd-Alt-t"));
        assert_eq!(key("mode.toggle").as_deref(), Some("Ctrl-\\"));
        assert_eq!(key("split.row").as_deref(), Some("Ctrl-w v"));
        assert_eq!(key("demo-list.details").as_deref(), Some("o"));
        assert_eq!(key("panel:1"), None);
        // В `Input` контекстов `navigation` и панели нет: клавиши `Ctrl-w v` строка не получает.
        let input = PaletteSource {
            contexts: Keymap::contexts(crate::keymap::Mode::Input, Some("demo-list")),
            ..source()
        };
        let palette = Palette::new(&input, &keymap(), "", Category::All);
        let row = palette.rows().iter().find(|row| row.id == "split.row");
        assert_eq!(row.unwrap().keys, None);
    }

    #[test]
    fn rows_label_with_the_key_action_and_prefer_the_usual_key() {
        let bind = |context: Context, sequence: &str, action: &str| Binding {
            context,
            sequence: Sequence::parse(sequence, leader()).unwrap(),
            action: action.to_owned(),
            args: None,
            source: Source::Default,
        };
        let keymap = |bindings| Keymap::build(1, leader(), bindings, Vec::new()).unwrap();
        let theme = Candidate {
            key_action: Some("ui.appearance.cycle".to_owned()),
            usual: Some("Cmd-Alt-t".to_owned()),
            ..cand(
                "ui.appearance.cycle",
                "Тёмная тема",
                "оформление",
                "ui.appearance.dark",
            )
        };
        let zone = Candidate {
            usual: Some("Cmd-0".to_owned()),
            ..cand(
                "layout.toggle.navigator",
                "Скрыть навигацию",
                "зоны",
                "layout.toggle.navigator",
            )
        };
        let source = PaletteSource {
            sections: Lists {
                pinned: vec![theme, zone],
                ..Lists::default()
            }
            .sections(),
            contexts: Keymap::contexts(crate::keymap::Mode::Navigation, None),
            ..PaletteSource::default()
        };
        let keys = |keymap: &Keymap| -> Vec<Option<String>> {
            Palette::new(&source, keymap, "", Category::All)
                .rows()
                .iter()
                .map(|row| row.keys.clone())
                .collect()
        };
        // Привычная клавиша назначена: подпись — она, хотя короче её нет.
        let defaults = keymap(vec![
            bind(Context::Navigation, "Space z h", "layout.toggle.navigator"),
            bind(Context::Global, "Cmd-0", "layout.toggle.navigator"),
            bind(Context::Global, "Cmd-Alt-t", "ui.appearance.cycle"),
            bind(Context::Global, "Cmd-Alt-d", "ui.appearance.dark"),
        ]);
        assert_eq!(
            keys(&defaults),
            [Some("Cmd-Alt-t".to_owned()), Some("Cmd-0".to_owned())]
        );
        // Привычная снята: первая из назначенных.
        let remapped = keymap(vec![
            bind(Context::Navigation, "Space z h", "layout.toggle.navigator"),
            bind(Context::Global, "Cmd-Alt-y", "ui.appearance.cycle"),
        ]);
        assert_eq!(
            keys(&remapped),
            [Some("Cmd-Alt-y".to_owned()), Some("Space z h".to_owned())]
        );
    }

    #[test]
    fn categories_cycle_and_narrow_to_their_group() {
        assert_eq!(Category::parse("cmd"), Some(cmd()));
        assert_eq!(Category::parse("panel"), Some(panel()));
        assert_eq!(Category::parse("all"), Some(Category::All));
        assert_eq!(
            Category::parse("demo-2"),
            Some(Category::Group("demo-2".to_owned()))
        );
        for bad in ["", "Команды", "2d", "cmd ", "a_b"] {
            assert_eq!(Category::parse(bad), None, "{bad}");
        }
        assert_eq!(serde_json::to_value(panel()).unwrap(), json!("panel"));
        assert_eq!(serde_json::to_value(Category::All).unwrap(), json!("all"));

        let mut palette = Palette::new(&source(), &keymap(), "", Category::All);
        palette.select_next();
        assert_eq!(palette.category_title(), None);
        palette.next_category();
        assert_eq!(*palette.category(), cmd());
        assert_eq!(palette.category_title(), Some("Команды"));
        assert_eq!(palette.selected(), Some(0));
        assert!(ids(&palette).iter().all(|(group, _)| group == COMMANDS));
        palette.next_category();
        assert_eq!(
            names(&palette),
            ["panel:1", "panel:2", "open:terminal", "open:demo-native"]
        );
        palette.next_category();
        assert_eq!(*palette.category(), Category::All);
        palette.prev_category();
        assert_eq!(*palette.category(), panel());
        palette.prev_category();
        palette.prev_category();
        assert_eq!(*palette.category(), Category::All);
        let opened = Palette::new(&source(), &keymap(), "", panel());
        assert_eq!(opened.view().groups.len(), 1);
    }

    #[test]
    fn query_narrows_scores_and_orders_groups_by_their_best_row() {
        let mut palette = Palette::new(&source(), &keymap(), "", Category::All);
        palette.select_next();
        palette.set_query("терминал");
        assert_eq!(palette.selected(), Some(0));
        // «Терминал» — начало названия панели: панели идут первыми, внутри группы строки по
        // убыванию оценки (подстрока ближе к началу — выше).
        assert_eq!(
            ids(&palette),
            [
                (PANELS.to_owned(), "panel:2".to_owned()),
                (PANELS.to_owned(), "open:terminal".to_owned()),
                (COMMANDS.to_owned(), "layout.toggle.bottom".to_owned()),
                (COMMANDS.to_owned(), "mode.toggle".to_owned()),
            ]
        );
        // Пробелы вокруг запроса не учитываются, повтор того же запроса выбор не сбрасывает.
        palette.select_next();
        palette.set_query("терминал");
        assert_eq!(palette.selected(), Some(1));
        palette.set_query("  тёмная ");
        assert_eq!(names(&palette), ["ui.appearance.cycle"]);
        palette.set_query("Открыть");
        assert_eq!(names(&palette), ["open:terminal", "open:demo-native"]);
        palette.set_category(cmd());
        assert!(palette.view().is_empty());
    }

    #[test]
    fn empty_result_has_no_rows_and_no_selection() {
        let mut palette = Palette::new(&source(), &keymap(), "нет такого", Category::All);
        assert!(palette.view().is_empty());
        assert_eq!(palette.view().len(), 0);
        assert_eq!(palette.view().matched, 0);
        assert_eq!(palette.selected(), None);
        assert_eq!(palette.selected_row(), None);
        palette.select_next();
        palette.select_prev();
        palette.select(0);
        assert_eq!(palette.selected(), None);
        let empty = Palette::new(&PaletteSource::default(), &keymap(), "", Category::All);
        assert!(empty.view().is_empty());
    }

    #[test]
    fn selection_moves_within_the_view() {
        let mut palette = Palette::new(&source(), &keymap(), "", panel());
        palette.select_prev();
        assert_eq!(palette.selected(), Some(0));
        for _ in 0..10 {
            palette.select_next();
        }
        assert_eq!(palette.selected(), Some(3));
        assert_eq!(palette.selected_row().unwrap().id, "open:demo-native");
        palette.select_prev();
        assert_eq!(palette.selected_row().unwrap().id, "open:terminal");
        palette.select(1);
        assert_eq!(palette.selected_row().unwrap().id, "panel:2");
        palette.select(9);
        assert_eq!(palette.selected(), Some(1));
    }

    #[test]
    fn the_limit_spans_groups_in_view_order() {
        let many = |prefix: &str, count: usize| -> Vec<Candidate> {
            (0..count)
                .map(|n| cand(&format!("{prefix}{n}"), &format!("{prefix} {n}"), "", "x"))
                .collect()
        };
        let source = PaletteSource {
            sections: Lists {
                commands: many("команда", 50),
                plugins: many("панель", 30),
                ..Lists::default()
            }
            .sections(),
            ..PaletteSource::default()
        };
        let palette = Palette::new(&source, &keymap(), "", Category::All);
        assert_eq!(palette.view().len(), PALETTE_LIMIT);
        assert_eq!(palette.view().matched, 80);
        let sizes: Vec<usize> = palette.view().groups.iter().map(|g| g.rows.len()).collect();
        assert_eq!(sizes, [50, 10]);
        let filled = PaletteSource {
            sections: Lists {
                commands: many("команда", 70),
                plugins: many("панель", 5),
                ..Lists::default()
            }
            .sections(),
            ..PaletteSource::default()
        };
        let palette = Palette::new(&filled, &keymap(), "", Category::All);
        // Группа, которой не досталось строк, не показывается.
        assert_eq!(palette.view().groups.len(), 1);
        assert_eq!(palette.view().len(), PALETTE_LIMIT);
        let panels = Palette::new(&filled, &keymap(), "", panel());
        assert_eq!(panels.view().len(), 5);
    }

    #[test]
    fn only_the_split_of_the_focused_zone_axis_is_shown() {
        let split_ids = |axis| {
            let source = PaletteSource {
                split_axis: axis,
                ..source()
            };
            Palette::new(&source, &keymap(), "Разделить", Category::All)
                .rows()
                .iter()
                .filter(|row| row.action == SPLIT)
                .map(|row| row.id.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(split_ids(Some(Axis::Row)), ["split.row"]);
        assert_eq!(split_ids(Some(Axis::Stack)), ["split.stack"]);
        assert_eq!(split_ids(None), Vec::<String>::new());
        // Деление без оси в аргументах не показывается ни при какой оси.
        let bare = PaletteSource {
            sections: Lists {
                commands: vec![cand("split", "Разделить", "", SPLIT)],
                ..lists()
            }
            .sections(),
            ..source()
        };
        let palette = Palette::new(&bare, &keymap(), "", Category::All);
        assert!(palette.rows().iter().all(|row| row.action != SPLIT));
    }

    #[test]
    fn rows_needing_view_args_show_only_with_them() {
        let apply = |args| Candidate {
            args: Args::View(args),
            ..cand(
                "demo-native.set",
                "Применить поле",
                "в панели «Демо: поле»",
                "demo-native.set",
            )
        };
        let without = PaletteSource {
            sections: Lists {
                panel: vec![apply(None)],
                ..lists()
            }
            .sections(),
            ..source()
        };
        let palette = Palette::new(&without, &keymap(), "", Category::All);
        assert!(palette.rows().iter().all(|row| row.id != "demo-native.set"));

        let with = PaletteSource {
            sections: Lists {
                panel: vec![apply(Some(json!({"text": "черновик"})))],
                ..lists()
            }
            .sections(),
            contexts: Keymap::contexts(crate::keymap::Mode::Navigation, Some("demo-native")),
            ..source()
        };
        let palette = Palette::new(&with, &keymap(), "Применить", Category::All);
        let row = palette.selected_row().unwrap();
        assert_eq!(row.id, "demo-native.set");
        assert_eq!(row.args, Some(json!({"text": "черновик"})));
        // Клавиша — привязка действия без `args`, аргументы строки — от вида.
        assert_eq!(row.keys.as_deref(), Some("s"));
        assert_eq!(palette.rows()[0].args, None);
    }

    /// Группы провайдеров мира P1.7 в порядке прототипа: проекты, команды, рабочие области,
    /// воркспейсы, панели и новая группа плагина.
    fn providers() -> PaletteSource {
        let quiet = |candidate: Candidate| Candidate {
            quiet: true,
            ..candidate
        };
        let section = |id: &str, title: &str, rows: Vec<Candidate>| Section {
            group: Group::new(id, title),
            rows,
        };
        PaletteSource {
            sections: vec![
                section(
                    "prj",
                    "Проекты",
                    vec![
                        cand("project:1", "orbit", "3 репозитория", "project.open"),
                        quiet(cand("project:2", "atlas", "1 репозиторий", "project.open")),
                    ],
                ),
                section(
                    COMMANDS,
                    "Команды",
                    vec![cand(
                        "command:layout.zoom",
                        "Развернуть панель",
                        "",
                        "layout.zoom",
                    )],
                ),
                section(
                    "proj",
                    "Рабочие области",
                    vec![cand(
                        "workbench:1",
                        "feature-sso",
                        "orbit",
                        "workbench.open",
                    )],
                ),
                section(
                    "ws",
                    "Воркспейсы",
                    vec![quiet(cand(
                        "workspace:2",
                        "Личное",
                        "перейти в воркспейс",
                        "workspace.focus",
                    ))],
                ),
                section(
                    PANELS,
                    "Панели",
                    vec![cand(
                        "panel:open.terminal",
                        "Открыть: Терминал",
                        "",
                        "panel.open.terminal",
                    )],
                ),
                section(
                    "demo",
                    "Демо",
                    vec![quiet(cand(
                        "demo-list:alpha",
                        "Альфа",
                        "Демо: список",
                        "panel.open.demo-list",
                    ))],
                ),
            ],
            split_axis: None,
            contexts: Keymap::contexts(crate::keymap::Mode::Navigation, None),
        }
    }

    fn group_ids(palette: &Palette) -> Vec<&str> {
        palette
            .view()
            .groups
            .iter()
            .map(|group| group.group.id.as_str())
            .collect()
    }

    #[test]
    fn groups_follow_the_source_and_order_by_their_best_match_under_a_query() {
        let mut palette = Palette::new(&providers(), &keymap(), "", Category::All);
        // Без запроса — порядок источника; тихие строки и пустые группы скрыты.
        assert_eq!(group_ids(&palette), ["prj", "cmd", "proj", "panel"]);
        assert_eq!(
            names(&palette),
            [
                "project:1",
                "command:layout.zoom",
                "workbench:1",
                "panel:open.terminal"
            ]
        );
        assert_eq!(palette.view().matched, 4);
        // Запрос находит тихие строки; группа с лучшим совпадением идёт первой.
        palette.set_query("личное");
        assert_eq!(group_ids(&palette), ["ws"]);
        palette.set_query("Альфа");
        assert_eq!(group_ids(&palette), ["demo"]);
        palette.set_query("feature");
        assert_eq!(group_ids(&palette), ["proj"]);
        palette.set_query("orbit");
        assert_eq!(group_ids(&palette), ["prj", "proj"]);
        palette.set_query("откр");
        assert_eq!(group_ids(&palette), ["panel"]);
        // Порядок групп по совпадению, а не по источнику: «Развернуть» — начало названия
        // команды, в «Демо» то же слово стоит в подписи.
        let mut source = providers();
        source.sections[5].rows.push(cand(
            "demo-list:beta",
            "Бета",
            "развернуть демо",
            "panel.open.demo-list",
        ));
        source.sections[0].rows.push(cand(
            "project:3",
            "Развернуть-тест",
            "1 репозиторий",
            "project.open",
        ));
        let palette = Palette::new(&source, &keymap(), "развернуть", Category::All);
        let best: Vec<_> = palette
            .view()
            .groups
            .iter()
            .map(|group| {
                let text = |index: &usize| {
                    let row = &palette.rows()[*index];
                    i64::from(score(
                        &format!("{} {}", row.title, row.detail),
                        "развернуть",
                    ))
                };
                group.rows.iter().map(text).max().unwrap()
            })
            .collect();
        assert_eq!(group_ids(&palette).len(), 3);
        assert!(best.windows(2).all(|pair| pair[0] >= pair[1]), "{best:?}");
        assert_eq!(group_ids(&palette)[2], "demo");
    }

    #[test]
    fn tab_steps_over_the_categories_with_matches() {
        let mut palette = Palette::new(&providers(), &keymap(), "", Category::All);
        let all: Vec<String> = palette
            .categories()
            .iter()
            .map(|category| category.name().to_owned())
            .collect();
        // Без запроса непусты все группы, в том числе группы одних тихих строк.
        assert_eq!(all, ["all", "prj", "cmd", "proj", "ws", "panel", "demo"]);
        let mut seen = Vec::new();
        for _ in 0..7 {
            palette.next_category();
            seen.push(palette.category().name().to_owned());
        }
        assert_eq!(seen, ["prj", "cmd", "proj", "ws", "panel", "demo", "all"]);
        palette.prev_category();
        assert_eq!(palette.category().name(), "demo");
        // Под запросом `Tab` пропускает группы без совпадений: «развернуть» есть только у команд.
        palette.set_category(Category::All);
        palette.set_query("развернуть");
        palette.next_category();
        assert_eq!(*palette.category(), cmd());
        assert_eq!(names(&palette), ["command:layout.zoom"]);
        palette.next_category();
        assert_eq!(*palette.category(), Category::All);
        palette.prev_category();
        assert_eq!(*palette.category(), cmd());
        // Категория, ставшая пустой после нового запроса, остаётся до шага, шаг идёт от её места.
        palette.set_query("orbit");
        assert!(palette.view().is_empty());
        palette.next_category();
        assert_eq!(palette.category().name(), "proj");
        palette.prev_category();
        assert_eq!(palette.category().name(), "prj");
        palette.prev_category();
        assert_eq!(*palette.category(), Category::All);
        // Категория группы, которой у палитры нет, пуста; шаг идёт как от «Всё».
        palette.set_category(Category::Group("files".to_owned()));
        assert!(palette.view().is_empty());
        assert_eq!(palette.category_title(), Some("files"));
        palette.next_category();
        assert_eq!(palette.category().name(), "prj");
    }

    #[test]
    fn sections_of_one_group_merge_in_the_first() {
        let mut source = providers();
        source.sections.push(Section {
            group: Group::new("prj", "Проекты"),
            rows: vec![cand("plugin:prj", "Ещё проект", "", "project.open")],
        });
        let palette = Palette::new(&source, &keymap(), "", Category::All);
        assert_eq!(palette.groups().len(), 6);
        assert_eq!(group_ids(&palette)[0], "prj");
        assert_eq!(
            palette.view().groups[0]
                .rows
                .iter()
                .map(|&index| palette.rows()[index].id.as_str())
                .collect::<Vec<_>>(),
            ["project:1", "plugin:prj"]
        );
    }

    #[test]
    fn rows_serialize_for_the_wire() {
        let palette = Palette::new(&source(), &keymap(), "Разделить", Category::All);
        assert_eq!(
            serde_json::to_value(palette.selected_row().unwrap()).unwrap(),
            json!({
                "id": "split.row",
                "group": "cmd",
                "icon": "cmd",
                "title": "Разделить зону: части рядом",
                "detail": "панели",
                "keys": "Ctrl-w v",
                "action": "layout.split",
                "args": {"axis": "row"},
            })
        );
    }
}
