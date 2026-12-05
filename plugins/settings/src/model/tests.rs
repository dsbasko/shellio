use std::collections::HashSet;

use serde_json::json;
use shellio_layout::LayoutMetrics;
use shellio_layout::contract::{Fixture, Outcome, fixtures};
use shellio_plugin_api::{
    DynModel, Entry, KeySourceView, ProjectNode, Registry, SlotKeyView, SlotKeysView, SlotView,
    Step, WorkbenchNode, contract,
};

use super::*;

/// Метрики раскладки для фикстур: плагин от ядра не зависит.
const LAYOUT: LayoutMetrics = LayoutMetrics {
    titlebar: 40,
    tabbar: 34,
    gap: 6,
    line: 1,
    status_bar: 26,
    drop_edge: 24,
    side_pad: 8,
};

/// Модель со скрытым «Оформлением»: раздел, видимая задача которого ещё не пришла.
const HIDDEN: Model = Model {
    appearance: false,
    keys: false,
};
/// Модель с открытым разделом «Клавиши».
const OPEN: Model = Model {
    appearance: true,
    keys: true,
};
/// Модель со скрытым разделом «Клавиши».
const KEYS_HIDDEN: Model = Model {
    appearance: true,
    keys: false,
};

fn shipped() -> DynModel {
    DynModel::new(Model::SHIPPED)
}

fn hidden() -> DynModel {
    DynModel::new(HIDDEN)
}

fn text(state: &State) -> String {
    serde_json::to_string(state).unwrap()
}

fn changed(step: Step) -> State {
    match step {
        Step::Changed(text) => serde_json::from_str(&text).unwrap(),
        Step::Unchanged => panic!("состояние не изменилось"),
    }
}

fn facts() -> Facts {
    Facts {
        settings: SettingsProjection {
            version: 3,
            theme: ThemeView::Light,
            cross_attention: false,
        },
        zones: ZonesProjection {
            left: true,
            right: false,
            bottom: true,
        },
        workbench: Some("shellio / main".to_owned()),
        keymap: KeymapProjection::default(),
    }
}

/// Постоянные строки по порядку.
fn ids(rows: &[Row]) -> Vec<RowId> {
    rows.iter().map(|row| fixed_id(&row.id)).collect()
}

fn fixed_id(key: &RowKey) -> RowId {
    match key {
        RowKey::Fixed(row) => *row,
        RowKey::Target(target) => panic!("цель {target:?} вместо постоянной строки"),
    }
}

/// Постоянная строка курсора.
fn at(state: &State) -> RowId {
    fixed_id(state.row.as_ref().unwrap())
}

/// Намерение строки.
fn ask(row: &Row) -> &Ask {
    match &row.act {
        Act::Ask(ask) => ask,
        Act::Open(section) => panic!("строка открывает раздел {section:?}"),
    }
}

#[test]
fn manifest_is_one_per_app_in_the_center_with_host_lists_and_filter() {
    assert_eq!(
        (MANIFEST.id, MANIFEST.title, MANIFEST.icon),
        ("settings", "Настройки", "gear")
    );
    assert_eq!(MANIFEST.cardinality, Cardinality::PerApp);
    assert_eq!(MANIFEST.default_zone, Zone::Center);
    assert_eq!(MANIFEST.placements, ZoneSet::ALL);
    assert_eq!(
        (MANIFEST.min_size.width, MANIFEST.min_size.height),
        (300.0, 200.0)
    );
    assert_eq!(
        (MANIFEST.list_keys, MANIFEST.filter, MANIFEST.input),
        (true, true, false)
    );
    assert_eq!(MANIFEST.state_version, 1);
    const { assert!(MANIFEST.builtin) };
    let names: Vec<&str> = MANIFEST.commands.iter().map(|spec| spec.name).collect();
    assert_eq!(names, [SECTION, BACK, CURSOR, RECORD, UNBIND, FIND]);
    // Названий нет: в палитру и which-key действия не входят. Движения — клавиши списка хоста,
    // запись и снятие привязки — `r` и `x` прототипа (`settings.js:304`–`:305`), ввод в поле
    // «Найти команду» — `i`: получателя режима `Input` у панели нет.
    assert!(MANIFEST.commands.iter().all(|spec| spec.title.is_empty()));
    let keys: Vec<(&str, &str)> = MANIFEST
        .keymap
        .iter()
        .map(|key| (key.action, key.key))
        .collect();
    assert_eq!(keys, [(RECORD, "r"), (UNBIND, "x"), (FIND, "i")]);
}

#[test]
fn manifest_registers_and_every_example_parses() {
    Registry::build(vec![Entry::new(Model::SHIPPED, VARIANTS)]).unwrap();
    Registry::build(vec![Entry::new(OPEN, VARIANTS)]).unwrap();
    shipped().check_examples().unwrap();
    DynModel::new(OPEN).check_examples().unwrap();
}

#[test]
fn new_panel_starts_in_the_section_list_on_general() {
    let model = shipped();
    let initial = model.init(None).unwrap();
    assert_eq!(
        initial,
        r#"{"section":"general","area":"list","row":"workbench"}"#
    );
    model.check(&initial).unwrap();
    assert_eq!(model.init(Some(json!({}))).unwrap(), initial);
    let opened = shipped()
        .init(Some(json!({"section": "appearance"})))
        .unwrap();
    assert_eq!(opened, text(&State::content(SectionId::Appearance)));
    for args in [
        json!({"section": "agents"}),
        json!({"section": 1}),
        json!({"id": "general"}),
    ] {
        let refusal = model.init(Some(args.clone())).unwrap_err();
        assert_eq!(refusal.reason, Refusal::ARGS_INVALID, "{args}");
    }
}

#[test]
fn appearance_is_hidden_until_the_model_shows_it() {
    assert_eq!(HIDDEN.all_sections(), [SectionId::General]);
    assert_eq!(
        KEYS_HIDDEN.all_sections(),
        [SectionId::General, SectionId::Appearance]
    );
    assert_eq!(Model::SHIPPED.all_sections(), SectionId::ALL);
    let refusal = hidden()
        .init(Some(json!({"section": "appearance"})))
        .unwrap_err();
    assert_eq!(
        (refusal.field.as_str(), refusal.reason.as_str()),
        ("section", SECTION_UNKNOWN)
    );
    let current = text(&State::list(SectionId::General));
    for (name, args) in [
        (SECTION, json!({"id": "appearance"})),
        (
            CURSOR,
            json!({"section": "appearance", "area": "content", "row": "dark"}),
        ),
    ] {
        let refusal = hidden().command(&current, name, Some(args)).unwrap_err();
        assert_eq!(refusal.reason, SECTION_UNKNOWN, "{name}");
    }
    let refusal = hidden()
        .reopen(&current, Some(json!({"section": "appearance"})))
        .unwrap_err();
    assert_eq!(refusal.reason, SECTION_UNKNOWN);
}

