//! Ядро режима сверки: паспорт репозитория против дерева продукта. Годное дерево продукта
//! строится зеркалом паспорта, отрицательные случаи — правкой годного дерева.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use shellio_conformance::fields::{Field, is_ring};
use shellio_conformance::mask::{ICON_FG, Mask, PixelClip, backdrop};
use shellio_conformance::passport::{Element, Passport};
use shellio_conformance::registry::Registry;
use shellio_e2e::conform::{
    BUNDLED_FONTS, Cover, Mismatch, Product, Report, Snapshot, SnapshotKind, Staged, Tolerances,
    aligned_coverage, coverage, free_strip, judge, product_backdrop, product_mask, sheet_veil,
    snapshot_stage, visible_part,
};
use shellio_e2e::css::Rgb;

const TOLERANCES: Tolerances = Tolerances {
    text_width: 1.25,
    mask_coverage: 0.9,
};

/// Доля затемнения sheet для стадии снимка в тестах: светлые ячейки `tokens.css`.
const SCRIM: f64 = 0.22;

const CELLS: [&str; 4] = ["light-normal", "light-high", "dark-normal", "dark-high"];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn passport(state: &str, cell: &str) -> Passport {
    let path = root().join(format!("conformance/passports/{state}/{cell}.json"));
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("паспорт читается: {e}"));
    Passport::parse(&path.display().to_string(), &text)
        .unwrap_or_else(|e| panic!("паспорт разбирается: {e}"))
}

fn registry() -> Registry {
    let path = root().join("conformance/registry.toml");
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("реестр читается: {e}"));
    Registry::parse("registry.toml", &text).unwrap_or_else(|e| panic!("реестр разбирается: {e}"))
}

/// Реестр без исключения заливки системных кнопок окна: на их заливке проверяется суждение
/// непрозрачного участка снимка, другого такого участка в паспортах нет.
fn registry_judging_window_fill() -> Registry {
    let mut registry = registry();
    for exception in &mut registry.exceptions {
        if exception.scope.keys.iter().any(|k| k == "chrome.window.*") {
            exception.fields.retain(|field| *field != Field::Fill);
        }
    }
    registry
}

fn hidden(passport: &Passport, element: &Element) -> bool {
    let mut current = Some(element);
    while let Some(e) = current {
        if !e.visible {
            return true;
        }
        current = e
            .parent
            .as_deref()
            .and_then(|p| passport.elements.iter().find(|x| x.ck == p));
    }
    false
}

fn style(e: &Element) -> Value {
    let mut style = serde_json::Map::new();
    let mut put = |name: &str, value: Value| {
        style.insert(name.to_owned(), value);
    };
    if let Some(font) = &e.font {
        let main = font
            .faces
            .iter()
            .max_by_key(|f| f.glyphs)
            .unwrap_or_else(|| panic!("шрифт"));
        let (family, face, file) = if main.custom {
            (
                font.family.clone(),
                main.family.clone(),
                format!("file:///A/shellio.app{BUNDLED_FONTS}{}.ttf", main.family),
            )
        } else {
            (
                ".AppleSystemUIFont".to_owned(),
                ".AppleSystemUIFont".to_owned(),
                "file:///System/Library/Fonts/SFNS.ttf".to_owned(),
            )
        };
        put(
            "font",
            json!({"family": family, "face": face, "weight": font.weight, "size": font.size, "file": file}),
        );
    }
    if let Some(line) = e.line_height.filter(|line| e.frame.h >= 2.0 * line) {
        put("line_height", json!(line));
    }
    if let Some(spacing) = e.letter_spacing {
        put("letter_spacing", json!(spacing));
    }
    for (name, color) in [("color", e.color), ("fill", e.fill)] {
        if let Some(color) = color {
            put(name, json!(color));
        }
    }
    let all = json!(["top", "right", "bottom", "left"]);
    // Системные кнопки окна AppKit рисует без слоя: линии у их узлов нет.
    let ring = e.shadow.iter().all(is_ring);
    if e.line_width.is_some_and(|w| w > 0.0) {
        put("line_color", json!(e.line_color));
        put("line_width", json!(e.line_width));
        put("line_sides", json!(e.line_sides));
    } else if !e.ck.starts_with("chrome.window.") && !e.shadow.is_empty() && ring {
        put("line_color", json!(e.shadow[0].color));
        put("line_width", json!(e.shadow[0].spread));
        put("line_sides", all);
    }
    if !e.shadow.is_empty() && !ring {
        put("shadow", json!(e.shadow));
    }
    if let Some(radius) = e.radius.filter(|r| *r > 0.0) {
        put("radius", json!(radius));
    }
    if let Some(icon) = &e.icon {
        put("icon", json!({"name": icon.name, "size": icon.size}));
    }
    Value::Object(style)
}

/// Линия под вкладкой: псевдоэлемент `<вкладка>::after` с заливкой. У продукта её несёт узел
/// слоя линии.
fn tab_line(e: &Element) -> bool {
    e.ck.contains(".tabs.tab.") && e.ck.ends_with("::after") && e.fill.is_some()
}

/// Дерево продукта, равное паспорту: по узлу на видимый элемент и на линию под вкладкой (узел её
/// слоя), кадры от нижнего края окна.
fn mirror(passport: &Passport) -> Value {
    let composition = &passport.composition;
    let mut menu = composition.menu.clone();
    let mut components = Vec::new();
    for e in &passport.elements {
        if (e.ck.contains("::") && !tab_line(e)) || hidden(passport, e) {
            continue;
        }
        let mut state = Value::Null;
        for (zone, parts) in &composition.zones {
            for (i, part) in parts.iter().enumerate() {
                let key = format!("zone.{zone}.part.{}", i + 1);
                if e.ck == key {
                    let focused = composition
                        .focus
                        .is_some_and(|f| f.zone == *zone && f.part == i + 1);
                    state = json!({"part": {"focused": focused}});
                }
                if e.ck == format!("{key}.tabs") {
                    let tabs: Vec<Value> = part
                        .tabs
                        .iter()
                        .enumerate()
                        .map(|(t, kind)| json!({"id": format!("t{}", t + 1), "kind": kind}))
                        .collect();
                    let buttons: Vec<Value> = part.tools.iter().map(|b| json!({"id": b})).collect();
                    state = json!({"tab_strip": {
                        "selected": part.active.map(|a| format!("t{a}")),
                        "tabs": tabs,
                        "buttons": buttons,
                    }});
                }
            }
        }
        if (e.ck.ends_with(".tabs.menu") || e.ck == "picker")
            && state.is_null()
            && let Some(items) = menu.take()
        {
            let items: Vec<Value> = items
                .iter()
                .map(|i| json!({"title": i.title, "enabled": i.enabled}))
                .collect();
            state = json!({"menu": {"open": true, "items": items}});
        }
        components.push(json!({
            "id": e.ck,
            "class": if tab_line(e) { "TabUnderline" } else { "View" },
            "parent": e.parent,
            "ck": e.ck,
            "frame": {
                "x": e.frame.x,
                "y": passport.window.height - e.frame.y - e.frame.h,
                "width": e.frame.w,
                "height": e.frame.h,
            },
            "visible": true,
            "label": e.text,
            "truncated": e.truncated,
            "style": style(e),
            "state": state,
        }));
    }
    json!({
        "content": {"width": passport.window.width, "height": passport.window.height},
        "components": components,
    })
}

fn node<'a>(tree: &'a mut Value, ck: &str) -> &'a mut Value {
    tree["components"]
        .as_array_mut()
        .unwrap_or_else(|| panic!("узлы"))
        .iter_mut()
        .find(|n| n["ck"] == ck)
        .unwrap_or_else(|| panic!("нет узла {ck}"))
}

fn remove(tree: &mut Value, ck: &str) {
    let prefix = format!("{ck}.");
    tree["components"]
        .as_array_mut()
        .unwrap_or_else(|| panic!("узлы"))
        .retain(|n| {
            let key = n["ck"].as_str().unwrap_or_default();
            key != ck && !key.starts_with(&prefix)
        });
}

fn run(state: &str, passport: &Passport, tree: &Value) -> Report {
    run_by(&registry(), state, passport, tree)
}

fn run_by(registry: &Registry, state: &str, passport: &Passport, tree: &Value) -> Report {
    let product =
        Product::parse(&tree.to_string()).unwrap_or_else(|e| panic!("дерево продукта: {e}"));
    judge(passport, &product, registry, state, TOLERANCES).unwrap_or_else(|e| panic!("сверка: {e}"))
}

fn fields(report: &Report, ck: &str) -> Vec<Field> {
    report
        .mismatches
        .iter()
        .filter(|m| m.ck == ck)
        .map(|m| m.field)
        .collect()
}

fn only(report: &Report, ck: &str, field: Field) -> Mismatch {
    assert_eq!(
        report.mismatches.len(),
        1,
        "ожидается одно расхождение: {:#?}",
        report.mismatches
    );
    let mismatch = report.mismatches[0].clone();
    assert_eq!((mismatch.ck.as_str(), mismatch.field), (ck, field));
    mismatch
}

#[test]
fn mirror_of_every_passport_has_no_mismatch() {
    for state in [
        "chrome-titlebar",
        "layout-default",
        "layout-all-zones",
        "layout-split-right",
        "layout-zoom",
        "layout-stub",
        "menu-panel",
        "picker-new-part",
        "cmdline",
    ] {
        for cell in CELLS {
            let passport = passport(state, cell);
            let report = run(state, &passport, &mirror(&passport));
            assert_eq!(report.mismatches, [], "{state}, {cell}");
        }
    }
}

/// Плашка командной строки — контрол без своей линии (толщина 0) с тенью-кольцом: кольцо продукт
/// отдаёт линией по четырём сторонам, и нулевая толщина паспорта её не роняет. Кольцо, отданное
/// тенью, а не линией, — расхождение поля тени.
#[test]
fn ring_of_a_control_without_its_own_line_is_judged_as_its_line() {
    for cell in CELLS {
        let passport = passport("cmdline", cell);
        let mut tree = mirror(&passport);
        let style = &mut node(&mut tree, "cmdline")["style"];
        assert_eq!(style["line_width"], json!(1.0), "{cell}");
        let ring = style["line_color"].clone();
        let map = style.as_object_mut().unwrap_or_else(|| panic!("стиль"));
        for name in ["line_color", "line_width", "line_sides"] {
            map.remove(name);
        }
        map.insert(
            "shadow".to_owned(),
            json!([{"x": 0.0, "y": 0.0, "blur": 0.0, "spread": 1.0, "inset": false, "color": ring}]),
        );
        let report = run("cmdline", &passport, &tree);
        assert!(
            !fields(&report, "cmdline").is_empty()
                && fields(&report, "cmdline")
                    .iter()
                    .all(|f| *f == Field::Shadow),
            "{cell}: {:?}",
            report.mismatches
        );
    }
}

/// Узлы окна палитры `ui.inspect` отдаёт в системе координат окна владельца: зеркало паспорта
/// палитры сверяется без расхождений по узлам в каждой ячейке. Кадры, оставленные в системе
/// координат окна палитры (её начало — угол плашки минус поле тени 66), расходятся по кадру.
/// Паспорт палитры несёт только её узлы, поэтому состав окна под ней (зоны, фокус, контролы
/// заголовка и строки статуса) зеркало не строит: расхождения состава окна (без ключа узла)
/// здесь не судятся, а состав, родитель и порядок узлов палитры судятся.
#[test]
fn palette_nodes_are_judged_in_owner_window_coordinates() {
    const STATES: [&str; 3] = [
        "palette-groups",
        "palette-tab-narrowed",
        "palette-no-results",
    ];
    let of_nodes = |report: &Report| -> Vec<Mismatch> {
        report
            .mismatches
            .iter()
            .filter(|m| !(m.field == Field::Composition && m.ck.is_empty()))
            .cloned()
            .collect()
    };
    for state in STATES {
        for cell in CELLS {
            let passport = passport(state, cell);
            let report = run(state, &passport, &mirror(&passport));
            assert_eq!(of_nodes(&report), [], "{state}, {cell}");
        }
    }
    let passport = passport("palette-groups", "light-normal");
    let mut tree = mirror(&passport);
    let plate = node(&mut tree, "palette")["frame"].clone();
    let margin = 66.0;
    let dx = plate["x"].as_f64().unwrap_or_default() - margin;
    let dy = plate["y"].as_f64().unwrap_or_default() - margin;
    for component in tree["components"]
        .as_array_mut()
        .unwrap_or_else(|| panic!("узлы"))
    {
        let key = component["ck"].as_str().unwrap_or_default().to_owned();
        if key == "palette" || key.starts_with("palette.") {
            let frame = &mut component["frame"];
            frame["x"] = json!(frame["x"].as_f64().unwrap_or_default() - dx);
            frame["y"] = json!(frame["y"].as_f64().unwrap_or_default() - dy);
        }
    }
    let report = run("palette-groups", &passport, &tree);
    for ck in ["palette", "palette.header", "palette.footer"] {
        assert!(
            fields(&report, ck).contains(&Field::Frame),
            "{ck}: {report:?}"
        );
    }
}

/// Зеркало паспорта `panel-filter`, где текст строки фильтра — узел продукта: класс
/// `FilterInput`, `label` — имя для доступности, показанное лежит в состоянии поля.
fn filter_mirror(passport: &Passport, value: &str, placeholder: &str) -> Value {
    let mut tree = mirror(passport);
    let input = node(&mut tree, FILTER_INPUT_KEY);
    input["class"] = json!("FilterInput");
    input["label"] = json!("Фильтр");
    input["state"] = json!({"text_field": {
        "value": value,
        "placeholder": placeholder,
        "editable": true,
        "editing": true,
    }});
    tree
}

const FILTER_INPUT_KEY: &str = "zone.right.part.1.filter.input";

#[test]
fn filter_row_text_is_read_from_the_field_state_in_every_cell() {
    for cell in CELLS {
        let passport = passport("panel-filter", cell);
        let shown = run(
            "panel-filter",
            &passport,
            &filter_mirror(&passport, "альфа", "Фильтр"),
        );
        assert_eq!(shown.mismatches, [], "значение поля, {cell}");
        let empty = run(
            "panel-filter",
            &passport,
            &filter_mirror(&passport, "", "альфа"),
        );
        assert_eq!(empty.mismatches, [], "плейсхолдер пустого поля, {cell}");
        let other = run(
            "panel-filter",
            &passport,
            &filter_mirror(&passport, "бета", "альфа"),
        );
        let mismatch = only(&other, FILTER_INPUT_KEY, Field::Text);
        assert_eq!(
            (mismatch.expected.as_str(), mismatch.actual.as_str()),
            ("альфа", "бета"),
            "{cell}"
        );
    }
}

#[test]
fn palette_query_text_is_read_from_the_field_state_not_the_accessibility_label() {
    let placeholder = "Сессия, команда или действие…";
    for cell in CELLS {
        let passport = passport("palette-tab-narrowed", cell);
        let query = |value: &str| {
            let mut tree = mirror(&passport);
            let field = node(&mut tree, "palette.query");
            field["class"] = json!("TextField");
            field["label"] = json!(placeholder);
            field["state"] = json!({"text_field": {
                "value": value,
                "placeholder": placeholder,
                "editable": true,
                "editing": true,
            }});
            run("palette-tab-narrowed", &passport, &tree)
        };
        let shown = query("скрыть");
        assert!(
            !fields(&shown, "palette.query").contains(&Field::Text),
            "значение поля, {cell}: {shown:?}"
        );
        // Зеркало палитры судится без окна под ней, поэтому расхождение ищется среди прочих.
        let other = query("");
        let mismatch = other
            .mismatches
            .iter()
            .find(|m| m.ck == "palette.query" && m.field == Field::Text)
            .unwrap_or_else(|| panic!("нет расхождения текста, {cell}: {other:?}"));
        assert_eq!(
            (mismatch.expected.as_str(), mismatch.actual.as_str()),
            ("скрыть", placeholder),
            "{cell}"
        );
    }
}

#[test]
fn filter_row_text_without_field_state_is_a_text_mismatch() {
    let passport = passport("panel-filter", CELLS[0]);
    let mut tree = filter_mirror(&passport, "альфа", "Фильтр");
    let input = node(&mut tree, FILTER_INPUT_KEY);
    input["label"] = json!("альфа");
    input["state"] = Value::Null;
    let report = run("panel-filter", &passport, &tree);
    let mismatch = only(&report, FILTER_INPUT_KEY, Field::Text);
    assert_eq!(
        mismatch.actual, "",
        "подпись для доступности текстом не служит"
    );
}

#[test]
fn filter_row_bar_is_judged_by_three_shadows_and_no_layer_line() {
    for cell in CELLS {
        let passport = passport("panel-filter", cell);
        let bar = "zone.right.part.1.filter";
        // Подложка с линией слоя и без теней: кольцо паспорта — запись тени, а не линия.
        let mut tree = filter_mirror(&passport, "альфа", "Фильтр");
        let style = &mut node(&mut tree, bar)["style"];
        let ring = style["shadow"][2]["color"].clone();
        style["shadow"] = json!([]);
        style["line_color"] = ring;
        style["line_width"] = json!(1.0);
        style["line_sides"] = json!(["top", "right", "bottom", "left"]);
        let report = run("panel-filter", &passport, &tree);
        let mut got = fields(&report, bar);
        got.sort_by_key(|field| format!("{field:?}"));
        assert_eq!(got, [Field::LineWidth, Field::Shadow], "{cell}");
        assert_eq!(
            report.mismatches.len(),
            2,
            "{cell}: {:#?}",
            report.mismatches
        );
    }
}

#[test]
fn snapshot_stage_gets_pseudo_masks_and_system_buttons() {
    let passport = passport("layout-all-zones", "dark-normal");
    let report = run("layout-all-zones", &passport, &mirror(&passport));
    let kind = |ck: &str, field: Field| {
        report
            .snapshot
            .iter()
            .find(|c| c.ck == ck && c.field == field)
            .map(|c| c.kind)
    };
    assert_eq!(
        kind("zone.center.part.1::after", Field::Fill),
        Some(SnapshotKind::Region)
    );
    assert_eq!(
        kind("zone.center.part.1.tabs.tab.1::after", Field::Underline),
        Some(SnapshotKind::Underline)
    );
    assert_eq!(
        kind("chrome.search.icon", Field::IconMask),
        Some(SnapshotKind::Mask)
    );
    // Заливку системных кнопок окна покрывает исключение реестра: участок не судится.
    assert_eq!(kind("chrome.window.close", Field::Fill), None);
    assert_eq!(
        kind("chrome.workspace.chevron", Field::Color),
        Some(SnapshotKind::IconColor)
    );
    // Кольцо кнопки окна: строка контракта «деталь системного вида», стадии снимка не отдаётся.
    assert_eq!(kind("chrome.window.close", Field::Shadow), None);
    // Значок вкладки демо-плагина: силуэт покрыт исключением реестра.
    let demo = "zone.center.part.1.tabs.tab.2.icon";
    assert!(passport.elements.iter().any(|e| e.ck == demo));
    assert_eq!(kind(demo, Field::IconMask), None);
}

#[test]
fn missing_expand_button_is_a_composition_mismatch() {
    let passport = passport("layout-stub", "dark-normal");
    let mut tree = mirror(&passport);
    remove(&mut tree, "zone.center.part.2.body.stub.expand");
    let report = run("layout-stub", &passport, &tree);
    assert_eq!(
        fields(&report, "zone.center.part.2.body.stub.expand"),
        [Field::Composition]
    );
}

#[test]
fn swapped_tabs_changed_active_tab_and_reordered_menu_are_composition() {
    let passport = passport("menu-panel", "dark-normal");
    let strip = "zone.center.part.1.tabs";
    let composition = |tree: &Value| {
        let report = run("menu-panel", &passport, tree);
        assert!(!report.mismatches.is_empty());
        assert!(
            report
                .mismatches
                .iter()
                .all(|m| m.field == Field::Composition && m.ck.is_empty()),
            "{:#?}",
            report.mismatches
        );
    };

    let mut tree = mirror(&passport);
    let tabs = node(&mut tree, strip)["state"]["tab_strip"]["tabs"]
        .as_array_mut()
        .expect("вкладки");
    assert!(tabs.len() >= 2 && tabs[0]["kind"] != tabs[1]["kind"]);
    let (first, second) = (tabs[0]["kind"].clone(), tabs[1]["kind"].clone());
    tabs[0]["kind"] = second;
    tabs[1]["kind"] = first;
    composition(&tree);

    let mut tree = mirror(&passport);
    node(&mut tree, strip)["state"]["tab_strip"]["selected"] = json!("t2");
    composition(&tree);

    let mut tree = mirror(&passport);
    let holder = tree["components"]
        .as_array_mut()
        .expect("узлы")
        .iter_mut()
        .find(|n| n["state"]["menu"]["open"] == true)
        .expect("открытое меню");
    let items = holder["state"]["menu"]["items"]
        .as_array_mut()
        .expect("пункты");
    items.swap(0, 1);
    composition(&tree);
}

#[test]
fn visible_button_without_key_is_a_composition_mismatch() {
    let passport = passport("chrome-titlebar", "dark-normal");
    let mut tree = mirror(&passport);
    node(&mut tree, "chrome.appearance")["ck"] = Value::Null;
    let report = run("chrome-titlebar", &passport, &tree);
    assert!(
        report
            .mismatches
            .iter()
            .any(|m| m.ck.is_empty() && m.field == Field::Composition)
    );
    assert_eq!(fields(&report, "chrome.appearance"), [Field::Composition]);
}

#[test]
fn mono_text_from_a_system_font_of_the_same_name_is_a_font_mismatch() {
    let passport = passport("chrome-titlebar", "dark-normal");
    let mut tree = mirror(&passport);
    node(&mut tree, "chrome.search.kbd")["style"]["font"]["file"] =
        json!("file:///Users/u/Library/Fonts/JetBrainsMono-Regular.ttf");
    only(
        &run("chrome-titlebar", &passport, &tree),
        "chrome.search.kbd",
        Field::Font,
    );

    // Системное семейство — одна явная пара имён, а не любое имя.
    let mut tree = mirror(&passport);
    node(&mut tree, "chrome.search.label")["style"]["font"]["family"] = json!("Helvetica");
    only(
        &run("chrome-titlebar", &passport, &tree),
        "chrome.search.label",
        Field::Font,
    );
}

#[test]
fn label_with_extra_padding_or_vertical_shift_is_a_frame_mismatch() {
    let passport = passport("layout-all-zones", "dark-normal");
    let label = "zone.center.part.1.tabs.tab.1.label";

    let mut tree = mirror(&passport);
    let x = node(&mut tree, label)["frame"]["x"].as_f64().expect("x");
    node(&mut tree, label)["frame"]["x"] = json!(x + 2.0);
    only(
        &run("layout-all-zones", &passport, &tree),
        label,
        Field::Frame,
    );

    let mut tree = mirror(&passport);
    let y = node(&mut tree, label)["frame"]["y"].as_f64().expect("y");
    node(&mut tree, label)["frame"]["y"] = json!(y + 2.0);
    only(
        &run("layout-all-zones", &passport, &tree),
        label,
        Field::Frame,
    );

    // Естественная высота набора вместо строки CSS с той же серединой проходит.
    let mut tree = mirror(&passport);
    let frame = &mut node(&mut tree, label)["frame"];
    let (y, h) = (
        frame["y"].as_f64().expect("y"),
        frame["height"].as_f64().expect("h"),
    );
    frame["y"] = json!(y + 1.5);
    frame["height"] = json!(h - 3.0);
    assert_eq!(run("layout-all-zones", &passport, &tree).mismatches, []);
}

#[test]
fn frame_tolerance_is_one_point_and_text_width_is_calibrated() {
    let passport = passport("chrome-titlebar", "dark-normal");
    let shifted = |ck: &str, side: &str, by: f64| {
        let mut tree = mirror(&passport);
        let value = node(&mut tree, ck)["frame"][side]
            .as_f64()
            .expect("сторона");
        node(&mut tree, ck)["frame"][side] = json!(value + by);
        run("chrome-titlebar", &passport, &tree).mismatches
    };
    assert_eq!(shifted("chrome.search", "x", 1.0), []);
    // Сдвиг поиска уводит и его детей: расхождение у каждого.
    assert!(
        shifted("chrome.search", "x", 1.01)
            .iter()
            .any(|m| m.ck == "chrome.search" && m.field == Field::Frame)
    );
    assert_eq!(shifted("chrome.search", "height", -1.0), []);
    assert!(!shifted("chrome.search", "height", -1.01).is_empty());
    // Ширина, заданная текстом: допуск калибровки вместо точки.
    assert_eq!(
        shifted("chrome.search.label", "width", TOLERANCES.text_width),
        []
    );
    assert!(!shifted("chrome.search.label", "width", TOLERANCES.text_width + 0.01).is_empty());
}

#[test]
fn color_radius_and_line_tolerances_hold_at_the_boundary() {
    let passport = passport("chrome-titlebar", "dark-normal");
    let with = |ck: &str, path: [&str; 2], value: Value| {
        let mut tree = mirror(&passport);
        node(&mut tree, ck)["style"][path[0]][path[1]] = value;
        run("chrome-titlebar", &passport, &tree).mismatches
    };
    let fill = passport
        .elements
        .iter()
        .find(|e| e.ck == "chrome.search")
        .and_then(|e| e.fill)
        .expect("заливка поиска");
    assert_eq!(with("chrome.search", ["fill", "r"], json!(fill.r + 3)), []);
    let over = with("chrome.search", ["fill", "r"], json!(fill.r + 4));
    assert_eq!(over.len(), 1);
    assert_eq!(
        (over[0].field, over[0].difference),
        (Field::Fill, Some(4.0))
    );

    let mut tree = mirror(&passport);
    let radius = node(&mut tree, "chrome.search")["style"]["radius"]
        .as_f64()
        .expect("радиус");
    node(&mut tree, "chrome.search")["style"]["radius"] = json!(radius + 0.5);
    only(
        &run("chrome-titlebar", &passport, &tree),
        "chrome.search",
        Field::Radius,
    );

    let mut tree = mirror(&passport);
    node(&mut tree, "chrome")["style"]["line_sides"] = json!(["top"]);
    only(
        &run("chrome-titlebar", &passport, &tree),
        "chrome",
        Field::LineWidth,
    );
}

#[test]
fn multiline_line_height_is_judged_within_half_a_point() {
    let passport = passport("layout-stub", "dark-normal");
    let label = "zone.center.part.2.body.stub.label";
    let line = passport
        .elements
        .iter()
        .find(|e| e.ck == label)
        .and_then(|e| e.line_height)
        .expect("интервал подписи заглушки");
    let with = |value: Value| {
        let mut tree = mirror(&passport);
        node(&mut tree, label)["style"]["line_height"] = value;
        run("layout-stub", &passport, &tree).mismatches
    };
    assert_eq!(with(json!(line + 0.5)), []);
    assert_eq!(with(json!(line + 0.6))[0].field, Field::LineHeight);
    // Обязательное значение, которого продукт не отдаёт, — «свойство не читается».
    let unread = with(Value::Null);
    assert_eq!(unread[0].field, Field::LineHeight);
    assert_eq!(unread[0].actual, "свойство не читается");
}

#[test]
fn required_font_without_value_is_unread() {
    let passport = passport("chrome-titlebar", "dark-normal");
    let mut tree = mirror(&passport);
    node(&mut tree, "chrome.search.label")["style"]["font"] = Value::Null;
    let mismatch = only(
        &run("chrome-titlebar", &passport, &tree),
        "chrome.search.label",
        Field::Font,
    );
    assert_eq!(mismatch.actual, "свойство не читается");
}

#[test]
fn element_without_pair_fails_on_either_side() {
    let passport = passport("chrome-titlebar", "dark-normal");
    let mut tree = mirror(&passport);
    remove(&mut tree, "chrome.search.icon");
    let mismatch = only(
        &run("chrome-titlebar", &passport, &tree),
        "chrome.search.icon",
        Field::Composition,
    );
    assert_eq!(mismatch.actual, "нет узла продукта");

    let mut tree = mirror(&passport);
    let mut extra = node(&mut tree, "chrome.search.icon").clone();
    extra["id"] = json!("extra");
    extra["ck"] = json!("chrome.search.clear");
    tree["components"].as_array_mut().expect("узлы").push(extra);
    let mismatch = only(
        &run("chrome-titlebar", &passport, &tree),
        "chrome.search.clear",
        Field::Composition,
    );
    assert_eq!(mismatch.expected, "нет элемента паспорта");
}

#[test]
fn invisible_passport_element_equals_absent_node() {
    let passport = passport("layout-stub", "dark-normal");
    let close = "zone.right.part.1.tabs.tab.1.close";
    let element = passport
        .elements
        .iter()
        .find(|e| e.ck == close)
        .expect("крестик");
    assert!(!element.visible);
    let mut tree = mirror(&passport);
    assert!(
        tree["components"]
            .as_array()
            .expect("узлы")
            .iter()
            .all(|n| n["ck"] != close)
    );

    let mut shown = node(&mut tree, "zone.right.part.1.tabs.tab.1").clone();
    shown["id"] = json!(close);
    shown["ck"] = json!(close);
    shown["parent"] = json!("zone.right.part.1.tabs.tab.1");
    shown["state"] = Value::Null;
    tree["components"].as_array_mut().expect("узлы").push(shown);
    only(&run("layout-stub", &passport, &tree), close, Field::Visible);
}