#[test]
fn reopen_with_a_section_opens_it_and_without_changes_nothing() {
    let model = shipped();
    let current = text(&State::list(SectionId::General));
    assert_eq!(model.reopen(&current, None).unwrap(), Step::Unchanged);
    assert_eq!(
        model.reopen(&current, Some(json!({}))).unwrap(),
        Step::Unchanged
    );
    let next = changed(
        model
            .reopen(&current, Some(json!({"section": "appearance"})))
            .unwrap(),
    );
    assert_eq!(next, State::content(SectionId::Appearance));
    // Тот же раздел в содержимом: строка под курсором остаётся.
    let deep = State::content(SectionId::Appearance).with_row(RowId::Dark);
    assert_eq!(
        model
            .reopen(&text(&deep), Some(json!({"section": "appearance"})))
            .unwrap(),
        Step::Unchanged
    );
    let listed = deep.back();
    assert_eq!(
        changed(
            model
                .reopen(&text(&listed), Some(json!({"section": "appearance"})))
                .unwrap()
        ),
        deep
    );
}

#[test]
fn section_back_and_cursor_commands_move_the_cursor() {
    let model = shipped();
    let start = text(&State::list(SectionId::General));
    let opened = changed(
        model
            .command(&start, SECTION, Some(json!({"id": "appearance"})))
            .unwrap(),
    );
    assert_eq!(opened, State::content(SectionId::Appearance));
    let back = changed(model.command(&text(&opened), BACK, None).unwrap());
    assert_eq!(
        back,
        State::list(SectionId::Appearance).with_row(RowId::System)
    );
    assert_eq!(
        model.command(&text(&back), BACK, None).unwrap(),
        Step::Unchanged
    );
    let cursor = changed(
        model
            .command(
                &start,
                CURSOR,
                Some(json!({"section": "general", "area": "content", "row": "cross"})),
            )
            .unwrap(),
    );
    assert_eq!(
        cursor,
        State::content(SectionId::General).with_row(RowId::Cross)
    );
    assert_eq!(
        model
            .command(&text(&cursor), CURSOR, Some(cursor.cursor_args()))
            .unwrap(),
        Step::Unchanged
    );
    let refusal = model
        .command(
            &start,
            CURSOR,
            Some(json!({"section": "general", "area": "list", "row": "dark"})),
        )
        .unwrap_err();
    assert_eq!(
        (refusal.field.as_str(), refusal.reason.as_str()),
        ("row", ROW_FOREIGN)
    );
}

impl State {
    fn with_row(self, row: RowId) -> Self {
        Self {
            row: Some(RowKey::Fixed(row)),
            ..self
        }
    }
}

#[test]
fn unknown_actions_and_loose_args_are_refused() {
    let current = text(&State::list(SectionId::General));
    let model = shipped();
    let refusal = model.command(&current, "settings.open", None).unwrap_err();
    assert_eq!(refusal.reason, Refusal::COMMAND_UNKNOWN);
    for (name, args) in [
        (SECTION, None),
        (SECTION, Some(json!({"id": "agents"}))),
        (BACK, Some(json!({"id": "general"}))),
        (
            CURSOR,
            Some(json!({"section": "general", "area": "side", "row": "cross"})),
        ),
        (CURSOR, Some(json!({"section": "general", "row": "cross"}))),
        (
            CURSOR,
            Some(json!({"section": "keys", "area": "content", "query": 1})),
        ),
        (RECORD, Some(json!({"action": "palette.open"}))),
        (UNBIND, Some(json!({"row": 1}))),
        (FIND, Some(json!({"query": "x"}))),
    ] {
        let refusal = model.command(&current, name, args.clone()).unwrap_err();
        assert_eq!(refusal.reason, Refusal::ARGS_INVALID, "{name} {args:?}");
    }
}

#[test]
fn stored_data_must_keep_the_row_in_its_section() {
    let model = shipped();
    for section in SectionId::ALL {
        for &row in section.rows() {
            for area in [Area::List, Area::Content] {
                let state = State {
                    area,
                    ..State::list(section).with_row(row)
                };
                model.check(&text(&state)).unwrap();
            }
        }
    }
    for data in [
        json!({"section": "keys", "area": "list"}),
        json!({"section": "keys", "area": "content", "row": {"action": "layout.zoom"}}),
        json!({"section": "keys", "area": "content", "row": {"action": "layout.split", "args": {"axis": "row"}}, "query": "spl"}),
        json!({"section": "general", "area": "content", "row": "keys", "query": "cmd"}),
    ] {
        model.check(&data.to_string()).unwrap();
    }
    let broken = [
        json!({"section": "general", "area": "list", "row": "dark"}).to_string(),
        json!({"section": "general", "area": "list"}).to_string(),
        json!({"section": "general", "area": "list", "row": "cross", "filter": ""}).to_string(),
        json!({"section": "keys", "area": "list", "row": "cross"}).to_string(),
        json!({"section": "general", "area": "list", "row": {"action": "layout.zoom"}}).to_string(),
        json!({"section": "keys", "area": "list", "row": {"action": "layout.zoom", "x": 1}})
            .to_string(),
        json!({"section": "keys", "area": "list", "row": {"args": {}}}).to_string(),
        json!({"section": "keys", "area": "list", "query": null}).to_string(),
        "null".to_owned(),
    ];
    for data in broken {
        let refusal = model.check(&data).unwrap_err();
        assert_eq!(refusal.reason, Refusal::STATE_CORRUPT, "{data}");
    }
    assert!(model.migrate(0, "null").is_err());
}

#[test]
fn every_row_belongs_to_its_section_and_ids_are_distinct() {
    let mut seen = HashSet::new();
    for section in SectionId::ALL {
        assert_eq!(section.first(), section.rows().first().copied());
        for &row in section.rows() {
            assert_eq!(row.section(), section, "{row:?}");
            assert!(seen.insert(row.id()), "{row:?}");
            // Id строки совпадает с её именем в данных панели.
            assert_eq!(serde_json::to_value(row).unwrap(), json!(row.id()));
        }
        assert_eq!(serde_json::to_value(section).unwrap(), json!(section.id()));
    }
    let titles: Vec<(&str, &str)> = SectionId::ALL
        .iter()
        .map(|section| (section.title(), section.icon()))
        .collect();
    assert_eq!(
        titles,
        [
            ("Общие", "sliders"),
            ("Оформление", "sun"),
            ("Клавиши", "keys")
        ]
    );
}

/// Название, подпись, значок и контрол строки.
type Shown<'a> = (&'a str, Option<&'a str>, Option<&'a str>, Option<Control>);