#[test]
fn frame_x_exception_covers_only_x_and_children_follow_the_parent() {
    let passport = passport("chrome-titlebar", "dark-normal");
    let shift = |tree: &mut Value, ck: &str, side: &str, by: f64| {
        let value = node(tree, ck)["frame"][side].as_f64().expect("сторона");
        node(tree, ck)["frame"][side] = json!(value + by);
    };

    // Кнопка воркспейса начинается на 3 точки левее вместе с детьми: исключение `frame_x`.
    let mut tree = mirror(&passport);
    for ck in [
        "chrome.workspace",
        "chrome.workspace.label",
        "chrome.workspace.chevron",
    ] {
        shift(&mut tree, ck, "x", -3.0);
    }
    assert_eq!(run("chrome-titlebar", &passport, &tree).mismatches, []);

    // Ребёнок сдвинут внутри кнопки: исключение его не покрывает.
    shift(&mut tree, "chrome.workspace.chevron", "x", 2.0);
    only(
        &run("chrome-titlebar", &passport, &tree),
        "chrome.workspace.chevron",
        Field::Frame,
    );

    // Другая сторона кадра самой кнопки исключением не снята.
    let mut tree = mirror(&passport);
    shift(&mut tree, "chrome.workspace", "y", 2.0);
    assert!(
        run("chrome-titlebar", &passport, &tree)
            .mismatches
            .iter()
            .any(|m| m.ck == "chrome.workspace" && m.field == Field::Frame)
    );
}

/// Сдвигает по `x` узлы с ключом `ck` и всем, что под ним.
fn shift_tree(tree: &mut Value, ck: &str, by: f64) {
    let prefix = format!("{ck}.");
    for n in tree["components"]
        .as_array_mut()
        .unwrap_or_else(|| panic!("узлы"))
    {
        let key = n["ck"].as_str().unwrap_or_default();
        if key == ck || key.starts_with(&prefix) {
            let x = n["frame"]["x"].as_f64().unwrap_or_else(|| panic!("x"));
            n["frame"]["x"] = json!(x + by);
        }
    }
}

/// Сдвигает по `x` кнопку воркспейса и открытую от неё плашку вместе с частями.
fn shift_with_button(tree: &mut Value, plate: &str, by: f64) {
    shift_tree(tree, "chrome.workspace", by);
    if !plate.starts_with("chrome.workspace.") {
        shift_tree(tree, plate, by);
    }
}

/// Реестр без таблицы якорей: плашки судятся от начала окна.
fn registry_without_anchors() -> Registry {
    let mut registry = registry();
    registry.anchors.clear();
    registry
}

#[test]
fn plate_moved_with_its_button_follows_the_anchor() {
    for (state, plate) in [
        ("workspace-popover", "chrome.workspace.popover"),
        ("ws-other-wait-on", "chrome.workspace.popover"),
        ("workbench-switcher", "chrome.switcher"),
    ] {
        for cell in CELLS {
            let passport = passport(state, cell);
            // Кнопка воркспейса и открытая от неё плашка стоят на 3 точки левее паспорта.
            let mut tree = mirror(&passport);
            shift_with_button(&mut tree, plate, -3.0);
            assert_eq!(
                run(state, &passport, &tree).mismatches,
                [],
                "{state} [{cell}]"
            );

            // Без якоря та же плашка и все её части — расхождения кадра, как раньше.
            let report = run_by(&registry_without_anchors(), state, &passport, &tree);
            let prefix = format!("{plate}.");
            assert!(
                fields(&report, plate).contains(&Field::Frame),
                "{state} [{cell}]"
            );
            assert!(
                report.mismatches.iter().all(
                    |m| m.field == Field::Frame && (m.ck == plate || m.ck.starts_with(&prefix))
                ),
                "{state} [{cell}]: {:#?}",
                report.mismatches
            );

            // Плашка уехала от своей кнопки: расхождение кадра в обычном допуске.
            let mut away = mirror(&passport);
            shift_tree(&mut away, plate, 2.0);
            assert!(
                fields(&run(state, &passport, &away), plate).contains(&Field::Frame),
                "{state} [{cell}]"
            );
            let mut near = mirror(&passport);
            shift_tree(&mut near, plate, 1.0);
            assert_eq!(
                run(state, &passport, &near).mismatches,
                [],
                "{state} [{cell}]"
            );

            // Часть плашки сдвинута внутри неё: якорь её не покрывает.
            let mut inner = mirror(&passport);
            shift_with_button(&mut inner, plate, -3.0);
            let title = format!("{plate}.title");
            shift_tree(&mut inner, &title, 2.0);
            only(&run(state, &passport, &inner), &title, Field::Frame);
        }
    }
}

#[test]
fn button_title_inside_an_anchored_plate_is_inked_from_the_anchor() {
    let state = "workspace-popover";
    let passport = passport(state, "dark-normal");
    let label = "chrome.workspace.popover.row.4.label";
    let ink_run = |tree: &Value, registry: &Registry, ink_shift: f64| {
        let product =
            Product::parse(&tree.to_string()).unwrap_or_else(|e| panic!("дерево продукта: {e}"));
        let node = product
            .keyed(label)
            .unwrap_or_else(|| panic!("узел подписи"));
        let background =
            product_backdrop(&product, node).unwrap_or_else(|e| panic!("фон подписи: {e}"));
        let frame = product.frame(node);
        let ink = [255 - background.r, 255 - background.g, 255 - background.b];
        let back = [background.r, background.g, background.b];
        let (left, right) = (
            (frame.x + ink_shift) * 2.0,
            (frame.x + ink_shift + frame.w) * 2.0,
        );
        let (top, bottom) = (frame.y * 2.0, (frame.y + frame.h) * 2.0);
        let pixel = move |x: u32, y: u32| {
            let (x, y) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
            Some(if x > left && x < right && y > top && y < bottom {
                ink
            } else {
                back
            })
        };
        let mask = |ck: &str| Err(format!("нет маски {ck}"));
        let report = run_by(registry, state, &passport, tree);
        let staged = snapshot_stage(
            &passport,
            &product,
            registry,
            state,
            &report,
            TOLERANCES,
            &Snapshot {
                scale: 2.0,
                pixel: &pixel,
                mask: &mask,
                scrim: SCRIM,
            },
        );
        let judged = report
            .snapshot
            .iter()
            .any(|c| c.ck == label && c.kind == SnapshotKind::ButtonTitleInk);
        assert!(judged, "подпись отдана стадии снимка");
        assert!(
            staged.unjudged.iter().all(|u| u.ck != label),
            "{:#?}",
            staged.unjudged
        );
        staged.mismatches.into_iter().any(|m| m.ck == label)
    };
    let mut tree = mirror(&passport);
    node(&mut tree, label)["class"] = json!("ButtonTitle");
    shift_tree(&mut tree, "chrome.workspace", -3.0);

    // Подпись сдвинута вместе с плашкой и кнопкой: чернила судятся от якоря.
    assert!(!ink_run(&tree, &registry(), 0.0));
    // Без якоря те же чернила стоят на 3 точки левее паспорта.
    assert!(ink_run(&tree, &registry_without_anchors(), 0.0));
    // Чернила уехали внутри плашки: расхождение и с якорем.
    assert!(ink_run(&tree, &registry(), 2.0));
}

#[test]
fn icon_name_exception_keeps_the_size_judged() {
    let passport = passport("layout-all-zones", "dark-normal");
    let demo = "zone.center.part.1.tabs.tab.2.icon";
    let mut tree = mirror(&passport);
    node(&mut tree, demo)["style"]["icon"]["name"] = json!("list.bullet");
    assert_eq!(run("layout-all-zones", &passport, &tree).mismatches, []);

    let size = node(&mut tree, demo)["style"]["icon"]["size"]
        .as_f64()
        .expect("размер");
    node(&mut tree, demo)["style"]["icon"]["size"] = json!(size + 1.0);
    only(
        &run("layout-all-zones", &passport, &tree),
        demo,
        Field::Icon,
    );

    // Значок вне исключения: имя сверяется.
    let mut tree = mirror(&passport);
    node(&mut tree, "chrome.search.icon")["style"]["icon"]["name"] = json!("file");
    only(
        &run("layout-all-zones", &passport, &tree),
        "chrome.search.icon",
        Field::Icon,
    );
}

#[test]
fn button_title_is_left_to_the_snapshot_stage() {
    let passport = passport("chrome-titlebar", "dark-normal");
    let label = "chrome.workspace.label";
    let mut tree = mirror(&passport);
    let title = node(&mut tree, label);
    title["class"] = json!("ButtonTitle");
    // Место заголовка в ячейке шире набора и начинается раньше.
    let x = title["frame"]["x"].as_f64().expect("x");
    title["frame"]["x"] = json!(x - 4.0);
    let report = run("chrome-titlebar", &passport, &tree);
    assert_eq!(report.mismatches, []);
    assert!(
        report
            .snapshot
            .iter()
            .any(|c| c.ck == label && c.kind == SnapshotKind::ButtonTitleInk)
    );

    // Факт обрезки подписи кнопки сверяется, как у поля.
    let mut cut = tree.clone();
    node(&mut cut, label)["truncated"] = json!(true);
    only(
        &run("chrome-titlebar", &passport, &cut),
        label,
        Field::Truncated,
    );

    // Середина строки по вертикали судится и у подписи кнопки.
    let y = node(&mut tree, label)["frame"]["y"].as_f64().expect("y");
    node(&mut tree, label)["frame"]["y"] = json!(y + 2.0);
    only(
        &run("chrome-titlebar", &passport, &tree),
        label,
        Field::Frame,
    );
}

#[test]
fn plugin_scope_narrows_a_key_exception() {
    // Значок вкладки терминала под ключи исключения значков `demo-*` подходит, под плагин — нет.
    let passport = passport("layout-all-zones", "dark-normal");
    let terminal = "zone.center.part.1.tabs.tab.1.icon";
    let mut tree = mirror(&passport);
    node(&mut tree, terminal)["style"]["icon"]["name"] = json!("list.bullet");
    let report = run("layout-all-zones", &passport, &tree);
    only(&report, terminal, Field::Icon);
    assert!(
        report
            .snapshot
            .iter()
            .any(|c| c.ck == terminal && c.kind == SnapshotKind::Mask)
    );
}

#[test]
fn badge_height_is_a_drawn_box_not_a_text_line() {
    let passport = passport("chrome-titlebar", "dark-normal");
    let badge = "chrome.search.kbd";
    let mut tree = mirror(&passport);
    let frame = &mut node(&mut tree, badge)["frame"];
    let (y, h) = (
        frame["y"].as_f64().expect("y"),
        frame["height"].as_f64().expect("h"),
    );
    // Выше на 4 точки с той же серединой.
    frame["y"] = json!(y - 2.0);
    frame["height"] = json!(h + 4.0);
    only(
        &run("chrome-titlebar", &passport, &tree),
        badge,
        Field::Frame,
    );
}

#[test]
fn body_exception_covers_content_without_pair_but_not_keys_outside_the_body() {
    let passport = passport("layout-all-zones", "dark-normal");
    let body = "zone.center.part.1.body";
    let extra = |ck: &str| {
        let mut tree = mirror(&passport);
        let mut card = node(&mut tree, body).clone();
        card["id"] = json!(ck);
        card["ck"] = json!(ck);
        card["parent"] = json!(body);
        tree["components"].as_array_mut().expect("узлы").push(card);
        run("layout-all-zones", &passport, &tree).mismatches
    };
    // Нейтральная карточка терминала: содержимое тела исключено вместе с составом.
    assert_eq!(extra("zone.center.part.1.body.card"), []);
    // Узел без пары вне тела — расхождение состава.
    let outside = extra("zone.center.part.1.tabs.extra");
    assert_eq!(outside.len(), 1);
    assert_eq!(outside[0].field, Field::Composition);
}

#[test]
fn body_exception_covers_passport_content_that_the_product_lacks() {
    // Тело в паспорте раньше вида продукта: элемент под ключом `…body.` без узла продукта
    // исключение тела снимает у судьи и у покрытия ключами. Само тело и ключи части вне тела
    // (строка фильтра) оно не снимает. Судится на карточке терминала: у исключения карточки
    // навигатора та же запись — все поля, область «плагин и режим тела».
    let state = "layout-all-zones";
    let original = passport(state, "dark-normal");
    let body = "zone.center.part.1.body";
    let filter = "zone.center.part.1.filter";
    let tree = mirror(&original);
    let product = Product::parse(&tree.to_string()).expect("дерево продукта");
    let lacking = |ck: &str| {
        let mut passport = original.clone();
        let mut element = passport
            .elements
            .iter()
            .find(|e| e.ck == body)
            .expect("тело части")
            .clone();
        element.ck = ck.to_owned();
        element.parent = Some(body.to_owned());
        passport.elements.push(element);
        let judged = judge(&passport, &product, &registry(), state, TOLERANCES)
            .expect("сверка")
            .mismatches;
        let keyed = coverage(&passport, &product, &registry(), state).expect("покрытие");
        (judged, keyed)
    };
    assert_eq!(lacking("zone.center.part.1.body.row.1"), (vec![], vec![]));
    assert_eq!(
        lacking("zone.center.part.1.body.row.1.title"),
        (vec![], vec![])
    );
    let (judged, keyed) = lacking(filter);
    for found in [judged, keyed] {
        assert_eq!(found.len(), 1, "{found:#?}");
        assert_eq!(
            (found[0].ck.as_str(), found[0].field),
            (filter, Field::Composition)
        );
    }
    let mut bare = tree.clone();
    remove(&mut bare, body);
    assert_eq!(
        fields(&run(state, &original, &bare), body),
        [Field::Composition]
    );
}

#[test]
fn calibration_gives_tolerances_and_rejects_bad_numbers() {
    let good = json!({"schema": 1, "text": {"tolerance_pt": 0.75}, "icons": {"threshold": 0.81}});
    assert_eq!(
        Tolerances::from_calibration(&good.to_string()).unwrap_or_else(|e| panic!("{e}")),
        Tolerances {
            text_width: 0.75,
            mask_coverage: 0.81
        }
    );
    for bad in [
        json!({"schema": 2, "text": {"tolerance_pt": 0.75}, "icons": {"threshold": 0.81}}),
        json!({"schema": 1, "text": {}, "icons": {"threshold": 0.81}}),
        json!({"schema": 1, "text": {"tolerance_pt": 0.75}, "icons": {"threshold": 1.2}}),
        json!({"schema": 1, "text": {"tolerance_pt": -1.0}, "icons": {"threshold": 0.81}}),
    ] {
        assert!(
            Tolerances::from_calibration(&bad.to_string()).is_err(),
            "{bad}"
        );
    }
}

fn staged(passport: &Passport, tree: &Value, color: [u8; 3]) -> (Report, Staged) {
    staged_in("layout-all-zones", passport, tree, color)
}

fn staged_in(state: &str, passport: &Passport, tree: &Value, color: [u8; 3]) -> (Report, Staged) {
    staged_by(&registry(), state, passport, tree, color)
}

fn staged_by(
    registry: &Registry,
    state: &str,
    passport: &Passport,
    tree: &Value,
    color: [u8; 3],
) -> (Report, Staged) {
    staged_under(registry, state, passport, tree, color, SCRIM)
}

fn staged_under(
    registry: &Registry,
    state: &str,
    passport: &Passport,
    tree: &Value,
    color: [u8; 3],
    scrim: f64,
) -> (Report, Staged) {
    let report = run_by(registry, state, passport, tree);
    let product =
        Product::parse(&tree.to_string()).unwrap_or_else(|e| panic!("дерево продукта: {e}"));
    let pixel = move |_: u32, _: u32| Some(color);
    let mask = |ck: &str| Err(format!("нет маски {ck}"));
    let staged = snapshot_stage(
        passport,
        &product,
        registry,
        state,
        &report,
        TOLERANCES,
        &Snapshot {
            scale: 2.0,
            pixel: &pixel,
            mask: &mask,
            scrim,
        },
    );
    (report, staged)
}

#[test]
fn snapshot_stage_judges_opaque_fill_and_names_what_it_left() {
    let passport = passport("layout-all-zones", "dark-normal");
    let tree = mirror(&passport);
    let registry = registry_judging_window_fill();
    let staged = |color| staged_by(&registry, "layout-all-zones", &passport, &tree, color);
    let report = run_by(&registry, "layout-all-zones", &passport, &tree);
    // Непрозрачная заливка участка, который кадр покрывает хотя бы одним целым пикселем.
    let (ck, fill) = report
        .snapshot
        .iter()
        .filter(|c| c.kind == SnapshotKind::Region && c.field == Field::Fill)
        .find_map(|c| {
            let e = passport.elements.iter().find(|e| e.ck == c.ck)?;
            let fill = e.fill.filter(|f| f.a >= 1.0)?;
            (e.frame.w >= 2.0 && e.frame.h >= 2.0).then(|| (c.ck.clone(), fill))
        })
        .unwrap_or_else(|| panic!("в паспорте есть непрозрачный участок"));
    let touches = |staged: &Staged| {
        (
            staged.mismatches.iter().any(|m| m.ck == ck),
            staged
                .unjudged
                .iter()
                .any(|u| u.ck == ck && u.field == Field::Fill),
        )
    };
    let (_, exact) = staged([fill.r, fill.g, fill.b]);
    assert_eq!(touches(&exact), (false, false), "{ck}");
    let within = [fill.r.saturating_add(3), fill.g, fill.b];
    assert_eq!(touches(&staged(within).1), (false, false));
    let off = if fill.r > 127 { fill.r - 4 } else { fill.r + 4 };
    let (_, wrong) = staged([off, fill.g, fill.b]);
    assert_eq!(touches(&wrong), (true, false), "{ck}");
    let mismatch = wrong
        .mismatches
        .iter()
        .find(|m| m.ck == ck)
        .unwrap_or_else(|| panic!("расхождение"));
    assert_eq!(
        (mismatch.field, mismatch.difference),
        (Field::Fill, Some(4.0))
    );
    // Цвет цветного значка судится: на одноцветном снимке шеврона нужного цвета нет.
    let chevron = "chrome.workspace.chevron";
    assert!(
        exact
            .mismatches
            .iter()
            .any(|m| m.ck == chevron && m.field == Field::Color)
    );
    assert!(
        exact
            .unjudged
            .iter()
            .all(|u| u.kind != SnapshotKind::IconColor)
    );
    // Линия под активной вкладкой судится: на одноцветном снимке её нет.
    let line = "zone.center.part.1.tabs.tab.1::after";
    assert!(
        exact
            .mismatches
            .iter()
            .any(|m| m.ck == line && m.field == Field::Underline)
    );
    assert!(
        exact
            .unjudged
            .iter()
            .all(|u| u.kind != SnapshotKind::Underline)
    );
    // Что стадия не судит, названо с причиной: маска без эталона.
    assert!(exact.unjudged.iter().any(|u| u.ck == "chrome.search.icon"
        && u.kind == SnapshotKind::Mask
        && !u.reason.is_empty()));
}

#[test]
fn veil_and_tone_are_judged_on_the_free_tab_strip_in_every_cell() {
    let state = "layout-all-zones";
    for cell in CELLS {
        let passport = passport(state, cell);
        let tree = mirror(&passport);
        let fill = |ck: &str| {
            passport
                .elements
                .iter()
                .find(|e| e.ck == ck)
                .and_then(|e| e.fill)
                .unwrap_or_else(|| panic!("{cell}: заливка {ck}"))
        };
        for part in ["zone.center.part.1", "zone.right.part.1"] {
            let veil = format!("{part}::after");
            let (base, tint) = (fill(&format!("{part}.tabs")), fill(&veil));
            let mix = |base: u8, over: u8| {
                (f64::from(base) + (f64::from(over) - f64::from(base)) * tint.a).round() as u8
            };
            let over = [
                mix(base.r, tint.r),
                mix(base.g, tint.g),
                mix(base.b, tint.b),
            ];
            let judged = |colour: [u8; 3]| {
                let (_, staged) = staged(&passport, &tree, colour);
                assert!(
                    staged.unjudged.iter().all(|u| u.ck != veil),
                    "{cell} {veil}: {:?}",
                    staged.unjudged
                );
                staged.mismatches.into_iter().find(|m| m.ck == veil)
            };
            assert_eq!(judged(over), None, "{cell} {veil}");
            // Плитка без вуали: виден цвет самой полосы — расхождение в каждой ячейке.
            let bare = judged([base.r, base.g, base.b])
                .unwrap_or_else(|| panic!("{cell} {veil}: отсутствие слоя не поймано"));
            assert_eq!(bare.field, Field::Fill);
            // Допуск канала на границе и за ней.
            let shift = |by: u8| {
                let r = if over[0] > 127 {
                    over[0] - by
                } else {
                    over[0] + by
                };
                [r, over[1], over[2]]
            };
            assert_eq!(judged(shift(3)), None, "{cell} {veil}");
            assert_eq!(
                judged(shift(4)).and_then(|m| m.difference),
                Some(4.0),
                "{cell} {veil}"
            );
        }
    }
    // Ни у полосы, ни у её вкладок нет читаемой заливки: суждения нет, поле названо.
    let passport = passport(state, "dark-normal");
    let mut tree = mirror(&passport);
    for key in ["zone.center.part.1.tabs", "zone.center.part.1.tabs.tab.1"] {
        node(&mut tree, key)["style"]["fill"] = Value::Null;
    }
    let (_, blind) = staged(&passport, &tree, [0, 0, 0]);
    assert!(
        blind
            .unjudged
            .iter()
            .any(|u| u.ck == "zone.center.part.1::after" && u.kind == SnapshotKind::Region)
    );
}

#[test]
fn veil_falls_back_to_a_tab_only_when_the_strip_has_no_gap() {
    let state = "layout-stub";
    let mut fallbacks = 0;
    for cell in CELLS {
        let passport = passport(state, cell);
        let tree = mirror(&passport);
        let product =
            Product::parse(&tree.to_string()).unwrap_or_else(|e| panic!("дерево продукта: {e}"));
        let opaque = |ck: &str| {
            let fill = product.keyed(ck)?.style.as_ref()?.fill?;
            (fill.a >= 1.0).then_some(fill)
        };
        let report = run(state, &passport, &tree);
        for check in report
            .snapshot
            .iter()
            .filter(|c| c.kind == SnapshotKind::Region && c.ck.contains(".part."))
        {
            let veil = check.ck.as_str();
            let part = veil.trim_end_matches("::after");
            let strip = format!("{part}.tabs");
            let node = product
                .keyed(&strip)
                .unwrap_or_else(|| panic!("{cell}: нет полосы {strip}"));
            let tint = passport
                .elements
                .iter()
                .find(|e| e.ck == veil)
                .and_then(|e| e.fill)
                .unwrap_or_else(|| panic!("{cell}: заливка {veil}"));
            // Основа: полоса со свободным промежутком, иначе первая вкладка с ним и с заливкой.
            let base = if free_strip(&product, node).is_ok() {
                opaque(&strip)
            } else {
                fallbacks += 1;
                (1..9).find_map(|n| {
                    let tab = format!("{strip}.tab.{n}");
                    let fill = opaque(&tab)?;
                    free_strip(&product, product.keyed(&tab)?).ok()?;
                    Some(fill)
                })
            }
            .unwrap_or_else(|| panic!("{cell} {veil}: нет основы"));
            let mix = |base: u8, over: u8| {
                (f64::from(base) + (f64::from(over) - f64::from(base)) * tint.a).round() as u8
            };
            let judged = |colour: [u8; 3]| {
                let (_, staged) = staged_in(state, &passport, &tree, colour);
                assert!(
                    staged.unjudged.iter().all(|u| u.ck != veil),
                    "{cell} {veil}: {:?}",
                    staged.unjudged
                );
                staged.mismatches.into_iter().find(|m| m.ck == veil)
            };
            let over = [
                mix(base.r, tint.r),
                mix(base.g, tint.g),
                mix(base.b, tint.b),
            ];
            assert_eq!(judged(over), None, "{cell} {veil}");
            // Плитка без слоя: виден цвет основы — расхождение и у запасной основы-вкладки.
            let bare = judged([base.r, base.g, base.b])
                .unwrap_or_else(|| panic!("{cell} {veil}: отсутствие слоя не поймано"));
            assert_eq!(bare.field, Field::Fill, "{cell} {veil}");
        }
    }
    assert!(fallbacks >= 4, "запасная основа есть в каждой ячейке");
}

/// В узкой части живого окна свободного места нет ни у полосы, ни у сжатой вкладки: основа
/// вуали — заглушка на месте тела, её поля по сторонам от подписи свободны.
#[test]
fn veil_falls_back_to_the_stub_when_strip_and_tabs_have_no_gap() {
    let state = "layout-stub";
    let part = "zone.center.part.2";
    let veil = format!("{part}::after");
    let stub = format!("{part}.body.stub");
    for cell in CELLS {
        let passport = passport(state, cell);
        let mut tree = mirror(&passport);
        let tint = passport
            .elements
            .iter()
            .find(|e| e.ck == veil)
            .and_then(|e| e.fill)
            .unwrap_or_else(|| panic!("{cell}: заливка {veil}"));
        // Полоса и вкладка сжаты до подписи вкладки: промежутка у них не остаётся.
        let label = node(&mut tree, &format!("{part}.tabs.tab.1.label"))["frame"].clone();
        for key in [format!("{part}.tabs"), format!("{part}.tabs.tab.1")] {
            let frame = &mut node(&mut tree, &key)["frame"];
            frame["x"] = label["x"].clone();
            frame["width"] = label["width"].clone();
        }
        let judged = |tree: &Value, colour: [u8; 3]| {
            let (_, staged) = staged_in(state, &passport, tree, colour);
            let left = staged.unjudged.iter().any(|u| u.ck == veil);
            (staged.mismatches.into_iter().find(|m| m.ck == veil), left)
        };
        // Заглушка без читаемой заливки основой не служит: поле названо, а не пропущено.
        assert_eq!(judged(&tree, [0, 0, 0]), (None, true), "{cell}");
        // Основа, на которой слой ячейки различим: тёмная под светлым слоем и наоборот.
        let (r, g, b) = if tint.r > 127 {
            (20, 24, 28)
        } else {
            (250, 240, 230)
        };
        let base = shellio_conformance::passport::Rgba { r, g, b, a: 1.0 };
        node(&mut tree, &stub)["style"]["fill"] = json!(base);
        let mix = |base: u8, over: u8| {
            (f64::from(base) + (f64::from(over) - f64::from(base)) * tint.a).round() as u8
        };
        let over = [
            mix(base.r, tint.r),
            mix(base.g, tint.g),
            mix(base.b, tint.b),
        ];
        assert_eq!(judged(&tree, over), (None, false), "{cell}");
        let (bare, left) = judged(&tree, [base.r, base.g, base.b]);
        assert!(!left, "{cell}");
        assert_eq!(
            bare.map(|m| m.field),
            Some(Field::Fill),
            "{cell}: отсутствие слоя не поймано"
        );
    }
}

/// Порядок основ вуали — полоса, затем вкладки — не зависит от порядка узлов `ui.inspect`: живое
/// окно отдаёт узлы в порядке построения видов, и вкладка может стоять раньше своей полосы.
#[test]
fn veil_base_is_the_strip_even_when_a_tab_node_comes_first() {
    let state = "layout-all-zones";
    let passport = passport(state, "dark-normal");
    let mut tree = mirror(&passport);
    let product =
        Product::parse(&tree.to_string()).unwrap_or_else(|e| panic!("дерево продукта: {e}"));
    let opaque = |ck: &str| {
        let fill = product.keyed(ck)?.style.as_ref()?.fill?;
        (fill.a >= 1.0).then_some(fill)
    };
    // Часть, у которой и полоса, и вкладка годятся основой, а заливки у них разные.
    let (part, strip_fill, tab, tab_fill) = ["zone.center.part.1", "zone.right.part.1"]
        .into_iter()
        .find_map(|part| {
            let strip = format!("{part}.tabs");
            let strip_fill = opaque(&strip)?;
            free_strip(&product, product.keyed(&strip)?).ok()?;
            (1..9).find_map(|n| {
                let tab = format!("{strip}.tab.{n}");
                let tab_fill = opaque(&tab)?;
                free_strip(&product, product.keyed(&tab)?).ok()?;
                (tab_fill != strip_fill).then_some((part, strip_fill, tab, tab_fill))
            })
        })
        .unwrap_or_else(|| panic!("нет части с двумя разными основами"));
    let veil = format!("{part}::after");
    let tint = passport
        .elements
        .iter()
        .find(|e| e.ck == veil)
        .and_then(|e| e.fill)
        .unwrap_or_else(|| panic!("заливка {veil}"));
    let over = |base: shellio_conformance::passport::Rgba| {
        let mix = |base: u8, over: u8| {
            (f64::from(base) + (f64::from(over) - f64::from(base)) * tint.a).round() as u8
        };
        [
            mix(base.r, tint.r),
            mix(base.g, tint.g),
            mix(base.b, tint.b),
        ]
    };
    assert_ne!(
        over(strip_fill),
        over(tab_fill),
        "основы различимы под вуалью"
    );
    // Узел вкладки переставлен в начало дерева, перед полосой.
    let nodes = tree["components"]
        .as_array_mut()
        .unwrap_or_else(|| panic!("узлы"));
    let at = nodes
        .iter()
        .position(|n| n["ck"] == tab.as_str())
        .unwrap_or_else(|| panic!("нет узла {tab}"));
    let moved = nodes.remove(at);
    nodes.insert(0, moved);
    let judged = |colour: [u8; 3]| {
        let (_, staged) = staged(&passport, &tree, colour);
        assert!(
            staged.unjudged.iter().all(|u| u.ck != veil),
            "{veil}: {:?}",
            staged.unjudged
        );
        staged.mismatches.into_iter().find(|m| m.ck == veil)
    };
    assert_eq!(judged(over(strip_fill)), None, "основа — полоса");
    let wrong = judged(over(tab_fill))
        .unwrap_or_else(|| panic!("вуаль над заливкой вкладки принята за вуаль над полосой"));
    assert_eq!(wrong.field, Field::Fill);
}