#[test]
fn general_rows_follow_the_prototype_and_the_projections() {
    let rows = rows(SectionId::General, &facts());
    assert_eq!(
        ids(&rows),
        [
            RowId::Workbench,
            RowId::ZoneLeft,
            RowId::ZoneRight,
            RowId::ZoneBottom,
            RowId::Cross,
            RowId::Keys
        ]
    );
    let shown: Vec<Shown> = rows
        .iter()
        .map(|row| {
            (
                row.title.as_str(),
                row.sub.as_deref(),
                row.icon.as_deref(),
                row.control,
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            (
                "Рабочая область",
                Some("shellio / main"),
                Some("grid"),
                None
            ),
            (
                "Левая зона",
                Some("Показана"),
                None,
                Some(Control::Toggle(true))
            ),
            (
                "Правая зона",
                Some("Скрыта"),
                None,
                Some(Control::Toggle(false))
            ),
            (
                "Нижняя зона",
                Some("Показана"),
                None,
                Some(Control::Toggle(true))
            ),
            (
                "Показывать внимание других воркспейсов",
                Some(CROSS_SUB),
                None,
                Some(Control::Toggle(false)),
            ),
            (
                "Клавиши навигации",
                Some("Настроить команды и последовательности"),
                Some("keys"),
                None
            ),
        ]
    );
    assert_eq!(rows[5].act, Act::Open(SectionId::Keys));
    assert!(rows.iter().all(|row| row.keys.is_none()));
    let asks: Vec<(Intent, Value)> = rows[..5]
        .iter()
        .map(|row| (ask(row).intent, ask(row).args.clone()))
        .collect();
    assert_eq!(
        asks,
        [
            (Intent::WorkbenchSwitcher, json!({})),
            (Intent::LayoutToggleNavigator, json!({})),
            (Intent::LayoutToggleRight, json!({})),
            (Intent::LayoutToggleBottom, json!({})),
            (
                Intent::SettingsSet,
                json!({"key": "workspaces.cross_attention", "value": true}),
            ),
        ]
    );
}

#[test]
fn cross_attention_row_asks_for_the_opposite_value() {
    let mut on = facts();
    on.settings.cross_attention = true;
    let rows = rows(SectionId::General, &on);
    let cross = rows
        .iter()
        .find(|row| row.id == RowKey::Fixed(RowId::Cross))
        .unwrap();
    assert_eq!(cross.control, Some(Control::Toggle(true)));
    assert_eq!(
        ask(cross).args,
        json!({"key": "workspaces.cross_attention", "value": false})
    );
}

#[test]
fn general_has_no_workbench_row_without_a_workbench() {
    let mut away = facts();
    away.workbench = None;
    assert_eq!(
        ids(&rows(SectionId::General, &away)),
        [
            RowId::ZoneLeft,
            RowId::ZoneRight,
            RowId::ZoneBottom,
            RowId::Cross,
            RowId::Keys
        ]
    );
}

#[test]
fn appearance_rows_mark_the_chosen_theme() {
    for (theme, marked) in [
        (ThemeView::System, RowId::System),
        (ThemeView::Light, RowId::Light),
        (ThemeView::Dark, RowId::Dark),
    ] {
        let mut now = facts();
        now.settings.theme = theme;
        let rows = rows(SectionId::Appearance, &now);
        let shown: Vec<(&str, Option<&str>, bool)> = rows
            .iter()
            .map(|row| {
                (
                    row.title.as_str(),
                    row.icon.as_deref(),
                    row.control == Some(Control::Radio(true)),
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                (
                    "Системная тема",
                    Some("appearanceSystem"),
                    marked == RowId::System
                ),
                ("Светлая тема", Some("sun"), marked == RowId::Light),
                ("Тёмная тема", Some("moon"), marked == RowId::Dark),
            ]
        );
        for row in &rows {
            assert_eq!(row.sub, None);
            assert_eq!(ask(row).intent, Intent::SettingsSet);
        }
        let values: Vec<Value> = rows.iter().map(|row| ask(row).args.clone()).collect();
        assert_eq!(
            values,
            ["system", "light", "dark"]
                .map(|value| json!({"key": "appearance.theme", "value": value}))
        );
    }
}

#[test]
fn workbench_label_names_the_project_and_workbench_of_the_route() {
    let project = ProjectNode {
        id: "p".to_owned(),
        title: "shellio".to_owned(),
        list_position: Some(0),
        last_opened_at: None,
        roots: Vec::new(),
        workbenches: vec![
            WorkbenchNode {
                id: "w1".to_owned(),
                title: "main".to_owned(),
            },
            WorkbenchNode {
                id: "w2".to_owned(),
                title: "review".to_owned(),
            },
        ],
    };
    let mut projections = Projections {
        projects: vec![project],
        route: Some(RouteView::Workbench {
            project: "p".to_owned(),
            workbench: "w2".to_owned(),
        }),
        ..Projections::default()
    };
    assert_eq!(
        workbench_label(&projections).as_deref(),
        Some("shellio / review")
    );
    for route in [None, Some(RouteView::Home)] {
        projections.route = route;
        assert_eq!(workbench_label(&projections), None);
    }
    projections.route = Some(RouteView::Workbench {
        project: "p".to_owned(),
        workbench: "gone".to_owned(),
    });
    assert_eq!(workbench_label(&projections), None);
}

#[test]
fn filter_matches_substrings_and_letters_in_order_ignoring_case() {
    assert!(matches("Левая зона", ""));
    assert!(matches("Левая зона", "ЗОН"));
    assert!(matches("Левая зона", "лз"));
    assert!(matches("Оформление", "офрм"));
    assert!(!matches("Левая зона", "зл"));
    assert!(!matches("Общие", "оформ"));
}

#[test]
fn filter_narrows_sections_only_in_the_list_and_rows_always() {
    let model = Model::SHIPPED;
    let facts = facts();
    let list = State::list(SectionId::General);
    let all = SectionId::ALL;
    assert_eq!(model.sections(&list, "оф"), [SectionId::Appearance]);
    assert_eq!(model.sections(&list, ""), all);
    let content = State::content(SectionId::General);
    assert_eq!(model.sections(&content, "оф"), all);
    assert_eq!(
        ids(&model.rows(&content, &facts, "зона")),
        [
            RowId::ZoneLeft,
            RowId::ZoneRight,
            RowId::ZoneBottom,
            RowId::Cross
        ],
        "буквы запроса по порядку есть и в строке внимания"
    );
    // Подпись тоже участвует в выдаче.
    assert_eq!(
        ids(&model.rows(&content, &facts, "скрыта")),
        [RowId::ZoneRight]
    );
    assert_eq!(
        ids(&model.rows(&content, &facts, "shellio /")),
        [RowId::Workbench]
    );
}

#[test]
fn empty_result_names_its_area() {
    let model = Model::SHIPPED;
    let facts = facts();
    let list = State::list(SectionId::General);
    assert_eq!(model.empty(&list, &facts, "", Area::List), None);
    assert_eq!(
        model.empty(&list, &facts, "яяя", Area::List),
        Some(NO_SECTION)
    );
    let content = State::content(SectionId::General);
    assert_eq!(
        model.empty(&content, &facts, "яяя", Area::Content),
        Some(NO_ROWS)
    );
    assert_eq!(model.empty(&content, &facts, "яяя", Area::List), None);
    assert_eq!(model.empty(&content, &facts, "", Area::Content), None);
    assert_eq!(
        (NO_SECTION, NO_ROWS, CLEAR_FILTER),
        ("Раздел не найден", "Ничего не найдено", "Сбросить фильтр")
    );
}

#[test]
fn list_moves_walk_the_sections_and_reset_the_row() {
    let model = KEYS_HIDDEN;
    let facts = facts();
    let at_general = State::list(SectionId::General).with_row(RowId::Cross);
    let down = model.step(&at_general, &facts, "", Move::Down);
    assert_eq!(down, State::list(SectionId::Appearance));
    assert_eq!(
        model.step(&down, &facts, "", Move::Down),
        down,
        "последний раздел"
    );
    assert_eq!(
        model.step(&down, &facts, "", Move::Up),
        State::list(SectionId::General)
    );
    assert_eq!(
        model.step(&down, &facts, "", Move::Top),
        State::list(SectionId::General)
    );
    assert_eq!(model.step(&at_general, &facts, "", Move::Bottom), down);
    assert_eq!(
        model.step(&at_general, &facts, "", Move::PageDown(10)),
        down
    );
    assert_eq!(
        model.step(&down, &facts, "", Move::PageUp(0)),
        State::list(SectionId::General)
    );
    // Раздел курсора не прошёл фильтр: вниз ставит курсор на первый показанный.
    assert_eq!(model.step(&at_general, &facts, "оф", Move::Down), down);
    // Без «Оформления» один раздел: движения курсор не меняют.
    assert_eq!(HIDDEN.step(&at_general, &facts, "", Move::Down), at_general);
    assert_eq!(
        model.step(&at_general, &facts, "яяя", Move::Down),
        at_general
    );
}

#[test]
fn content_moves_walk_the_visible_rows() {
    let model = Model::SHIPPED;
    let facts = facts();
    let start = State::content(SectionId::General);
    let mut state = start.clone();
    let mut walked = vec![at(&state)];
    for _ in 0..6 {
        state = model.step(&state, &facts, "", Move::Down);
        walked.push(at(&state));
    }
    assert_eq!(
        walked,
        [
            RowId::Workbench,
            RowId::ZoneLeft,
            RowId::ZoneRight,
            RowId::ZoneBottom,
            RowId::Cross,
            RowId::Keys,
            RowId::Keys,
        ]
    );
    assert_eq!(
        at(&model.step(&state, &facts, "", Move::Top)),
        RowId::Workbench
    );
    assert_eq!(
        at(&model.step(&start, &facts, "", Move::Bottom)),
        RowId::Keys
    );
    assert_eq!(
        at(&model.step(&state, &facts, "", Move::PageUp(2))),
        RowId::ZoneBottom
    );
    // С фильтром курсор ходит только по выдаче.
    let left = start.with_row(RowId::ZoneLeft);
    assert_eq!(
        at(&model.step(&left, &facts, "зона", Move::Down)),
        RowId::ZoneRight
    );
    assert_eq!(
        at(&model.step(&left, &facts, "зона", Move::Up)),
        RowId::ZoneLeft
    );
}

#[test]
fn refilter_moves_the_cursor_onto_the_result() {
    let model = Model::SHIPPED;
    let facts = facts();
    let list = State::list(SectionId::General);
    assert_eq!(model.refilter(&list, &facts, "общ"), list);
    assert_eq!(
        model.refilter(&list, &facts, "оф"),
        State::list(SectionId::Appearance)
    );
    assert_eq!(
        model.refilter(&list, &facts, "яяя"),
        list,
        "пустая выдача курсор не трогает"
    );
    let cross = State::content(SectionId::General).with_row(RowId::Cross);
    assert_eq!(model.refilter(&cross, &facts, "внимание"), cross);
    assert_eq!(
        at(&model.refilter(&cross, &facts, "левая зона")),
        RowId::ZoneLeft
    );
    assert_eq!(model.refilter(&cross, &facts, "яяя"), cross);
    assert_eq!(model.cursor(&cross, &facts, "левая зона"), None);
    assert_eq!(model.cursor(&cross, &facts, ""), Some(4));
}

#[test]
fn activation_opens_the_section_or_asks_for_the_row() {
    let model = Model::SHIPPED;
    let facts = facts();
    let list = State::list(SectionId::Appearance);
    assert_eq!(
        model.activate(&list, &facts, ""),
        Activation::Cursor(State::content(SectionId::Appearance))
    );
    // Раздел курсора скрыт фильтром: открывается первый показанный.
    assert_eq!(
        model.activate(&list, &facts, "общ"),
        Activation::Cursor(State::content(SectionId::General))
    );
    assert_eq!(model.activate(&list, &facts, "яяя"), Activation::Nothing);
    let right = State::content(SectionId::General).with_row(RowId::ZoneRight);
    assert_eq!(
        model.activate(&right, &facts, ""),
        Activation::Ask(Ask {
            intent: Intent::LayoutToggleRight,
            args: json!({}),
        })
    );
    let dark = State::content(SectionId::Appearance).with_row(RowId::Dark);
    assert_eq!(
        model.activate(&dark, &facts, ""),
        Activation::Ask(Ask {
            intent: Intent::SettingsSet,
            args: json!({"key": "appearance.theme", "value": "dark"}),
        })
    );
    assert_eq!(model.activate(&dark, &facts, "яяя"), Activation::Nothing);
}

#[test]
fn cursor_args_are_the_cursor_command() {
    let state = State::content(SectionId::General).with_row(RowId::ZoneBottom);
    assert_eq!(
        state.cursor_args(),
        json!({"section": "general", "area": "content", "row": "zone-bottom"})
    );
    let from = text(&State::list(SectionId::General));
    assert_eq!(
        changed(
            shipped()
                .command(&from, CURSOR, Some(state.cursor_args()))
                .unwrap()
        ),
        state
    );
}

#[test]
fn layout_puts_columns_from_620_points_in_the_center_and_the_bottom() {
    let of = |zone, width, height| layout(&Geometry::of(zone, width, height));
    for zone in [Zone::Center, Zone::Bottom] {
        assert_eq!(of(zone, 619.0, 400.0).columns, None, "{zone:?}");
        assert_eq!(
            of(zone, 620.0, 400.0).columns,
            Some(SECTIONS_COLUMN),
            "{zone:?}"
        );
        assert_eq!(of(zone, 1099.0, 400.0).columns, Some(180.0), "{zone:?}");
        assert_eq!(
            of(zone, 1100.0, 400.0).columns,
            Some(SECTIONS_COLUMN_WIDE),
            "{zone:?}"
        );
        assert_eq!(of(zone, 1200.0, 400.0).columns, Some(210.0), "{zone:?}");
        // `ShortBar` шириной от 620: колонка 180 и строки обычной высоты.
        assert_eq!(
            of(zone, 1200.0, 200.0),
            Layout {
                columns: Some(180.0),
                tall: false,
            }
        );
        // `min_size` — класс `ShortBar` уже 620 точек: вглубь.
        assert_eq!(of(zone, 300.0, 200.0).columns, None);
        assert_eq!(of(zone, 470.0, 400.0).columns, None, "Narrow");
    }
    for zone in [Zone::Left, Zone::Right] {
        for (width, height) in [
            (300.0, 400.0),
            (700.0, 400.0),
            (1200.0, 600.0),
            (700.0, 200.0),
        ] {
            assert_eq!(of(zone, width, height).columns, None, "{zone:?} {width}");
        }
    }
    for zone in Zone::ALL {
        assert!(of(zone, 700.0, 400.0).tall, "{zone:?}");
        assert!(!of(zone, 700.0, 239.0).tall, "{zone:?}");
    }
}

#[test]
fn regions_show_one_area_deep_and_both_in_columns() {
    let model = shipped();
    let frames = |zone, width, height, state: &State| -> Vec<(&'static str, Rect)> {
        model
            .adapt(&Geometry::of(zone, width, height), &text(state))
            .unwrap()
            .regions
            .into_iter()
            .map(|region| (region.name, region.frame))
            .collect()
    };
    let rect = |x, width| Rect {
        x,
        y: 0.0,
        width,
        height: 400.0,
    };
    let list = State::list(SectionId::General);
    let content = State::content(SectionId::General);
    assert_eq!(
        frames(Zone::Right, 320.0, 400.0, &list),
        [(SECTIONS_REGION, rect(0.0, 320.0))]
    );
    assert_eq!(
        frames(Zone::Right, 320.0, 400.0, &content),
        [(CONTENT_REGION, rect(0.0, 320.0))]
    );
    assert_eq!(
        frames(Zone::Center, 600.0, 400.0, &content),
        [(CONTENT_REGION, rect(0.0, 600.0))]
    );
    for state in [&list, &content] {
        assert_eq!(
            frames(Zone::Center, 800.0, 400.0, state),
            [
                (SECTIONS_REGION, rect(0.0, 180.0)),
                (CONTENT_REGION, rect(181.0, 619.0))
            ]
        );
        assert_eq!(
            frames(Zone::Bottom, 1200.0, 400.0, state),
            [
                (SECTIONS_REGION, rect(0.0, 210.0)),
                (CONTENT_REGION, rect(211.0, 989.0))
            ]
        );
    }
}

/// Тело каждого класса размера не ниже `min_size`.
const SIZES: [(SizeClass, f64, f64); 4] = [
    (SizeClass::Narrow, 300.0, 400.0),
    (SizeClass::Regular, 700.0, 400.0),
    (SizeClass::Wide, 1200.0, 400.0),
    (SizeClass::ShortBar, 700.0, 200.0),
];

/// Таблица плана: варианты зоны в порядке [`SIZES`].
const TABLE: [(Zone, [&str; 4]); 4] = [
    (Zone::Left, [DRILL, DRILL, DRILL, DRILL]),
    (Zone::Right, [DRILL, DRILL, DRILL, DRILL]),
    (Zone::Center, [DRILL, COLUMNS, COLUMNS, BAR]),
    (Zone::Bottom, [DRILL, COLUMNS, COLUMNS, BAR]),
];

#[test]
fn every_zone_and_size_class_gets_the_variant_of_the_table() {
    let model = DynModel::new(OPEN);
    for state in [
        State::list(SectionId::General),
        State::content(SectionId::Appearance),
        State::list(SectionId::Keys),
        State::content(SectionId::Keys),
    ] {
        for (zone, variants) in TABLE {
            for ((size, width, height), expected) in SIZES.into_iter().zip(variants) {
                let geometry = Geometry::of(zone, width, height);
                assert_eq!(geometry.size, size, "{zone:?}");
                let presentation = model.adapt(&geometry, &text(&state)).unwrap();
                assert_eq!(presentation.variant, expected, "{zone:?} {size:?}");
                assert_eq!(VARIANTS.get(zone, size), expected, "{zone:?} {size:?}");
                assert_eq!(
                    contract::judge(&presentation, &geometry, &MANIFEST, expected),
                    Ok(()),
                    "{zone:?} {size:?}"
                );
                let reach: Vec<(&str, Via)> = presentation
                    .reach
                    .iter()
                    .map(|reach| (reach.action, reach.via))
                    .collect();
                // Строка раздела вглубь из списка разделов достижима раскрытием раздела.
                let row = if layout(&geometry).columns.is_some() || state.area == Area::Content {
                    Via::Direct
                } else {
                    Via::Drill
                };
                assert_eq!(
                    reach,
                    [
                        (SECTION, Via::Direct),
                        (BACK, Via::Direct),
                        (CURSOR, Via::Direct),
                        (RECORD, row),
                        (UNBIND, row),
                        (FIND, row),
                    ]
                );
            }
        }
    }
}

#[test]
fn layout_fixtures_and_all_sixteen_pairs_pass_the_contract() {
    let mut all = fixtures(&LAYOUT);
    let from_layout = all.len();
    for zone in Zone::ALL {
        for (_, width, height) in SIZES {
            all.push(Fixture {
                name: "pair",
                geometry: Geometry::of(zone, width, height),
            });
        }
    }
    for model in [hidden(), shipped(), DynModel::new(OPEN)] {
        for state in [
            State::list(SectionId::General),
            State::content(SectionId::General).with_row(RowId::Cross),
            State::content(SectionId::Keys),
        ] {
            let report = contract::check(&model, &text(&state), &all, &VARIANTS);
            assert!(report.passed(), "{state:?}\n{report}");
            for entry in &report.entries {
                let fits = MANIFEST
                    .min_size
                    .admits(entry.geometry.width, entry.geometry.height);
                let expected = if fits {
                    Outcome::Adapted
                } else {
                    Outcome::Stub
                };
                assert_eq!(entry.outcome, expected, "{}", entry.fixture);
            }
            let adapted: HashSet<(Zone, SizeClass)> = report
                .entries
                .iter()
                .filter(|entry| entry.outcome == Outcome::Adapted)
                .map(|entry| (entry.geometry.zone, entry.geometry.size))
                .collect();
            assert_eq!(adapted.len(), 16, "{adapted:?}");
            for zone in Zone::ALL {
                let reached = report.entries[..from_layout]
                    .iter()
                    .any(|entry| entry.geometry.zone == zone && entry.outcome == Outcome::Adapted);
                assert!(reached, "{zone:?}");
            }
        }
    }
}

#[test]
fn body_at_min_size_is_adapted_and_a_point_less_is_the_stub() {
    let MinSize { width, height } = MANIFEST.min_size;
    let model = shipped();
    let data = model.init(None).unwrap();
    for zone in Zone::ALL {
        let cases = [
            Fixture {
                name: "min-size",
                geometry: Geometry::of(zone, width, height),
            },
            Fixture {
                name: "narrower",
                geometry: Geometry::of(zone, width - 1.0, height),
            },
            Fixture {
                name: "shorter",
                geometry: Geometry::of(zone, width, height - 1.0),
            },
        ];
        let report = contract::check(&model, &data, &cases, &VARIANTS);
        let outcomes: Vec<&Outcome> = report.entries.iter().map(|entry| &entry.outcome).collect();
        assert_eq!(
            outcomes,
            [&Outcome::Adapted, &Outcome::Stub, &Outcome::Stub],
            "{zone:?}\n{report}"
        );
        // Ровно `min_size` — `ShortBar` уже 620 точек: вглубь, строки обычной высоты.
        let geometry = cases[0].geometry;
        assert_eq!(
            layout(&geometry),
            Layout {
                columns: None,
                tall: false,
            }
        );
    }
}

fn slot(slot: SlotView, sequences: &[&str]) -> SlotKeysView {
    SlotKeysView {
        slot,
        keys: sequences
            .iter()
            .map(|sequence| SlotKeyView {
                sequence: (*sequence).to_owned(),
                source: KeySourceView::Default,
            })
            .collect(),
    }
}

fn editor_row(
    action: &str,
    args: Option<Value>,
    title: &str,
    group: Option<&str>,
    icon: &str,
    slots: [&[&str]; 3],
) -> EditorRowView {
    let [global, navigation, input] = slots;
    EditorRowView {
        action: action.to_owned(),
        args,
        title: title.to_owned(),
        group: group.map(str::to_owned),
        icon: icon.to_owned(),
        slots: vec![
            slot(SlotView::Global, global),
            slot(SlotView::Navigation, navigation),
            slot(SlotView::Input, input),
        ],
    }
}

/// Строки редактора: две цели одного действия с разными `args`, цель без группы с клавишами в двух
/// слотах, цель без клавиш и без значка.
fn keymap() -> KeymapProjection {
    KeymapProjection {
        version: 7,
        rows: vec![
            editor_row(
                "palette.open",
                None,
                "Палитра команд",
                None,
                "search",
                [&["Cmd-k"], &["Space Space"], &[]],
            ),
            editor_row(
                "layout.split",
                Some(json!({"axis": "row"})),
                "Разделить вправо",
                Some("Раскладка"),
                "split",
                [&[], &["Ctrl-w v"], &[]],
            ),
            editor_row(
                "layout.split",
                Some(json!({"axis": "stack"})),
                "Разделить вниз",
                Some("Раскладка"),
                "split",
                [&[], &["Ctrl-w s"], &[]],
            ),
            editor_row(
                "layout.zoom",
                None,
                "Развернуть панель",
                Some("Раскладка"),
                "",
                [&[], &[], &[]],
            ),
        ],
    }
}

fn keyed() -> Facts {
    Facts {
        keymap: keymap(),
        ..facts()
    }
}

fn target(action: &str, args: Option<Value>) -> Target {
    Target {
        action: action.to_owned(),
        args,
    }
}

fn row_ids(rows: &[Row]) -> Vec<String> {
    rows.iter().map(|row| row.id.id()).collect()
}

const PALETTE: &str = "palette.open";
const SPLIT_ROW: &str = r#"layout.split {"axis":"row"}"#;
const SPLIT_STACK: &str = r#"layout.split {"axis":"stack"}"#;
const ZOOM: &str = "layout.zoom";

#[test]
fn keys_section_and_its_general_row_are_hidden_until_the_model_shows_them() {
    let facts = keyed();
    let general = State::content(SectionId::General);
    assert!(!KEYS_HIDDEN.shows(SectionId::Keys));
    assert!(!ids(&KEYS_HIDDEN.rows(&general, &facts, "")).contains(&RowId::Keys));
    assert_eq!(
        ids(&OPEN.rows(&general, &facts, "")).last(),
        Some(&RowId::Keys)
    );
    assert_eq!(OPEN.all_sections().last(), Some(&SectionId::Keys));

    let current = text(&State::list(SectionId::General));
    let refusal = DynModel::new(KEYS_HIDDEN)
        .init(Some(json!({"section": "keys"})))
        .unwrap_err();
    assert_eq!(
        (refusal.field.as_str(), refusal.reason.as_str()),
        ("section", SECTION_UNKNOWN)
    );
    let refusal = DynModel::new(KEYS_HIDDEN)
        .reopen(&current, Some(json!({"section": "keys"})))
        .unwrap_err();
    assert_eq!(refusal.reason, SECTION_UNKNOWN);
    for (name, args) in [
        (SECTION, json!({"id": "keys"})),
        (CURSOR, json!({"section": "keys", "area": "content"})),
    ] {
        let refusal = DynModel::new(KEYS_HIDDEN)
            .command(&current, name, Some(args))
            .unwrap_err();
        assert_eq!(refusal.reason, SECTION_UNKNOWN, "{name}");
    }
    let keys = State::content(SectionId::Keys);
    let open = Layout {
        columns: None,
        tall: true,
    };
    assert_eq!(
        KEYS_HIDDEN.key_ask(&keys, &facts, "", &open, KeyCommand::Unbind),
        None
    );

    let opened = DynModel::new(OPEN)
        .init(Some(json!({"section": "keys"})))
        .unwrap();
    assert_eq!(opened, r#"{"section":"keys","area":"content"}"#);
}

#[test]
fn keys_row_of_general_opens_the_keys_section() {
    let facts = keyed();
    let state = State::content(SectionId::General).with_row(RowId::Keys);
    assert_eq!(
        OPEN.activate(&state, &facts, ""),
        Activation::Cursor(State::content(SectionId::Keys))
    );
    // Запрос поля переход между разделами не снимает.
    let searched = state.find("spl");
    assert_eq!(
        OPEN.activate(&searched, &facts, ""),
        Activation::Cursor(State {
            query: "spl".to_owned(),
            ..State::content(SectionId::Keys)
        })
    );
    // Строку находит и фильтр панели.
    assert_eq!(
        ids(&OPEN.rows(&State::content(SectionId::General), &facts, "навигации")),
        [RowId::Keys]
    );
}

#[test]
fn key_rows_follow_the_projection() {
    let facts = keyed();
    let rows = rows(SectionId::Keys, &facts);
    assert_eq!(row_ids(&rows), [PALETTE, SPLIT_ROW, SPLIT_STACK, ZOOM]);
    let shown: Vec<Shown> = rows
        .iter()
        .map(|row| {
            (
                row.title.as_str(),
                row.sub.as_deref(),
                row.icon.as_deref(),
                row.control,
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            ("Палитра команд", Some("palette.open"), Some("search"), None),
            ("Разделить вправо", Some("Раскладка"), Some("split"), None),
            ("Разделить вниз", Some("Раскладка"), Some("split"), None),
            ("Развернуть панель", Some("Раскладка"), Some(KEY_ICON), None),
        ]
    );
    let keys: Vec<Option<Vec<Vec<String>>>> = rows.iter().map(|row| row.keys.clone()).collect();
    let chords = |sequences: &[&[&str]]| {
        Some(
            sequences
                .iter()
                .map(|chords| chords.iter().map(|chord| (*chord).to_owned()).collect())
                .collect::<Vec<Vec<String>>>(),
        )
    };
    assert_eq!(
        keys,
        [
            chords(&[&["Cmd-k"], &["Space", "Space"]]),
            chords(&[&["Ctrl-w", "v"]]),
            chords(&[&["Ctrl-w", "s"]]),
            chords(&[]),
        ],
        "пустой список — «Не назначено»"
    );
    let asks: Vec<&Ask> = rows.iter().map(ask).collect();
    assert_eq!(
        asks,
        [
            &Ask {
                intent: Intent::KeymapRecord,
                args: json!({"action": "palette.open"}),
            },
            &Ask {
                intent: Intent::KeymapRecord,
                args: json!({"action": "layout.split", "args": {"axis": "row"}}),
            },
            &Ask {
                intent: Intent::KeymapRecord,
                args: json!({"action": "layout.split", "args": {"axis": "stack"}}),
            },
            &Ask {
                intent: Intent::KeymapRecord,
                args: json!({"action": "layout.zoom"}),
            },
        ]
    );
    // Тело цели — то же, что у строки проекции.
    for (row, view) in rows.iter().zip(&facts.keymap.rows) {
        let RowKey::Target(target) = &row.id else {
            panic!("{row:?}");
        };
        assert!(target.is(view));
        assert_eq!(target.body(), view.target_args());
    }
    assert_eq!(
        (QUERY_LABEL, QUERY_PLACEHOLDER, UNBOUND),
        (
            "Найти команду",
            "Название, команда или клавиши",
            "Не назначено"
        )
    );
}

#[test]
fn query_and_panel_filter_narrow_keys_by_title_action_group_and_keys() {
    let facts = keyed();
    let keys = State::content(SectionId::Keys);
    let narrowed =
        |filter: &str, query: &str| row_ids(&OPEN.rows(&keys.find(query), &facts, filter));
    assert_eq!(narrowed("", ""), [PALETTE, SPLIT_ROW, SPLIT_STACK, ZOOM]);
    // Название, имя действия, группа и клавиши.
    assert_eq!(narrowed("", "палитра"), [PALETTE]);
    assert_eq!(narrowed("", "layout.zoom"), [ZOOM]);
    assert_eq!(narrowed("", "раскладка"), [SPLIT_ROW, SPLIT_STACK, ZOOM]);
    assert_eq!(narrowed("", "ctrl-w s"), [SPLIT_STACK]);
    assert_eq!(narrowed("", "space space"), [PALETTE]);
    // Фильтр панели — те же четыре поля, вместе с запросом.
    assert_eq!(narrowed("cmd-k", ""), [PALETTE]);
    assert_eq!(narrowed("раскладка", "вниз"), [SPLIT_STACK]);
    assert_eq!(narrowed("палитра", "вниз"), Vec::<String>::new());
    assert_eq!(
        OPEN.empty(&keys.find("яяя"), &facts, "", Area::Content),
        Some(NO_ROWS)
    );
    // Запрос сужает только раздел «Клавиши».
    let general = State::content(SectionId::General).find("яяя");
    assert_eq!(OPEN.rows(&general, &facts, "").len(), 6);
}

#[test]
fn keys_cursor_is_the_target_and_without_one_the_first_shown_row() {
    let facts = keyed();
    let keys = State::content(SectionId::Keys);
    assert_eq!(keys.row, None);
    assert_eq!(OPEN.cursor(&keys, &facts, ""), Some(0));
    assert_eq!(
        OPEN.current(&keys, &facts, "")
            .map(|row| row.id.id())
            .as_deref(),
        Some(PALETTE)
    );
    // Две строки одного действия — разные строки курсора.
    let down = OPEN.step(&keys, &facts, "", Move::Down);
    assert_eq!(
        down.target(),
        Some(&target("layout.split", Some(json!({"axis": "row"}))))
    );
    let next = OPEN.step(&down, &facts, "", Move::Down);
    assert_eq!(
        next.target(),
        Some(&target("layout.split", Some(json!({"axis": "stack"}))))
    );
    assert_eq!(OPEN.cursor(&next, &facts, ""), Some(2));
    assert_eq!(
        OPEN.step(&next, &facts, "", Move::Bottom).target(),
        Some(&target("layout.zoom", None))
    );
    assert_eq!(
        OPEN.activate(&next, &facts, ""),
        Activation::Ask(Ask {
            intent: Intent::KeymapRecord,
            args: json!({"action": "layout.split", "args": {"axis": "stack"}}),
        })
    );
    // Новый запрос ставит курсор на первую строку выдачи.
    let searched = next.find("раскладка");
    assert_eq!(
        (searched.row.clone(), searched.query.as_str()),
        (None, "раскладка")
    );
    assert_eq!(
        OPEN.current(&searched, &facts, "")
            .map(|row| row.id.id())
            .as_deref(),
        Some(SPLIT_ROW)
    );
    // Цель ушла из снимка: курсор встаёт на первую показанную строку.
    let mut fewer = keyed();
    fewer.keymap.rows.remove(2);
    assert_eq!(OPEN.cursor(&next, &fewer, ""), None);
    assert_eq!(
        OPEN.refilter(&next, &fewer, "").target(),
        Some(&target("palette.open", None))
    );
    // Без строк курсор остаётся.
    let empty = Facts::default();
    assert_eq!(OPEN.cursor(&keys, &empty, ""), None);
    assert_eq!(OPEN.refilter(&keys, &empty, ""), keys);
    assert_eq!(OPEN.step(&keys, &empty, "", Move::Down), keys);
    assert_eq!(OPEN.activate(&keys, &empty, ""), Activation::Nothing);
}

#[test]
fn keys_cursor_and_query_travel_through_the_cursor_command() {
    let model = DynModel::new(OPEN);
    let state = State {
        row: Some(RowKey::Target(target(
            "layout.split",
            Some(json!({"axis": "row"})),
        ))),
        query: "spl".to_owned(),
        ..State::content(SectionId::Keys)
    };
    let args = state.cursor_args();
    assert_eq!(
        args,
        json!({
            "section": "keys",
            "area": "content",
            "row": {"action": "layout.split", "args": {"axis": "row"}},
            "query": "spl",
        })
    );
    let from = text(&State::list(SectionId::General));
    let applied = changed(model.command(&from, CURSOR, Some(args)).unwrap());
    assert_eq!(applied, state);
    assert_eq!(
        text(&applied),
        r#"{"section":"keys","area":"content","row":{"action":"layout.split","args":{"axis":"row"}},"query":"spl"}"#
    );
    // Цель без `args` записывается без них, курсор без строки — без поля строки.
    assert_eq!(
        text(&State {
            row: Some(RowKey::Target(target("layout.zoom", None))),
            ..State::content(SectionId::Keys)
        }),
        r#"{"section":"keys","area":"content","row":{"action":"layout.zoom"}}"#
    );
    assert_eq!(
        State::content(SectionId::Keys).cursor_args(),
        json!({"section": "keys", "area": "content"})
    );
    // Цель вне раздела «Клавиши» и постоянная строка в нём — чужие строки.
    for args in [
        json!({"section": "general", "area": "content", "row": {"action": "layout.zoom"}}),
        json!({"section": "keys", "area": "content", "row": "cross"}),
        json!({"section": "general", "area": "content"}),
    ] {
        let refusal = model
            .command(&from, CURSOR, Some(args.clone()))
            .unwrap_err();
        assert_eq!(
            (refusal.field.as_str(), refusal.reason.as_str()),
            ("row", ROW_FOREIGN),
            "{args}"
        );
    }
}

#[test]
fn stored_data_of_version_one_reads_and_writes_unchanged() {
    for data in [
        r#"{"section":"general","area":"list","row":"workbench"}"#,
        r#"{"section":"appearance","area":"content","row":"dark"}"#,
    ] {
        let state: State = serde_json::from_str(data).unwrap();
        assert_eq!(state.query, "");
        assert_eq!(text(&state), data);
        shipped().check(data).unwrap();
    }
}

#[test]
fn record_and_unbind_ask_for_the_row_under_the_cursor_only_in_the_keys_section() {
    let facts = keyed();
    let deep = Layout {
        columns: None,
        tall: true,
    };
    let columns = Layout {
        columns: Some(SECTIONS_COLUMN),
        tall: true,
    };
    let keys = OPEN.step(&State::content(SectionId::Keys), &facts, "", Move::Down);
    let split = json!({"action": "layout.split", "args": {"axis": "row"}});
    for (command, intent) in [
        (KeyCommand::Record, Intent::KeymapRecord),
        (KeyCommand::Unbind, Intent::KeymapUnbind),
    ] {
        assert_eq!(
            OPEN.key_ask(&keys, &facts, "", &deep, command),
            Some(KeyAsk {
                ask: Ask {
                    intent,
                    args: split.clone(),
                },
                title: "Разделить вправо".to_owned(),
            }),
            "{command:?}"
        );
        // Список разделов вглубь: содержимое не видно, клавиша не действует.
        assert_eq!(OPEN.key_ask(&keys.back(), &facts, "", &deep, command), None);
        // В колонках содержимое видно и из списка разделов.
        assert!(
            OPEN.key_ask(&keys.back(), &facts, "", &columns, command)
                .is_some()
        );
        // Другой раздел и пустая выдача.
        for other in [
            State::content(SectionId::General),
            State::content(SectionId::Appearance),
        ] {
            assert_eq!(OPEN.key_ask(&other, &facts, "", &columns, command), None);
        }
        assert_eq!(OPEN.key_ask(&keys, &facts, "яяя", &deep, command), None);
    }
    // Курсор без строки — первая показанная.
    assert_eq!(
        OPEN.key_ask(
            &State::content(SectionId::Keys).find("развернуть"),
            &facts,
            "",
            &deep,
            KeyCommand::Unbind
        )
        .map(|asked| (asked.ask.args, asked.title)),
        Some((
            json!({"action": "layout.zoom"}),
            "Развернуть панель".to_owned()
        ))
    );
    assert_eq!(KeyCommand::of(RECORD), Some(KeyCommand::Record));
    assert_eq!(KeyCommand::of(UNBIND), Some(KeyCommand::Unbind));
    assert_eq!(KeyCommand::of(CURSOR), None);
    assert_eq!(KeyCommand::of(FIND), None);
    assert!([RECORD, UNBIND, FIND].into_iter().all(keys_action));
    assert!(![SECTION, BACK, CURSOR].into_iter().any(keys_action));
    // Данным панели действия не адресованы: цель и поле знает только вид.
    let current = text(&keys);
    for name in [RECORD, UNBIND, FIND] {
        let refusal = DynModel::new(OPEN)
            .command(&current, name, None)
            .unwrap_err();
        assert_eq!(
            (refusal.field.as_str(), refusal.reason.as_str()),
            ("name", VIEW_ACTION),
            "{name}"
        );
    }
}

#[test]
fn notice_leaves_with_the_next_keymap_change_the_section_and_close() {
    let before = KeymapProjection::default();
    let after = keymap();
    let mut notice = Notice::default();
    assert_eq!(notice.text(), None);
    // Снимок пришёл раньше исхода: сообщение после него остаётся.
    notice.show(unbound_notice("Развернуть панель"));
    assert_eq!(
        notice.text(),
        Some("Привязка команды «Развернуть панель» снята.")
    );
    notice.keymap(&after, &after.clone());
    assert!(notice.text().is_some(), "повтор того же снимка");
    notice.cursor(&State::content(SectionId::Keys).find("spl"));
    assert!(notice.text().is_some(), "курсор и запрос внутри раздела");
    notice.keymap(&before, &after);
    assert_eq!(notice.text(), None, "следующее изменение таблицы");

    notice.show("Команда «Палитра команд»: Cmd-y. Привязка уже действует.");
    notice.cursor(&State::content(SectionId::General));
    assert_eq!(notice.text(), None, "уход из раздела");

    notice.show("снята");
    notice.dismiss();
    assert_eq!(notice.text(), None);
    assert_eq!((NOTICE_TITLE, NOTICE_DISMISS), ("Сохранено", "Закрыть"));
}