#[test]
fn pseudo_element_of_an_absent_owner_is_left_to_the_owner_mismatch() {
    let state = "layout-empty-workbench";
    let veil = "zone.center.part.1::after";
    let part = "zone.center.part.1";
    for cell in CELLS {
        let passport = passport(state, cell);
        // Продукт без плитки пустой части (на её месте сообщение): запись даёт владелец.
        let mut tree = mirror(&passport);
        remove(&mut tree, part);
        let (report, staged) = staged_in(state, &passport, &tree, [255, 255, 255]);
        assert!(
            fields(&report, part).contains(&Field::Composition),
            "{cell}"
        );
        assert!(report.snapshot.iter().all(|c| c.ck != veil), "{cell}");
        assert!(staged.unjudged.iter().all(|u| u.ck != veil), "{cell}");
        assert!(staged.mismatches.iter().all(|m| m.ck != veil), "{cell}");
        // Плитка на месте: слой отдан стадии снимка, правило его не прячет.
        let (report, _) = staged_in(state, &passport, &mirror(&passport), [255, 255, 255]);
        assert!(
            report
                .snapshot
                .iter()
                .any(|c| c.ck == veil && c.kind == SnapshotKind::Region),
            "{cell}"
        );
    }
    // Вкладка пропала: линия под ней стадии не отдаётся, вкладку называет состав.
    let passport = passport("layout-all-zones", "dark-normal");
    let mut tree = mirror(&passport);
    let tab = "zone.center.part.1.tabs.tab.1";
    remove(&mut tree, tab);
    let (report, staged) = staged(&passport, &tree, [255, 255, 255]);
    let line = format!("{tab}::after");
    assert!(fields(&report, tab).contains(&Field::Composition));
    assert!(report.snapshot.iter().all(|c| c.ck != line));
    assert!(staged.unjudged.iter().all(|u| u.ck != line));
}

/// Пустая рабочая область: плитка без строки вкладок с пустым состоянием на месте тела — часть
/// без вкладок с телом `empty`, а её вуаль судится по телу, свободному вокруг блока.
#[test]
fn tabless_plate_with_the_empty_state_is_an_empty_part_and_its_veil_is_judged() {
    let state = "layout-empty-workbench";
    let veil = "zone.center.part.1::after";
    let body = "zone.center.part.1.body";
    let passport = passport(state, "light-normal");
    let mut tree = mirror(&passport);
    let report = run(state, &passport, &tree);
    assert!(
        report
            .mismatches
            .iter()
            .all(|m| m.field != Field::Composition),
        "{:#?}",
        report.mismatches
    );
    // Тело без заливки основой не служит: слой остаётся несуждённым.
    let (_, staged) = staged_in(state, &passport, &tree, [244, 243, 242]);
    assert!(staged.unjudged.iter().any(|u| u.ck == veil));
    // Тело продукта несёт заливку панели: вуаль 0,22 над белым — (244, 243, 242).
    let node = tree["components"]
        .as_array_mut()
        .and_then(|nodes| nodes.iter_mut().find(|n| n["ck"] == body))
        .unwrap_or_else(|| panic!("узел тела"));
    node["style"] = serde_json::json!({"fill": {"r": 255, "g": 255, "b": 255, "a": 1.0}});
    let (_, staged) = staged_in(state, &passport, &tree, [244, 243, 242]);
    assert!(staged.unjudged.iter().all(|u| u.ck != veil));
    assert!(staged.mismatches.iter().all(|m| m.ck != veil));
    let (_, staged) = staged_in(state, &passport, &tree, [255, 255, 255]);
    assert!(staged.mismatches.iter().any(|m| m.ck == veil));
}

fn oracle(args: &[&str]) -> (Option<i32>, Value) {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_shellio-e2e-oracle"))
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("оракул запускается: {e}"));
    let report = serde_json::from_slice(&output.stdout).unwrap_or(Value::Null);
    (output.status.code(), report)
}

/// Вызов `conform` на зеркале паспорта состояния и белом снимке окна: код, отчёт и пути входов
/// (паспорт, `ui.inspect`, `ui.window`, PNG).
fn conform_on_white(
    dir: &Path,
    state: &str,
    edit: impl Fn(&mut Value),
) -> (Option<i32>, Value, [String; 4]) {
    let passport_path = root().join(format!("conformance/passports/{state}/dark-normal.json"));
    let passport = passport(state, "dark-normal");
    let (width, height) = (passport.window.width, passport.window.height);
    let mut tree = mirror(&passport);
    tree["window_number"] = json!(7);
    tree["generation"] = json!(1);
    edit(&mut tree);
    let window = json!({"ok": {"ui": {"window": {
        "pid": 1, "mode": "normal", "window_number": 7,
        "frame": {"x": 0.0, "y": 0.0, "width": width, "height": height},
        "backing_scale_factor": 2.0, "visible": true, "key": true,
        "color_space": {"name": "sRGB IEC61966-2.1", "srgb": true},
        "title": "Основной", "appearance_choice": "dark",
        "lightness": {"value": "dark", "source": "choice"},
        "contrast": {"value": "normal", "source": "system"},
        "motion": {"value": "normal", "source": "system"},
        "screen": 0, "maximum_frames_per_second": 120, "screens": [],
        "mirror_revision": 1, "generation": 1
    }}}});
    let (w, h) = ((width * 2.0) as u32, (height * 2.0) as u32);
    let mut png_bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png_bytes, w, h);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
        let mut writer = encoder
            .write_header()
            .unwrap_or_else(|e| panic!("png: {e}"));
        writer
            .write_image_data(&vec![255; (w * h * 4) as usize])
            .unwrap_or_else(|e| panic!("png: {e}"));
    }
    let file = |name: &str, bytes: &[u8]| {
        let path = dir.join(format!("{state}.{name}"));
        fs::write(&path, bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        path.display().to_string()
    };
    let inspect = file("inspect.json", tree.to_string().as_bytes());
    let window = file("window.json", window.to_string().as_bytes());
    let png = file("window.png", &png_bytes);
    let calibration = file(
        "calibration.json",
        json!({"schema": 1, "text": {"tolerance_pt": 1.25}, "icons": {"threshold": 0.9}})
            .to_string()
            .as_bytes(),
    );
    let registry = root()
        .join("conformance/registry.toml")
        .display()
        .to_string();
    let passport_arg = passport_path.display().to_string();
    let (code, report) = oracle(&[
        "conform",
        "--passport",
        &passport_arg,
        "--inspect",
        &inspect,
        "--window",
        &window,
        "--png",
        &png,
        "--registry",
        &registry,
        "--calibration",
        &calibration,
    ]);
    (code, report, [passport_arg, inspect, window, png])
}

/// Отчёт подкоманды перечисляет закрытые поля отдельно, а код выносится как без них: 1 — только
/// при поле без суждения, 3 — только при расхождении.
#[test]
fn conform_subcommand_lists_covered_fields_and_keeps_its_code() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("каталог: {e}"));
    let (code, report, _) = conform_on_white(dir.path(), "workspace-popover", |_| {});
    let list = |name: &str| report[name].as_array().cloned().unwrap_or_default();
    let covered = list("covered");
    for ((ck, _), field, cover) in [
        (CENTER_LINE, "underline", "plate"),
        (CENTER_CLOSE, "icon_mask", "plate"),
        (CHEVRON, "color", "shadow"),
    ] {
        assert!(
            covered.iter().any(|c| c["ck"] == ck
                && c["field"] == field
                && c["cover"] == cover
                && c["plate"] == POPOVER),
            "{ck}: {report:#}"
        );
        for name in ["mismatches", "unjudged"] {
            assert!(
                list(name)
                    .iter()
                    .all(|m| m["ck"] != ck || m["field"] != field),
                "{name} {ck}"
            );
        }
    }
    let expected = if !list("unjudged").is_empty() {
        1
    } else if !list("mismatches").is_empty() {
        3
    } else {
        0
    };
    assert_eq!(code, Some(expected), "{report:#}");
}

/// Отрицательные случаи оракула подкомандой: правка годного дерева даёт код 3, а отчёт называет
/// поле, которого без правки в нём нет.
#[test]
fn conform_subcommand_names_the_field_of_every_negative_case() {
    type Edit = fn(&mut Value);
    let cases: [(&str, &str, &str, Edit); 7] = [
        (
            "layout-stub",
            "zone.center.part.2.body.stub.expand",
            "composition",
            |tree| remove(tree, "zone.center.part.2.body.stub.expand"),
        ),
        ("menu-panel", "", "composition", |tree| {
            let tabs = node(tree, "zone.center.part.1.tabs")["state"]["tab_strip"]["tabs"]
                .as_array_mut()
                .expect("вкладки");
            let (first, second) = (tabs[0]["kind"].clone(), tabs[1]["kind"].clone());
            tabs[0]["kind"] = second;
            tabs[1]["kind"] = first;
        }),
        ("menu-panel", "", "composition", |tree| {
            node(tree, "zone.center.part.1.tabs")["state"]["tab_strip"]["selected"] = json!("t2");
        }),
        ("menu-panel", "", "composition", |tree| {
            let holder = tree["components"]
                .as_array_mut()
                .expect("узлы")
                .iter_mut()
                .find(|n| n["state"]["menu"]["open"] == true)
                .expect("открытое меню");
            holder["state"]["menu"]["items"]
                .as_array_mut()
                .expect("пункты")
                .swap(0, 1);
        }),
        (
            "chrome-titlebar",
            "chrome.appearance",
            "composition",
            |tree| node(tree, "chrome.appearance")["ck"] = Value::Null,
        ),
        ("chrome-titlebar", "chrome.search.kbd", "font", |tree| {
            node(tree, "chrome.search.kbd")["style"]["font"]["file"] =
                json!("file:///Users/u/Library/Fonts/JetBrainsMono-Regular.ttf");
        }),
        (
            "layout-all-zones",
            "zone.center.part.1.tabs.tab.1.label",
            "frame",
            |tree| {
                let label = node(tree, "zone.center.part.1.tabs.tab.1.label");
                let x = label["frame"]["x"].as_f64().expect("x");
                label["frame"]["x"] = json!(x + 2.0);
            },
        ),
    ];
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("каталог: {e}"));
    let named = |report: &Value, ck: &str, field: &str| {
        report["mismatches"]
            .as_array()
            .is_some_and(|m| m.iter().any(|m| m["ck"] == ck && m["field"] == field))
    };
    for (index, (state, ck, field, edit)) in cases.into_iter().enumerate() {
        let (_, clean, _) = conform_on_white(dir.path(), state, |_| {});
        assert!(!named(&clean, ck, field), "случай {index}: {clean:#}");
        let (code, report, _) = conform_on_white(dir.path(), state, edit);
        assert_eq!(code, Some(3), "случай {index}: {report:#}");
        assert_eq!(report["unjudged"], json!([]), "случай {index}");
        assert!(named(&report, ck, field), "случай {index}: {report:#}");
    }
}

#[test]
fn conform_subcommand_gives_code_3_with_named_fields_and_code_1_while_a_field_is_unjudged() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("каталог: {e}"));
    // Заголовок: каждое поле снимка судится, белый снимок — расхождение с названными полями.
    let (code, report, [passport_arg, inspect, window, png]) =
        conform_on_white(dir.path(), "chrome-titlebar", |_| {});
    assert_eq!(code, Some(3), "{report:#}");
    assert_eq!(report["verdict"], "mismatch");
    assert_eq!(report["state"], "chrome-titlebar");
    assert_eq!(report["unjudged"], json!([]), "{report:#}");
    let named = |ck: &str, field: &str| {
        report["mismatches"]
            .as_array()
            .is_some_and(|m| m.iter().any(|m| m["ck"] == ck && m["field"] == field))
    };
    assert!(named("chrome.search.icon", "icon_mask"), "{report:#}");
    assert!(named("chrome.workspace.chevron", "color"), "{report:#}");
    // Заливку кнопки окна покрывает исключение реестра, кольцо не сверяется строкой контракта:
    // ни расхождения, ни поля без суждения.
    assert!(!named("chrome.window.close", "fill"), "{report:#}");
    assert!(!named("chrome.window.close", "shadow"), "{report:#}");

    // Раскладка: каждое поле снимка судится — код 3, названы линия под вкладкой и тон плитки.
    let (code, report, _) = conform_on_white(dir.path(), "layout-all-zones", |_| {});
    assert_eq!(code, Some(3), "{report:#}");
    assert_eq!(report["unjudged"], json!([]), "{report:#}");
    let named = |ck: &str, field: &str| {
        report["mismatches"]
            .as_array()
            .is_some_and(|m| m.iter().any(|m| m["ck"] == ck && m["field"] == field))
    };
    assert!(
        named("zone.center.part.1.tabs.tab.1::after", "underline"),
        "{report:#}"
    );
    assert!(named("zone.center.part.1::after", "fill"), "{report:#}");

    // Полоса вкладок и её вкладка без читаемой заливки: тон плитки судить не на чем — вердикта
    // нет, код 1.
    let (code, report, _) = conform_on_white(dir.path(), "layout-all-zones", |tree| {
        for key in ["zone.center.part.1.tabs", "zone.center.part.1.tabs.tab.1"] {
            node(tree, key)["style"]["fill"] = Value::Null;
        }
    });
    assert_eq!(code, Some(1), "{report:#}");
    assert_eq!(report["verdict"], "error");
    assert!(
        report["unjudged"].as_array().is_some_and(|u| u
            .iter()
            .any(|u| u["ck"] == "zone.center.part.1::after" && u["kind"] == "region")),
        "{report:#}"
    );
    // Неполный вызов и чужой флаг — код 2.
    let (code, _) = oracle(&["conform", "--passport", &passport_arg]);
    assert_eq!(code, Some(2));
    let (code, _) = oracle(&[
        "marker",
        "--passport",
        &passport_arg,
        "--inspect",
        &inspect,
        "--window",
        &window,
        "--png",
        &png,
    ]);
    assert_eq!(code, Some(2));
}

/// Запись живого окна сцены `p15` в ячейке `light-normal` со строкой статуса v2 (ADR-0043): плашка
/// режима «НАВИ» шириной 56 и пустой слот. `ui.inspect`, `ui.window` и снимок окна 1180×720 при
/// масштабе 2 — один съём ячейки `conform-layout-all-zones/light-normal` прогона `conformance.sh`
/// (путь бандла в записи заменён на `/fixture/`). Допуски — свои, тестовые: калибровки они не
/// заменяют.
fn recorded(name: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/conform")
        .join(name)
        .display()
        .to_string()
}

fn conform_recorded(state: &str, window: &str, extra: &[&str]) -> (Option<i32>, Value) {
    let passport = root()
        .join(format!("conformance/passports/{state}/light-normal.json"))
        .display()
        .to_string();
    let registry = root()
        .join("conformance/registry.toml")
        .display()
        .to_string();
    let (inspect, png, tolerances) = (
        recorded("p15-light-normal.inspect.json"),
        recorded("p15-light-normal.png"),
        recorded("tolerances.json"),
    );
    let mut args = vec![
        "conform",
        "--passport",
        &passport,
        "--inspect",
        &inspect,
        "--window",
        window,
        "--png",
        &png,
        "--registry",
        &registry,
        "--calibration",
        &tolerances,
    ];
    args.extend_from_slice(extra);
    oracle(&args)
}

/// Настоящее окно судится целиком: вердикт есть у каждого поля (код 0 или 3, не 1), а силуэты
/// значков заголовка с началом кадра в половине точки совпадают с масками паспорта.
#[test]
fn conform_subcommand_judges_the_recorded_p15_window() {
    let window = recorded("p15-light-normal.window.json");
    for state in ["chrome-titlebar", "chrome-statusline", "layout-all-zones"] {
        let (code, report) = conform_recorded(state, &window, &[]);
        assert!(matches!(code, Some(0 | 3)), "{state}: {code:?} {report:#}");
        assert_eq!(report["state"], state);
        assert_eq!(report["unjudged"], json!([]), "{state}: {report:#}");
        let masks: Vec<&Value> = report["mismatches"]
            .as_array()
            .map(|m| {
                m.iter()
                    .filter(|m| {
                        m["field"] == "icon_mask"
                            && m["ck"].as_str().is_some_and(|ck| ck.starts_with("chrome."))
                    })
                    .collect()
            })
            .unwrap_or_default();
        assert!(masks.is_empty(), "{state}: {masks:#?}");
    }
}

/// Тело навигатора в записи окна сходится с паспортом: родитель узлов тела, название и число
/// раздела, кнопка раздела со значком и названия строк.
#[test]
fn navigator_body_of_the_recorded_p15_window_matches_the_passport() {
    let window = recorded("p15-light-normal.window.json");
    let (code, report) = conform_recorded("layout-all-zones", &window, &[]);
    assert!(matches!(code, Some(0 | 3)), "{code:?} {report:#}");
    let body: Vec<&Value> = report["mismatches"]
        .as_array()
        .map(|m| {
            m.iter()
                .filter(|m| {
                    m["ck"]
                        .as_str()
                        .is_some_and(|ck| ck.starts_with("zone.left.part.1.body"))
                })
                .collect()
        })
        .unwrap_or_default();
    assert!(body.is_empty(), "{body:#?}");
}

/// Участки окна владельца под затемнением sheet в `workspace-edit`, которые стадия снимка судит
/// цветом.
const UNDER_SCRIM: [&str; 5] = [
    "zone.center.part.1::after",
    "zone.bottom.part.1::after",
    "zone.right.part.1::after",
    "zone.center.part.1.tabs.tab.1::after",
    "chrome.workspace.chevron",
];

/// Sheet воркспейса в записи окна под затемнением (прогон `20261202-032906-24561`): заливки
/// частей, шеврон кнопки воркспейса и линия вкладки центра судятся под `sheet.dim` с долей
/// `--scrim-a` ячейки и в допуске. Без правила затемнения те же снимки давали расхождения у
/// этих участков в каждой ячейке.
#[test]
fn conform_subcommand_judges_the_recorded_sheet_under_its_scrim() {
    let registry = root()
        .join("conformance/registry.toml")
        .display()
        .to_string();
    let tolerances = recorded("tolerances.json");
    for cell in ["light-normal", "dark-high"] {
        let passport = root()
            .join(format!("conformance/passports/workspace-edit/{cell}.json"))
            .display()
            .to_string();
        let (inspect, window, png) = (
            recorded(&format!("workspace-edit-{cell}.inspect.json")),
            recorded(&format!("workspace-edit-{cell}.window.json")),
            recorded(&format!("workspace-edit-{cell}.png")),
        );
        let (code, report) = oracle(&[
            "conform",
            "--passport",
            &passport,
            "--inspect",
            &inspect,
            "--window",
            &window,
            "--png",
            &png,
            "--registry",
            &registry,
            "--calibration",
            &tolerances,
        ]);
        assert!(matches!(code, Some(0 | 3)), "{cell}: {code:?} {report:#}");
        assert_eq!(report["unjudged"], json!([]), "{cell}: {report:#}");
        let veiled: Vec<&Value> = report["mismatches"]
            .as_array()
            .map(|m| {
                m.iter()
                    .filter(|m| m["ck"].as_str().is_some_and(|ck| UNDER_SCRIM.contains(&ck)))
                    .collect()
            })
            .unwrap_or_default();
        assert!(veiled.is_empty(), "{cell}: {veiled:#?}");
    }
}

/// Затемнение sheet ложится на участки окна владельца, а не на плашку sheet и её потомков, и
/// только в паспорте с видимым `sheet.dim`.
#[test]
fn sheet_veil_covers_the_owner_window_and_spares_the_plate() {
    let sheet = passport("workspace-edit", "light-normal");
    let veil = sheet_veil(&sheet, "zone.bottom.part.1::after", 0.22)
        .unwrap_or_else(|| panic!("участок окна владельца под затемнением"));
    assert_eq!((veil.color, veil.alpha), (Rgb::new(74, 71, 64), 0.22));
    for ck in ["sheet", "sheet.dim", "sheet.body.content.form.field"] {
        assert_eq!(sheet_veil(&sheet, ck, 0.22), None, "{ck}");
    }
    let open = passport("layout-all-zones", "light-normal");
    assert_eq!(sheet_veil(&open, "zone.bottom.part.1::after", 0.22), None);
}

/// Вуаль части под затемнением: снимок цвета, записанного продуктом под затемнением, в допуске,
/// тот же участок без затемнения или при доле 0 — расхождение. Мера не ослаблена.
#[test]
fn part_veil_under_the_sheet_is_judged_with_the_scrim_share() {
    let state = "workspace-edit";
    let passport = passport(state, "light-normal");
    let tree = mirror(&passport);
    let registry = registry();
    let parts = ["zone.bottom.part.1::after", "zone.right.part.1::after"];
    let flagged = |staged: &Staged| -> Vec<String> {
        assert!(
            staged
                .unjudged
                .iter()
                .all(|u| !parts.contains(&u.ck.as_str())),
            "{:#?}",
            staged.unjudged
        );
        parts
            .iter()
            .filter(|ck| {
                staged
                    .mismatches
                    .iter()
                    .any(|m| m.ck == **ck && m.field == Field::Fill)
            })
            .map(|ck| (*ck).to_owned())
            .collect()
    };
    // Медиана участков на снимке прогона `20261202-032906-24561`, светлая ячейка.
    let recorded = [204, 200, 196];
    let (_, dimmed) = staged_under(&registry, state, &passport, &tree, recorded, 0.22);
    assert!(flagged(&dimmed).is_empty(), "{:#?}", dimmed.mismatches);
    let (_, unshared) = staged_under(&registry, state, &passport, &tree, recorded, 0.0);
    assert_eq!(flagged(&unshared), parts);
    // Ожидание паспорта без затемнения.
    let (_, undimmed) = staged_under(&registry, state, &passport, &tree, [239, 237, 232], 0.22);
    assert_eq!(flagged(&undimmed), parts);
}

/// Фон колонки навигатора судит и снимок: заливку узла части несёт плоский контейнер, а на
/// экране фон рисует тело панели без ключа. Тело цвета панели над фоном окна — расхождение
/// заливки, фон окна — нет; у части без тела колонки заливка снимком не судится.
#[test]
fn navigator_column_fill_is_judged_by_the_snapshot() {
    let state = "navigator-left";
    let part = "zone.left.part.1";
    let checked = |report: &Report| {
        report
            .snapshot
            .iter()
            .any(|c| c.ck == part && c.field == Field::Fill && c.kind == SnapshotKind::Region)
    };
    let flagged = |staged: &Staged| {
        staged
            .mismatches
            .iter()
            .any(|m| m.ck == part && m.field == Field::Fill)
    };
    for cell in CELLS {
        let passport = passport(state, cell);
        let fill = element(&passport, part)
            .fill
            .unwrap_or_else(|| panic!("{cell}: у части нет заливки"));
        let window = [fill.r, fill.g, fill.b];
        let plate = window.map(|c| if c > 127 { c - 40 } else { c + 40 });
        let plain = mirror(&passport);
        let (report, staged) = staged_in(state, &passport, &plain, plate);
        assert!(!checked(&report), "{cell}");
        assert!(!flagged(&staged), "{cell}");
        let mut column = plain.clone();
        for n in column["components"]
            .as_array_mut()
            .unwrap_or_else(|| panic!("узлы"))
        {
            if n["ck"].as_str() == Some(&format!("{part}.body")) {
                n["class"] = json!("ColumnBody");
            }
        }
        let (report, staged) = staged_in(state, &passport, &column, window);
        assert!(checked(&report), "{cell}");
        assert!(!flagged(&staged), "{cell}: {:#?}", staged.mismatches);
        let (_, staged) = staged_in(state, &passport, &column, plate);
        assert!(flagged(&staged), "{cell}");
    }
}

/// Закрытие поля снимка: плашка и вид закрытия или `None`, если поле не закрыто.
fn cover_of(staged: &Staged, (ck, field): (&str, Field)) -> Option<(String, Cover)> {
    staged
        .covered
        .iter()
        .find(|c| c.ck == ck && c.field == field)
        .map(|c| (c.plate.clone(), c.cover))
}

/// Судилось ли поле снимка: дало расхождение или осталось без суждения, но не закрыто.
fn judged_field(staged: &Staged, (ck, field): (&str, Field)) -> bool {
    cover_of(staged, (ck, field)).is_none()
        && (staged
            .mismatches
            .iter()
            .any(|m| m.ck == ck && m.field == field)
            || staged
                .unjudged
                .iter()
                .any(|u| u.ck == ck && u.field == field))
}

fn element_mut<'a>(passport: &'a mut Passport, ck: &str) -> &'a mut Element {
    passport
        .elements
        .iter_mut()
        .find(|e| e.ck == ck)
        .unwrap_or_else(|| panic!("нет элемента {ck}"))
}

const POPOVER: &str = "chrome.workspace.popover";
const CENTER_LINE: (&str, Field) = ("zone.center.part.1.tabs.tab.1::after", Field::Underline);
const CENTER_CLOSE: (&str, Field) = ("zone.center.part.1.tabs.tab.1.close.icon", Field::IconMask);
const CHEVRON: (&str, Field) = ("chrome.workspace.chevron", Field::Color);

/// Линия и маска под плашкой поповера закрыты ею, шеврон над плашкой — под её тенью: в итоге
/// стадии они только в списке закрытых, на одноцветном снимке без плашки они расходятся.
#[test]
fn fields_under_an_overlay_plate_and_its_shadow_are_covered_not_judged() {
    let state = "workspace-popover";
    for cell in CELLS {
        let passport = passport(state, cell);
        let tree = mirror(&passport);
        let (_, staged) = staged_in(state, &passport, &tree, [255, 255, 255]);
        for ck in [CENTER_LINE, CENTER_CLOSE] {
            assert_eq!(
                cover_of(&staged, ck),
                Some((POPOVER.to_owned(), Cover::Plate)),
                "{cell} {ck:?}"
            );
        }
        assert_eq!(
            cover_of(&staged, CHEVRON),
            Some((POPOVER.to_owned(), Cover::Shadow)),
            "{cell}"
        );
        for ck in [CENTER_LINE, CENTER_CLOSE, CHEVRON] {
            assert!(!judged_field(&staged, ck), "{cell} {ck:?}");
        }
        let reasons: Vec<&str> = staged.covered.iter().map(|c| c.reason.as_str()).collect();
        assert!(reasons.contains(&"закрыто наложением «chrome.workspace.popover»"));
        assert!(reasons.contains(&"под тенью наложения «chrome.workspace.popover»"));
        // Тот же паспорт со скрытой плашкой: линия, маска и цвет шеврона судятся как раньше.
        let mut open = passport.clone();
        element_mut(&mut open, POPOVER).visible = false;
        let (_, bare) = staged_in(state, &open, &tree, [255, 255, 255]);
        assert!(bare.covered.is_empty(), "{cell}: {:#?}", bare.covered);
        for ck in [CENTER_LINE, CENTER_CLOSE, CHEVRON] {
            assert!(judged_field(&bare, ck), "{cell} {ck:?}");
        }
    }
}

/// Маска под плашкой, чья видимая часть пуста (вкладка продукта ушла от значка), не закрыта, а
/// остаётся без суждения: участок меры маски — только видимая часть, весь кадр её не заменяет.
#[test]
fn mask_with_an_empty_visible_part_under_a_plate_is_unjudged_not_covered() {
    let state = "workspace-popover";
    let tab = "zone.center.part.1.tabs.tab.1";
    for cell in CELLS {
        let passport = passport(state, cell);
        let mut tree = mirror(&passport);
        for n in tree["components"]
            .as_array_mut()
            .unwrap_or_else(|| panic!("узлы"))
        {
            if n["ck"].as_str() == Some(tab) {
                let x = n["frame"]["x"].as_f64().unwrap_or_else(|| panic!("x"));
                n["frame"]["x"] = json!(x + 10_000.0);
            }
        }
        let (_, staged) = staged_in(state, &passport, &tree, [255, 255, 255]);
        assert_eq!(cover_of(&staged, CENTER_CLOSE), None, "{cell}");
        assert!(
            staged
                .unjudged
                .iter()
                .any(|u| u.ck == CENTER_CLOSE.0 && u.field == CENTER_CLOSE.1),
            "{cell}: {:#?}",
            staged.unjudged
        );
    }
}

/// Участок цвета под самой плашкой закрыт её кадром, а не тенью: кадр проверяется раньше.
#[test]
fn colour_area_under_the_plate_is_covered_by_the_plate_before_its_shadow() {
    let state = "workspace-popover";
    let mut passport = passport(state, "light-normal");
    let plate = element_mut(&mut passport, POPOVER);
    plate.frame.h += plate.frame.y - 10.0;
    plate.frame.y = 10.0;
    let tree = mirror(&passport);
    let (_, staged) = staged_in(state, &passport, &tree, [255, 255, 255]);
    assert_eq!(
        cover_of(&staged, CHEVRON),
        Some((POPOVER.to_owned(), Cover::Plate))
    );
}

/// Плашка, которая закрывает вкладку в стороне от столбца серии, линию не закрывает, а её потомки
/// не закрыты своей плашкой.
#[test]
fn plate_beside_the_series_column_and_the_plate_subtree_are_judged() {
    let state = "workspace-popover";
    let mut passport = passport(state, "dark-normal");
    let tab = passport
        .elements
        .iter()
        .find(|e| e.ck == "zone.center.part.1.tabs.tab.1")
        .map(|e| e.frame)
        .unwrap_or_else(|| panic!("вкладка"));
    let plate = element_mut(&mut passport, POPOVER);
    // Правый край плашки — внутри вкладки, но левее её середины.
    plate.frame.w = tab.x + tab.w / 4.0 - plate.frame.x;
    plate.shadow.clear();
    let tree = mirror(&passport);
    let (report, staged) = staged_in(state, &passport, &tree, [255, 255, 255]);
    assert_eq!(cover_of(&staged, CENTER_LINE), None);
    assert!(judged_field(&staged, CENTER_LINE));
    // Потомки плашки лежат над ней: значки строк судятся, маски нет — без суждения.
    let rows: Vec<&str> = report
        .snapshot
        .iter()
        .filter(|c| c.ck.starts_with("chrome.workspace.popover.") && c.kind == SnapshotKind::Mask)
        .map(|c| c.ck.as_str())
        .collect();
    assert!(!rows.is_empty());
    for ck in rows {
        assert!(judged_field(&staged, (ck, Field::IconMask)), "{ck}");
    }
}

/// Закрытый маской значок по-прежнему судится полями `ui.inspect`: сдвиг узла — расхождение кадра.
#[test]
fn inspect_fields_of_a_covered_element_are_judged_as_before() {
    let state = "workbench-switcher";
    let passport = passport(state, "light-normal");
    let mut tree = mirror(&passport);
    let x = node(&mut tree, CENTER_CLOSE.0)["frame"]["x"]
        .as_f64()
        .unwrap_or_else(|| panic!("кадр"));
    node(&mut tree, CENTER_CLOSE.0)["frame"]["x"] = json!(x + 3.0);
    let (report, staged) = staged_in(state, &passport, &tree, [255, 255, 255]);
    assert_eq!(
        cover_of(&staged, CENTER_CLOSE),
        Some(("chrome.switcher".to_owned(), Cover::Plate))
    );
    assert!(
        fields(&report, CENTER_CLOSE.0).contains(&Field::Frame),
        "{:#?}",
        report.mismatches
    );
}

/// Вуаль части в досягаемости тени переключателя закрыта тенью; та же вуаль при тени, которая
/// до неё не достаёт, и вуаль правой части вне досягаемости судятся как раньше.
#[test]
fn veil_within_the_shadow_reach_is_covered_and_beyond_it_is_judged() {
    let state = "workbench-switcher";
    let bottom = ("zone.bottom.part.1::after", Field::Fill);
    let right = ("zone.right.part.1::after", Field::Fill);
    for cell in CELLS {
        let passport = passport(state, cell);
        let tree = mirror(&passport);
        let (_, staged) = staged_in(state, &passport, &tree, [255, 255, 255]);
        assert_eq!(
            cover_of(&staged, bottom),
            Some(("chrome.switcher".to_owned(), Cover::Shadow)),
            "{cell}"
        );
        assert!(judged_field(&staged, right), "{cell}");
        let mut short = passport.clone();
        for shadow in &mut element_mut(&mut short, "chrome.switcher").shadow {
            shadow.blur = 2.0;
            shadow.y = 0.0;
        }
        let (_, staged) = staged_in(state, &short, &tree, [255, 255, 255]);
        assert_eq!(cover_of(&staged, bottom), None, "{cell}");
        assert!(judged_field(&staged, bottom), "{cell}");
    }
}

const SWITCHER: &str = "chrome.switcher";
/// Значки вне кадра переключателя, но в досягаемости его тени.
const SHADED_MASKS: [&str; 2] = [
    "chrome.search.icon",
    "zone.bottom.part.1.tabs.tab.1.close.icon",
];

/// Тот же паспорт, но тень переключателя не достаёт ни до линии центра, ни до значков вне кадра.
fn short_shadow(passport: &Passport) -> Passport {
    let mut short = passport.clone();
    for shadow in &mut element_mut(&mut short, SWITCHER).shadow {
        shadow.blur = 2.0;
        shadow.y = 0.0;
    }
    short
}

fn line_mismatch(staged: &Staged) -> Option<Mismatch> {
    staged
        .mismatches
        .iter()
        .find(|m| m.ck == CENTER_LINE.0 && m.field == Field::Underline)
        .cloned()
}

/// Снимок, на котором линия центра нарисована цветом паспорта по его строкам, а всё остальное —
/// белое. Тон части над линией того же цвета, что линия, и её не меняет.
fn line_painted(passport: &Passport) -> impl Fn(u32, u32) -> Option<[u8; 3]> + use<> {
    let line = element(passport, CENTER_LINE.0);
    let fill = line.fill.unwrap_or_else(|| panic!("заливка линии"));
    let dpr = passport.window.dpr;
    let rows =
        (line.frame.y * dpr).round() as u32..((line.frame.y + line.frame.h) * dpr).round() as u32;
    move |_, y| {
        Some(if rows.contains(&y) {
            [fill.r, fill.g, fill.b]
        } else {
            [255, 255, 255]
        })
    }
}

/// Остаток `workbench-switcher`: линия центра в досягаемости тени переключателя судится по узлу
/// её слоя, а не по снимку, и на снимке без линии проходит во всех ячейках. Слой другого цвета,
/// со сдвинутым кадром или без узла — расхождение.
#[test]
fn underline_within_the_shadow_reach_is_judged_by_its_layer_node() {
    let state = "workbench-switcher";
    for cell in CELLS {
        let passport = passport(state, cell);
        let tree = mirror(&passport);
        let (report, staged) = staged_in(state, &passport, &tree, [255, 255, 255]);
        assert!(
            report.snapshot.iter().any(|c| c.ck == CENTER_LINE.0),
            "{cell}: линия в списке снимка"
        );
        assert_eq!(cover_of(&staged, CENTER_LINE), None, "{cell}");
        assert_eq!(line_mismatch(&staged), None, "{cell}");
        assert!(
            staged.unjudged.iter().all(|u| u.ck != CENTER_LINE.0),
            "{cell}: {:#?}",
            staged.unjudged
        );
        let judged = |edit: &dyn Fn(&mut Value)| {
            let mut tree = tree.clone();
            edit(&mut tree);
            line_mismatch(&staged_in(state, &passport, &tree, [255, 255, 255]).1)
        };
        let recolored = judged(&|tree| {
            node(tree, CENTER_LINE.0)["style"]["fill"] =
                json!({"r": 70, "g": 99, "b": 135, "a": 1.0});
        })
        .unwrap_or_else(|| panic!("{cell}: слой другого цвета не пойман"));
        assert!(
            recolored.actual.ends_with("заливка (70, 99, 135, 1.00)"),
            "{cell}: {}",
            recolored.actual
        );
        assert_eq!(recolored.difference, None, "{cell}");
        let shift = |by: f64| {
            move |tree: &mut Value| {
                let x = node(tree, CENTER_LINE.0)["frame"]["x"]
                    .as_f64()
                    .unwrap_or_else(|| panic!("кадр"));
                node(tree, CENTER_LINE.0)["frame"]["x"] = json!(x + by);
            }
        };
        assert_eq!(judged(&shift(1.0)), None, "{cell}: сдвиг в допуске кадра");
        let shifted = judged(&shift(2.0)).unwrap_or_else(|| panic!("{cell}: сдвиг не пойман"));
        assert_eq!(shifted.difference, Some(2.0), "{cell}");
        let absent = judged(&|tree| remove(tree, CENTER_LINE.0))
            .unwrap_or_else(|| panic!("{cell}: нет узла — не поймано"));
        assert_eq!(absent.actual, "нет узла слоя линии", "{cell}");
    }
}

/// Линия вне досягаемости тени судится по снимку, как раньше: нарисованная линия находится при
/// любом узле слоя, на белом снимке её нет.
#[test]
fn underline_beyond_the_shadow_reach_is_judged_by_the_snapshot() {
    let state = "workbench-switcher";
    for cell in CELLS {
        let passport = short_shadow(&passport(state, cell));
        let mut tree = mirror(&passport);
        node(&mut tree, CENTER_LINE.0)["style"]["fill"] =
            json!({"r": 70, "g": 99, "b": 135, "a": 1.0});
        let staged = staged_with_masks(state, cell, &passport, &tree, &line_painted(&passport));
        assert_eq!(cover_of(&staged, CENTER_LINE), None, "{cell}");
        assert_eq!(
            line_mismatch(&staged),
            None,
            "{cell}: линия на снимке найдена"
        );
        let (_, white) = staged_in(state, &passport, &tree, [255, 255, 255]);
        let missing =
            line_mismatch(&white).unwrap_or_else(|| panic!("{cell}: линии нет на снимке"));
        assert!(
            !missing.actual.contains("слой"),
            "{cell}: {}",
            missing.actual
        );
    }
}

/// Маска значка в досягаемости тени по снимку не судится, исход — «под тенью»; имя и размер
/// значка из `ui.inspect` судятся как раньше. Вне досягаемости маска судится по снимку.
#[test]
fn icon_mask_within_the_shadow_reach_is_covered_and_its_name_and_size_are_judged() {
    let state = "workbench-switcher";
    for cell in CELLS {
        let passport = passport(state, cell);
        let tree = mirror(&passport);
        let (report, staged) = staged_in(state, &passport, &tree, [255, 255, 255]);
        for ck in SHADED_MASKS {
            assert_eq!(
                cover_of(&staged, (ck, Field::IconMask)),
                Some((SWITCHER.to_owned(), Cover::Shadow)),
                "{cell} {ck}"
            );
            assert!(!judged_field(&staged, (ck, Field::IconMask)), "{cell} {ck}");
            assert!(
                fields(&report, ck).is_empty(),
                "{cell} {ck}: {:#?}",
                report.mismatches
            );
            for (name, size) in [("plus", None), ("", Some(20.0))] {
                let mut other = tree.clone();
                let icon = &mut node(&mut other, ck)["style"]["icon"];
                if !name.is_empty() {
                    icon["name"] = json!(name);
                }
                if let Some(size) = size {
                    icon["size"] = json!(size);
                }
                let (report, staged) = staged_in(state, &passport, &other, [255, 255, 255]);
                assert_eq!(
                    cover_of(&staged, (ck, Field::IconMask)),
                    Some((SWITCHER.to_owned(), Cover::Shadow)),
                    "{cell} {ck}"
                );
                assert_eq!(
                    fields(&report, ck),
                    vec![Field::Icon],
                    "{cell} {ck} {name} {size:?}"
                );
            }
        }
        let short = short_shadow(&passport);
        let (_, staged) = staged_in(state, &short, &tree, [255, 255, 255]);
        for ck in SHADED_MASKS {
            assert_eq!(
                cover_of(&staged, (ck, Field::IconMask)),
                None,
                "{cell} {ck}"
            );
            assert!(judged_field(&staged, (ck, Field::IconMask)), "{cell} {ck}");
        }
    }
}

/// Затемнение sheet плашкой не считается: вуали частей под ним вне досягаемости тени sheet не
/// закрыты и судятся с долей затемнения.
#[test]
fn sheet_scrim_is_not_an_overlay_plate() {
    let state = "workspace-edit";
    for cell in CELLS {
        let passport = passport(state, cell);
        let (_, staged) = staged_in(state, &passport, &mirror(&passport), [255, 255, 255]);
        for ck in ["zone.bottom.part.1::after", "zone.right.part.1::after"] {
            assert_eq!(cover_of(&staged, (ck, Field::Fill)), None, "{cell} {ck}");
            assert!(judged_field(&staged, (ck, Field::Fill)), "{cell} {ck}");
        }
        assert!(staged.covered.iter().all(|c| c.plate == "sheet"), "{cell}");
    }
}

/// Состояние без `sheet.dim` доля затемнения не трогает: итог стадии снимка тот же при любой доле.
#[test]
fn scrim_share_leaves_states_without_a_sheet_alone() {
    let state = "layout-all-zones";
    let passport = passport(state, "dark-normal");
    let tree = mirror(&passport);
    let registry = registry_judging_window_fill();
    for color in [[0, 0, 0], [30, 29, 27], [250, 249, 246]] {
        let (_, none) = staged_under(&registry, state, &passport, &tree, color, 0.0);
        let (_, full) = staged_under(&registry, state, &passport, &tree, color, 0.32);
        assert_eq!(none, full, "{color:?}");
    }
}

/// `coverage` на записи окна `inspect`: код и отчёт.
fn coverage_recorded(inspect: &str) -> (Option<i32>, Value) {
    let passport = root()
        .join("conformance/passports/layout-all-zones/light-normal.json")
        .display()
        .to_string();
    let registry = root()
        .join("conformance/registry.toml")
        .display()
        .to_string();
    oracle(&[
        "coverage",
        "--passport",
        &passport,
        "--inspect",
        inspect,
        "--registry",
        &registry,
    ])
}

/// Запись окна `p15` со строкой статуса v2: в строке только `status` и `status.mode`, подсказок нет.
fn p15_inspect() -> Value {
    let path = recorded("p15-light-normal.inspect.json");
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e}"))
}

/// Пункт `ck-coverage`: на записи настоящего окна состав сцены найден и у каждого сверяемого узла
/// есть ключ из таблицы; калибровка и снимок подкоманде не нужны.
#[test]
fn coverage_subcommand_passes_the_recorded_p15_window() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("каталог: {e}"));
    let file = dir.path().join("p15.inspect.json");
    fs::write(&file, p15_inspect().to_string()).unwrap_or_else(|e| panic!("{e}"));
    let (code, report) = coverage_recorded(&file.display().to_string());
    assert_eq!(code, Some(0), "{report:#}");
    assert_eq!(report["state"], "layout-all-zones");
    assert_eq!(report["mismatches"], json!([]));
}

/// Отрицательные записи `coverage`: видимая кнопка без ключа, ключ вне таблицы и повтор ключа —
/// код 3 с названным ключом.
#[test]
fn coverage_subcommand_names_a_lost_a_foreign_and_a_repeated_key() {
    const BUTTON: &str = "zone.center.part.1.tabs.zoom";
    const OTHER: &str = "zone.bottom.part.1.tabs.zoom";
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("каталог: {e}"));
    let text = p15_inspect().to_string();
    let cases: [(&str, Value, &str, &str); 3] = [
        ("lost", Value::Null, BUTTON, "нет узла продукта"),
        (
            "foreign",
            json!("zone.center.part.1.tabs.bogus"),
            "zone.center.part.1.tabs.bogus",
            "не соответствует таблице шаблонов",
        ),
        ("repeated", json!(OTHER), OTHER, "ключ повторяется"),
    ];
    for (name, ck, named, actual) in cases {
        let mut tree: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e}"));
        let node = tree["ok"]["ui"]["inspect"]["components"]
            .as_array_mut()
            .and_then(|nodes| nodes.iter_mut().find(|node| node["ck"] == BUTTON))
            .unwrap_or_else(|| panic!("в записи нет узла {BUTTON}"));
        node["ck"] = ck;
        let file = dir.path().join(format!("{name}.inspect.json"));
        fs::write(&file, tree.to_string()).unwrap_or_else(|e| panic!("{e}"));
        let (code, report) = coverage_recorded(&file.display().to_string());
        assert_eq!(code, Some(3), "{name}: {report:#}");
        let hit = report["mismatches"].as_array().is_some_and(|rows| {
            rows.iter().any(|row| {
                row["ck"] == named
                    && row["field"] == "composition"
                    && row["actual"].as_str().is_some_and(|a| a.contains(actual))
            })
        });
        assert!(hit, "{name}: {report:#}");
    }
}

/// Режим без маркера у `conform`: пара одинаковых снимков одного поколения принимается, другое
/// поколение прежнего снимка — код 4 с повтором до срока и без повтора после него.
#[test]
fn conform_subcommand_accepts_a_settled_pair_and_rejects_another_generation() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("каталог: {e}"));
    let window = recorded("p15-light-normal.window.json");
    let png = recorded("p15-light-normal.png");
    let state = "chrome-statusline";
    let (alone, _) = conform_recorded(state, &window, &[]);
    let (code, report) = conform_recorded(
        state,
        &window,
        &[
            "--previous-window",
            &window,
            "--previous-png",
            &png,
            "--elapsed-ms",
            "0",
        ],
    );
    assert_eq!(code, alone, "{report:#}");
    assert_eq!(report["retry"], false, "{report:#}");

    let text = fs::read_to_string(&window).unwrap_or_else(|e| panic!("{window}: {e}"));
    let mut before: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e}"));
    let generation = before["ok"]["ui"]["window"]["generation"]
        .as_u64()
        .unwrap_or_else(|| panic!("поколение записи"));
    before["ok"]["ui"]["window"]["generation"] = json!(generation - 1);
    let earlier = dir.path().join("earlier.window.json");
    fs::write(&earlier, before.to_string()).unwrap_or_else(|e| panic!("{e}"));
    let earlier = earlier.display().to_string();
    for (elapsed, retry) in [("0", true), ("60000", false)] {
        let (code, report) = conform_recorded(
            state,
            &window,
            &[
                "--previous-window",
                &earlier,
                "--previous-png",
                &png,
                "--elapsed-ms",
                elapsed,
            ],
        );
        assert_eq!(code, Some(4), "{report:#}");
        assert_eq!(report["verdict"], "generation", "{report:#}");
        assert_eq!(report["retry"], retry, "{report:#}");
        assert_eq!(report["mismatches"], json!([]));
    }
}

/// Пара снимков одного поколения, между которыми изменились пиксели окна, не принимается.
#[test]
fn conform_subcommand_rejects_a_pair_with_changed_pixels() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("каталог: {e}"));
    let window = recorded("p15-light-normal.window.json");
    let file = fs::File::open(recorded("p15-light-normal.png")).unwrap_or_else(|e| panic!("{e}"));
    let mut reader = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .unwrap_or_else(|e| panic!("png: {e}"));
    let mut pixels = vec![
        0;
        reader
            .output_buffer_size()
            .unwrap_or_else(|| panic!("размер"))
    ];
    let info = reader
        .next_frame(&mut pixels)
        .unwrap_or_else(|e| panic!("png: {e}"));
    pixels.truncate(info.buffer_size());
    // Первые пиксели верхней строки инвертированы: разница канала больше допуска.
    for byte in pixels.iter_mut().take(64) {
        *byte = 255 - *byte;
    }
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, info.width, info.height);
        encoder.set_color(info.color_type);
        encoder.set_depth(info.bit_depth);
        encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
        let mut writer = encoder
            .write_header()
            .unwrap_or_else(|e| panic!("png: {e}"));
        writer
            .write_image_data(&pixels)
            .unwrap_or_else(|e| panic!("png: {e}"));
    }
    let changed = dir.path().join("changed.png");
    fs::write(&changed, bytes).unwrap_or_else(|e| panic!("{e}"));
    let changed = changed.display().to_string();
    let (code, report) = conform_recorded(
        "chrome-statusline",
        &window,
        &[
            "--previous-window",
            &window,
            "--previous-png",
            &changed,
            "--elapsed-ms",
            "0",
        ],
    );
    assert_eq!(code, Some(4), "{report:#}");
    assert_eq!(report["retry"], true, "{report:#}");
    assert!(
        report["reason"]
            .as_str()
            .is_some_and(|r| r.contains("изменилось пикселей")),
        "{report:#}"
    );
}

/// Значок строки таблицы каталога у нижнего края прокрутки тела части: состояние, ключ значка и
/// ключ предка, по которому он обрезан.
const TABLE_EDGE: (&str, &str, &str) = (
    "projects-center",
    "zone.center.part.1.body.table.row.20.action.1.icon",
    "zone.center.part.1.body",
);
/// Значок первой строки «Проектов» у нижнего края списка палитры.
const PALETTE_EDGE: (&str, &str, &str) = (
    "palette-providers",
    "palette.group.5.row.1.icon",
    "palette.list",
);
/// Значок первой строки таблицы каталога: целиком в кадрах предков.
const TABLE_WHOLE: &str = "zone.center.part.1.body.table.row.1.action.1.icon";

fn reference_mask(state: &str, cell: &str, ck: &str) -> Mask {
    let path = root().join(format!(
        "conformance/passports/{state}/{cell}.icons/{ck}.png"
    ));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    Mask::read_png(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn element<'a>(passport: &'a Passport, ck: &str) -> &'a Element {
    passport
        .elements
        .iter()
        .find(|e| e.ck == ck)
        .unwrap_or_else(|| panic!("нет элемента {ck}"))
}

/// Силуэт наоборот: передний план там, где у маски фон.
fn inverted(mask: &Mask) -> Mask {
    Mask {
        on: mask.on.iter().map(|on| !on).collect(),
        ..mask.clone()
    }
}

/// Снимок окна при плотности паспорта: фон под значком `ck` всюду, в кадре значка выше края `edge`
/// (в точках окна) — силуэт `silhouette` в пикселях кадра, ниже края — цвет ровно на пороге
/// `ICON_FG` от фона, как фон зоны под плиткой у края прокрутки.
fn painted(
    passport: &Passport,
    ck: &str,
    silhouette: Mask,
    edge: f64,
) -> impl Fn(u32, u32) -> Option<[u8; 3]> + use<> {
    let dpr = passport.window.dpr;
    let clip = PixelClip::of(&element(passport, ck).frame, dpr).unwrap_or_else(|e| panic!("{e}"));
    let fill = backdrop(&passport.elements, ck).unwrap_or_else(|e| panic!("{e}"));
    let base = [fill.r, fill.g, fill.b];
    let ink = base.map(|c| if c > 127 { 0 } else { 255 });
    let under = base.map(|c| {
        if c >= ICON_FG {
            c - ICON_FG
        } else {
            c + ICON_FG
        }
    });
    let edge = edge * dpr;
    move |x, y| {
        let inside = (clip.x..clip.x + clip.width).contains(&x)
            && (clip.y..clip.y + clip.height).contains(&y);
        if !inside {
            return Some(base);
        }
        if f64::from(y) >= edge {
            return Some(under);
        }
        let at = ((y - clip.y) * silhouette.width + x - clip.x) as usize;
        Some(if silhouette.on[at] { ink } else { base })
    }
}

/// Стадия снимка с эталонными масками паспорта и снимком `pixel` при его плотности.
fn staged_with_masks(
    state: &str,
    cell: &str,
    passport: &Passport,
    tree: &Value,
    pixel: &dyn Fn(u32, u32) -> Option<[u8; 3]>,
) -> Staged {
    let registry = registry();
    let report = run_by(&registry, state, passport, tree);
    let product =
        Product::parse(&tree.to_string()).unwrap_or_else(|e| panic!("дерево продукта: {e}"));
    let icons = root().join(format!("conformance/passports/{state}/{cell}.icons"));
    let mask = |ck: &str| {
        let bytes = fs::read(icons.join(format!("{ck}.png"))).map_err(|e| e.to_string())?;
        Mask::read_png(&bytes)
    };
    snapshot_stage(
        passport,
        &product,
        &registry,
        state,
        &report,
        TOLERANCES,
        &Snapshot {
            scale: passport.window.dpr,
            pixel,
            mask: &mask,
            scrim: SCRIM,
        },
    )
}

/// Исход маски значка `ck`: `Ok(None)` — в допуске, `Ok(Some(…))` — расхождение, `Err` — поле не
/// судилось или закрыто.
fn mask_outcome(staged: &Staged, ck: &str) -> Result<Option<Mismatch>, String> {
    if let Some(left) = staged
        .unjudged
        .iter()
        .find(|u| u.ck == ck && u.field == Field::IconMask)
    {
        return Err(left.reason.clone());
    }
    if cover_of(staged, (ck, Field::IconMask)).is_some() {
        return Err("закрыто".to_owned());
    }
    Ok(staged
        .mismatches
        .iter()
        .find(|m| m.ck == ck && m.field == Field::IconMask)
        .cloned())
}

/// Значок, обрезанный краем прокрутки, судится по видимой части обеих масок: силуэт эталона выше
/// края и фон под краем на самом пороге проходят, хотя маска по всему кадру захватывает фон под
/// краем и расходится. Значок палитры у края списка судится тем же правилом.
#[test]
fn icon_cut_by_the_scroll_edge_is_judged_by_its_visible_part() {
    for (state, ck, ancestor) in [TABLE_EDGE, PALETTE_EDGE] {
        for cell in CELLS {
            let passport = passport(state, cell);
            let tree = mirror(&passport);
            let reference = reference_mask(state, cell, ck);
            let edge = element(&passport, ancestor).frame;
            let edge = edge.y + edge.h;
            let pixel = painted(&passport, ck, reference.clone(), edge);
            let staged = staged_with_masks(state, cell, &passport, &tree, &pixel);
            assert_eq!(mask_outcome(&staged, ck), Ok(None), "{state} {cell}");
            // Прежняя мера по всему кадру значка: фон под краем уходит в передний план.
            let product = Product::parse(&tree.to_string()).unwrap_or_else(|e| panic!("{e}"));
            let node = product.keyed(ck).unwrap_or_else(|| panic!("узел {ck}"));
            let whole = product_mask(&product, node, passport.window.dpr, &pixel)
                .unwrap_or_else(|e| panic!("{e}"));
            let coverage = aligned_coverage(&reference, &whole).unwrap_or_else(|e| panic!("{e}"));
            assert!(
                coverage < TOLERANCES.mask_coverage,
                "{state} {cell}: {coverage}"
            );
            // Видимая часть — до края предка на обеих сторонах.
            let (want, got) = visible_part(&passport, &product, element(&passport, ck), node)
                .unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(want, got, "{state} {cell}");
            assert!((want.y + want.h - edge).abs() < 1e-9, "{state} {cell}");
        }
    }
}

/// Другой силуэт в видимой части обрезанного значка — расхождение маски.
#[test]
fn other_silhouette_in_the_visible_part_is_a_mask_mismatch() {
    for (state, ck, ancestor) in [TABLE_EDGE, PALETTE_EDGE] {
        for cell in CELLS {
            let passport = passport(state, cell);
            let tree = mirror(&passport);
            let reference = reference_mask(state, cell, ck);
            let edge = element(&passport, ancestor).frame;
            let pixel = painted(&passport, ck, inverted(&reference), edge.y + edge.h);
            let staged = staged_with_masks(state, cell, &passport, &tree, &pixel);
            assert!(
                matches!(mask_outcome(&staged, ck), Ok(Some(_))),
                "{state} {cell}: {:?}",
                mask_outcome(&staged, ck)
            );
        }
    }
}

/// Значок целиком в кадрах предков судится как раньше: видимая часть — весь кадр, силуэт эталона
/// проходит, другой силуэт расходится.
#[test]
fn icon_inside_its_ancestors_is_judged_as_before() {
    let state = TABLE_EDGE.0;
    for cell in CELLS {
        let passport = passport(state, cell);
        let tree = mirror(&passport);
        let product = Product::parse(&tree.to_string()).unwrap_or_else(|e| panic!("{e}"));
        let node = product
            .keyed(TABLE_WHOLE)
            .unwrap_or_else(|| panic!("узел {TABLE_WHOLE}"));
        let frame = element(&passport, TABLE_WHOLE).frame;
        assert_eq!(
            visible_part(&passport, &product, element(&passport, TABLE_WHOLE), node),
            Ok((frame, product.frame(node))),
            "{cell}"
        );
        let reference = reference_mask(state, cell, TABLE_WHOLE);
        let pixel = painted(&passport, TABLE_WHOLE, reference.clone(), f64::INFINITY);
        let staged = staged_with_masks(state, cell, &passport, &tree, &pixel);
        assert_eq!(mask_outcome(&staged, TABLE_WHOLE), Ok(None), "{cell}");
        let pixel = painted(&passport, TABLE_WHOLE, inverted(&reference), f64::INFINITY);
        let staged = staged_with_masks(state, cell, &passport, &tree, &pixel);
        assert!(
            matches!(mask_outcome(&staged, TABLE_WHOLE), Ok(Some(_))),
            "{cell}"
        );
    }
}

/// Предок с ключом только в паспорте значок не обрезает: тело части без узла продукта не даёт края.
#[test]
fn ancestor_keyed_on_one_side_does_not_cut_the_icon() {
    let (state, ck, ancestor) = TABLE_EDGE;
    let passport = passport(state, "light-normal");
    let mut tree = mirror(&passport);
    tree["components"]
        .as_array_mut()
        .unwrap_or_else(|| panic!("узлы"))
        .retain(|n| n["ck"] != ancestor);
    let product = Product::parse(&tree.to_string()).unwrap_or_else(|e| panic!("{e}"));
    let node = product.keyed(ck).unwrap_or_else(|| panic!("узел {ck}"));
    let frame = element(&passport, ck).frame;
    assert_eq!(
        visible_part(&passport, &product, element(&passport, ck), node),
        Ok((frame, product.frame(node)))
    );
}

/// Частично видимые строка и заголовок группы на краю списка палитры в записях настоящего окна:
/// заголовок «Панели» (`palette-groups`) и первая строка «Проектов» (`palette-providers`).
const PALETTE_EDGE_ROWS: [(&str, &str); 2] = [
    ("palette-groups", "palette.group.3.title"),
    ("palette-providers", "palette.group.5.row.1"),
];

/// Расхождения записи окна состояния по ключу `ck` и его частям.
fn edge_mismatches(state: &str, tree: &Value, ck: &str) -> Vec<Mismatch> {
    let passport = passport(state, "light-normal");
    let prefix = format!("{ck}.");
    run(state, &passport, tree)
        .mismatches
        .into_iter()
        .filter(|m| m.ck == ck || m.ck.starts_with(&prefix))
        .collect()
}

fn palette_record(state: &str) -> Value {
    let path = recorded(&format!("{state}-light-normal.inspect.json"));
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let value: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e}"));
    value["ok"]["ui"]["inspect"].clone()
}

/// Вид списка палитры отдаёт части строки и текст заголовка, пересекающих край списка, как у
/// видимых целиком: записи окна сходятся с паспортом по этим ключам. Без частей — расхождение.
#[test]
fn palette_row_crossing_the_list_edge_gives_its_parts() {
    for (state, ck) in PALETTE_EDGE_ROWS {
        let tree = palette_record(state);
        let list = tree["components"]
            .as_array()
            .and_then(|nodes| nodes.iter().find(|n| n["ck"] == "palette.list"))
            .map(|n| n["frame"].clone())
            .unwrap_or_else(|| panic!("{state}: нет списка"));
        let row = tree["components"]
            .as_array()
            .and_then(|nodes| nodes.iter().find(|n| n["ck"] == ck))
            .map(|n| n["frame"].clone())
            .unwrap_or_else(|| panic!("{state}: нет {ck}"));
        let y = |frame: &Value| frame["y"].as_f64().unwrap_or_default();
        // Начало кадров внизу слева: строка начинается ниже нижнего края списка и заходит в него.
        assert!(
            y(&row) < y(&list),
            "{state}: строка не пересекает край списка"
        );
        assert!(
            y(&row) + row["height"].as_f64().unwrap_or_default() > y(&list),
            "{state}: строка за краем списка"
        );
        assert_eq!(edge_mismatches(state, &tree, ck), [], "{state}");
    }
    // Прежний вид: у строки за краем — один узел без частей, у заголовка — строка без текста.
    let mut tree = palette_record("palette-providers");
    tree["components"]
        .as_array_mut()
        .unwrap_or_else(|| panic!("узлы"))
        .retain(|n| {
            !n["ck"]
                .as_str()
                .is_some_and(|k| k.starts_with("palette.group.5.row.1."))
        });
    let lost = edge_mismatches("palette-providers", &tree, "palette.group.5.row.1");
    assert!(
        lost.iter()
            .any(|m| m.ck == "palette.group.5.row.1.title" && m.field == Field::Composition),
        "{lost:#?}"
    );
}
