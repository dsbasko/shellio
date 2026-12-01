//! Цели меток `f` (правило «Метки» плана наложений): видимые доступные элементы окна с действием
//! из узлов `ui.inspect`. Порядок целей — порядок документа прототипа (`overlays.js:260`): заголовок
//! окна, зоны левая, центральная, нижняя и правая, в части — строка вкладок, затем тело, в конце
//! строка статуса. Метка цели зависит от её номера, поэтому порядок — часть вида.

use std::collections::HashMap;

use shellio_control::{ComponentView, Rect};

/// Наименьшая сторона цели, как у прототипа.
const MIN_SIDE: f64 = 4.0;
/// Порядок зон в документе прототипа.
const ZONES: [&str; 4] = ["left", "center", "bottom", "right"];
/// Кнопки заголовка окна в порядке прототипа.
const CHROME: [&str; 9] = [
    "chrome.window.close",
    "chrome.window.minimize",
    "chrome.window.zoom",
    "chrome.workspace",
    "chrome.search",
    "chrome.zones.left",
    "chrome.zones.bottom",
    "chrome.zones.right",
    "chrome.appearance",
];
/// Кнопки строки вкладок после вкладок.
const TOOLS: [&str; 3] = ["split", "zoom", "menu"];
/// Кнопки строки статуса в порядке прототипа: плашка режима, затем действие уведомления и
/// счётчик `+N` (`toastHtml` после `statusLeft`).
const STATUS: [&str; 3] = ["status.mode", "status.toast.action", "status.toast.more"];
/// Корни плавающих поверхностей: цель под ними перекрыта.
const FLOATING: [&str; 4] = ["picker", "palette", "menu", "whichkey"];

/// Цель метки: ключ цели и её кадр в окне владельца.
#[derive(Clone, Debug, PartialEq)]
pub struct HintTarget {
    /// Ключ сверки узла, а у строки списка без ключа — имя узла в `ui.inspect`.
    pub key: String,
    /// Имя узла в `ui.inspect`: по нему цель находится заново в момент нажатия.
    pub id: String,
    /// Идентичность вида узла: по ней окно нажимает цель.
    pub object: u64,
    pub frame: Rect,
}

/// Место цели в порядке документа.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
    Chrome(usize),
    /// Зона, часть, затем место внутри части.
    Part(usize, u32, InPart),
    Status(usize),
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum InPart {
    Tab(u32),
    Tool(usize),
    /// Тело: кнопка «Развернуть», затем строки сверху вниз (номер строки во входе).
    Body(usize),
}

/// Цели меток по узлам `ui.inspect`, не больше [`shellio_keymap::MAX_HINT_TARGETS`].
pub fn hint_targets(nodes: &[ComponentView]) -> Vec<HintTarget> {
    let by_id: HashMap<&str, &ComponentView> =
        nodes.iter().map(|node| (node.id.as_str(), node)).collect();
    let floating: Vec<&ComponentView> = nodes
        .iter()
        .filter(|node| node.visible && node.ck.as_deref().is_some_and(is_floating_root))
        .collect();
    let mut targets: Vec<(Place, HintTarget)> = nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| node.visible && node.enabled != Some(false))
        .filter(|(_, node)| node.frame.width >= MIN_SIDE && node.frame.height >= MIN_SIDE)
        .filter_map(|(index, node)| place(node, index, &by_id).map(|place| (place, node)))
        .filter(|(_, node)| shown(node, &by_id))
        .filter(|(_, node)| !covered(node, &floating, &by_id))
        .map(|(place, node)| {
            let key = node.ck.clone().unwrap_or_else(|| node.id.clone());
            (
                place,
                HintTarget {
                    key,
                    id: node.id.clone(),
                    object: node.object,
                    frame: node.frame,
                },
            )
        })
        .collect();
    targets.sort_by(|a, b| a.0.cmp(&b.0));
    targets
        .into_iter()
        .map(|(_, target)| target)
        .take(shellio_keymap::MAX_HINT_TARGETS)
        .collect()
}

/// Цель с именем узла `id` в окне на момент нажатия: цели собираются заново по тем же правилам.
/// `None` — цель исчезла, скрыта, перекрыта или отключена с открытия меток.
pub fn retarget(nodes: &[ComponentView], id: &str) -> Option<HintTarget> {
    hint_targets(nodes)
        .into_iter()
        .find(|target| target.id == id)
}

/// Плавающая поверхность: окна поверх сцены, меню части и открытая строка фильтра части, которая
/// лежит поверх строки вкладок.
fn is_floating_root(ck: &str) -> bool {
    FLOATING.contains(&ck)
        || (matches!(ck.split('.').nth(4), Some("menu" | "filter")) && ck.split('.').count() == 5)
}

/// Место узла с действием; `None` — узел не цель.
fn place(
    node: &ComponentView,
    index: usize,
    by_id: &HashMap<&str, &ComponentView>,
) -> Option<Place> {
    if body_control(node, by_id) {
        let (zone, part) = owning_part(node, by_id)?;
        return Some(Place::Part(zone, part, InPart::Body(index)));
    }
    let ck = node.ck.as_deref()?;
    if let Some(n) = CHROME.iter().position(|key| *key == ck) {
        return Some(Place::Chrome(n));
    }
    if let Some(n) = STATUS.iter().position(|key| *key == ck) {
        return Some(Place::Status(n));
    }
    let parts: Vec<&str> = ck.split('.').collect();
    let ["zone", zone, "part", part, rest @ ..] = parts.as_slice() else {
        return None;
    };
    let zone = ZONES.iter().position(|name| name == zone)?;
    let part: u32 = part.parse().ok()?;
    let in_part = match rest {
        ["tabs", "tab", n] => InPart::Tab(n.parse().ok()?),
        ["tabs", tool] => InPart::Tool(TOOLS.iter().position(|name| name == tool)?),
        ["body", "stub", "expand"] => InPart::Body(index),
        _ => return None,
    };
    Some(Place::Part(zone, part, in_part))
}

/// Элемент тела с действием, как `[data-do]` прототипа: строка списка или таблицы, сегмент и
/// кнопка строки действий (`K.seg`, `K.btn` в `K.ctx`), кнопка деталей (`.cat-actions`), флажок
/// заголовка и ячейки таблицы, кнопка ячейки таблицы. Флажок и кнопки внутри строки дерева и списка (`.row[data-do]`) прототип
/// целями не считает, а `tr` таблицы — не `.row`: строка таблицы и её флажок и кнопки — отдельные
/// цели. Порядок узлов тела во входе —
/// порядок документа: строка действий, заголовок таблицы, строки сверху вниз, в строке — сама
/// строка, затем её части слева направо.
fn body_control(node: &ComponentView, by_id: &HashMap<&str, &ComponentView>) -> bool {
    let parent = || {
        node.parent
            .as_deref()
            .and_then(|id| by_id.get(id))
            .map(|parent| parent.class.as_str())
    };
    match node.class.as_str() {
        "ListRow" | "Segment" => true,
        "CheckBox" => matches!(parent(), Some("TableCell" | "TableHeadCell")),
        "BarButton" => matches!(parent(), Some("ContextBar" | "FactSheet")),
        "IconButton" => parent() == Some("TableCell"),
        _ => false,
    }
}

/// Зона и часть ближайшего предка с ключом `zone.<зона>.part.<n>`.
fn owning_part(
    node: &ComponentView,
    by_id: &HashMap<&str, &ComponentView>,
) -> Option<(usize, u32)> {
    ancestors(node, by_id).find_map(|parent| {
        let ck = parent.ck.as_deref()?;
        let parts: Vec<&str> = ck.split('.').collect();
        match parts.as_slice() {
            ["zone", zone, "part", part, ..] => Some((
                ZONES.iter().position(|name| name == zone)?,
                part.parse().ok()?,
            )),
            _ => None,
        }
    })
}

fn ancestors<'a>(
    node: &'a ComponentView,
    by_id: &'a HashMap<&str, &'a ComponentView>,
) -> impl Iterator<Item = &'a ComponentView> + 'a {
    let mut next = node.parent.as_deref();
    std::iter::from_fn(move || {
        let parent = by_id.get(next?).copied()?;
        next = parent.parent.as_deref();
        Some(parent)
    })
}

fn center(frame: &Rect) -> (f64, f64) {
    (frame.x + frame.width / 2.0, frame.y + frame.height / 2.0)
}

fn contains(frame: &Rect, (x, y): (f64, f64)) -> bool {
    x >= frame.x && x <= frame.x + frame.width && y >= frame.y && y <= frame.y + frame.height
}

/// Цель видна: все предки видимы, и середина цели внутри каждого предка с ненулевым кадром
/// (строка за краем прокрутки списка, вкладка за краем строки вкладок).
fn shown(node: &ComponentView, by_id: &HashMap<&str, &ComponentView>) -> bool {
    let middle = center(&node.frame);
    ancestors(node, by_id).all(|parent| {
        parent.visible
            && (parent.frame.width <= 0.0
                || parent.frame.height <= 0.0
                || contains(&parent.frame, middle))
    })
}

/// Середину цели закрывает плавающая поверхность, которая ей не предок.
fn covered(
    node: &ComponentView,
    floating: &[&ComponentView],
    by_id: &HashMap<&str, &ComponentView>,
) -> bool {
    let middle = center(&node.frame);
    floating.iter().any(|surface| {
        surface.id != node.id
            && contains(&surface.frame, middle)
            && !ancestors(node, by_id).any(|parent| parent.id == surface.id)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, ck: Option<&str>, parent: Option<&str>, frame: [f64; 4]) -> ComponentView {
        ComponentView {
            id: id.to_owned(),
            class: if id.contains(".row.") {
                "ListRow"
            } else {
                "View"
            }
            .to_owned(),
            object: 0,
            parent: parent.map(str::to_owned),
            ck: ck.map(str::to_owned),
            frame: Rect {
                x: frame[0],
                y: frame[1],
                width: frame[2],
                height: frame[3],
            },
            visible: true,
            first_responder: false,
            enabled: None,
            role: None,
            label: None,
            help: None,
            selected: None,
            expanded: None,
            animation_keys: 0,
            style: None,
            truncated: None,
            state: None,
        }
    }

    /// Окно p15 в сокращении: узлы идут не в порядке документа.
    fn window() -> Vec<ComponentView> {
        vec![
            node(
                "status.mode",
                Some("status.mode"),
                Some("status"),
                [0.0, 0.0, 112.0, 25.0],
            ),
            node("status", Some("status"), None, [0.0, 0.0, 1180.0, 25.0]),
            node(
                "right",
                Some("zone.right.part.1"),
                None,
                [800.0, 30.0, 380.0, 640.0],
            ),
            node(
                "right.tab",
                Some("zone.right.part.1.tabs.tab.1"),
                Some("right"),
                [807.0, 644.0, 100.0, 26.0],
            ),
            node(
                "right.body",
                Some("zone.right.part.1.body"),
                Some("right"),
                [803.0, 33.0, 370.0, 606.0],
            ),
            node(
                "right.list",
                None,
                Some("right.body"),
                [803.0, 33.0, 370.0, 606.0],
            ),
            node(
                "right.list.row.b",
                None,
                Some("right.list"),
                [803.0, 587.0, 370.0, 26.0],
            ),
            node(
                "right.list.row.a",
                None,
                Some("right.list"),
                [803.0, 613.0, 370.0, 26.0],
            ),
            node(
                "right.list.row.z",
                None,
                Some("right.list"),
                [803.0, 7.0, 370.0, 26.0],
            ),
            node(
                "center",
                Some("zone.center.part.1"),
                None,
                [240.0, 270.0, 560.0, 400.0],
            ),
            node(
                "center.menu",
                Some("zone.center.part.1.tabs.menu"),
                Some("center"),
                [767.0, 646.0, 22.0, 22.0],
            ),
            node(
                "center.split",
                Some("zone.center.part.1.tabs.split"),
                Some("center"),
                [719.0, 646.0, 22.0, 22.0],
            ),
            node(
                "center.tab2",
                Some("zone.center.part.1.tabs.tab.2"),
                Some("center"),
                [363.0, 644.0, 129.0, 26.0],
            ),
            node(
                "center.tab1",
                Some("zone.center.part.1.tabs.tab.1"),
                Some("center"),
                [241.0, 644.0, 120.0, 26.0],
            ),
            node(
                "center.close",
                Some("zone.center.part.1.tabs.tab.1.close"),
                Some("center"),
                [339.0, 648.0, 16.0, 16.0],
            ),
            node(
                "bottom",
                Some("zone.bottom.part.1"),
                None,
                [240.0, 30.0, 560.0, 240.0],
            ),
            node(
                "bottom.tab",
                Some("zone.bottom.part.1.tabs.tab.1"),
                Some("bottom"),
                [241.0, 238.0, 120.0, 26.0],
            ),
            node(
                "chrome.appearance",
                Some("chrome.appearance"),
                None,
                [1142.0, 688.0, 28.0, 24.0],
            ),
            node(
                "chrome.window.close",
                Some("chrome.window.close"),
                None,
                [9.0, 693.0, 14.0, 14.0],
            ),
            node(
                "chrome.search",
                Some("chrome.search"),
                None,
                [360.0, 687.0, 460.0, 26.0],
            ),
        ]
    }

    fn keys(nodes: &[ComponentView]) -> Vec<String> {
        hint_targets(nodes)
            .into_iter()
            .map(|target| target.key)
            .collect()
    }

    #[test]
    fn targets_follow_the_document_order_of_the_prototype() {
        assert_eq!(
            keys(&window()),
            [
                "chrome.window.close",
                "chrome.search",
                "chrome.appearance",
                "zone.center.part.1.tabs.tab.1",
                "zone.center.part.1.tabs.tab.2",
                "zone.center.part.1.tabs.split",
                "zone.center.part.1.tabs.menu",
                "zone.bottom.part.1.tabs.tab.1",
                "zone.right.part.1.tabs.tab.1",
                // Строки — по порядку узлов `ui.inspect`, ключа сверки у них нет.
                "right.list.row.b",
                "right.list.row.a",
                "status.mode",
            ]
        );
    }

    fn classed(id: &str, class: &str, parent: &str, frame: [f64; 4]) -> ComponentView {
        let mut node = node(id, None, Some(parent), frame);
        node.class = class.to_owned();
        node
    }

    /// Каталог в центре: строка действий, общий флажок, строки таблицы с флажками и кнопками.
    /// Узлы идут в порядке `ui.inspect` вида каталога — порядке документа прототипа.
    fn catalog() -> Vec<ComponentView> {
        let mut nodes = vec![
            node(
                "c",
                Some("zone.center.part.1"),
                None,
                [240.0, 270.0, 560.0, 400.0],
            ),
            node(
                "c.body",
                Some("zone.center.part.1.body"),
                Some("c"),
                [241.0, 271.0, 558.0, 364.0],
            ),
            classed("c.bar", "ContextBar", "c.body", [241.0, 601.0, 558.0, 34.0]),
            classed(
                "c.bar.sections",
                "Segments",
                "c.bar",
                [253.0, 606.0, 224.0, 24.0],
            ),
        ];
        for (n, x) in [(1, 254.0), (2, 310.0), (3, 400.0)] {
            nodes.push(classed(
                &format!("c.bar.sections.{n}"),
                "Segment",
                "c.bar.sections",
                [x, 607.0, 50.0, 22.0],
            ));
        }
        nodes.push(classed(
            "c.bar.count",
            "Label",
            "c.bar",
            [490.0, 610.0, 60.0, 16.0],
        ));
        for (n, x) in [(1, 600.0), (2, 680.0), (3, 740.0)] {
            nodes.push(classed(
                &format!("c.bar.button.{n}"),
                "BarButton",
                "c.bar",
                [x, 607.0, 50.0, 22.0],
            ));
        }
        nodes.extend([
            classed(
                "c.list",
                "DataTable",
                "c.body",
                [241.0, 271.0, 558.0, 330.0],
            ),
            classed(
                "c.list.head",
                "TableHead",
                "c.list",
                [241.0, 575.0, 558.0, 26.0],
            ),
            classed(
                "c.list.head.check",
                "TableHeadCell",
                "c.list.head",
                [241.0, 575.0, 34.0, 26.0],
            ),
            classed(
                "c.list.head.check.box",
                "CheckBox",
                "c.list.head.check",
                [251.0, 581.0, 14.0, 14.0],
            ),
        ]);
        for (row, y) in [("p1", 547.0), ("p2", 519.0)] {
            let id = format!("c.list.row.{row}");
            nodes.push(classed(&id, "ListRow", "c.list", [241.0, y, 558.0, 28.0]));
            let check = format!("{id}.check");
            nodes.push(classed(&check, "TableCell", &id, [241.0, y, 34.0, 28.0]));
            nodes.push(classed(
                &format!("{check}.box"),
                "CheckBox",
                &check,
                [251.0, y + 7.0, 14.0, 14.0],
            ));
            let actions = format!("{id}.actions");
            nodes.push(classed(&actions, "TableCell", &id, [723.0, y, 76.0, 28.0]));
            for (action, x) in [("plus", 733.0), ("more", 755.0)] {
                nodes.push(classed(
                    &format!("{id}.action.{action}"),
                    "IconButton",
                    &actions,
                    [x, y + 3.0, 22.0, 22.0],
                ));
            }
        }
        nodes
    }

    #[test]
    fn catalog_body_targets_follow_the_document_order_of_the_prototype() {
        let mut nodes = catalog();
        // Отключённая кнопка строки действий — не цель, как и раньше.
        if let Some(node) = nodes.iter_mut().find(|node| node.id == "c.bar.button.2") {
            node.enabled = Some(false);
        }
        assert_eq!(
            keys(&nodes),
            [
                "c.bar.sections.1",
                "c.bar.sections.2",
                "c.bar.sections.3",
                "c.bar.button.1",
                "c.bar.button.3",
                "c.list.head.check.box",
                "c.list.row.p1",
                "c.list.row.p1.check.box",
                "c.list.row.p1.action.plus",
                "c.list.row.p1.action.more",
                "c.list.row.p2",
                "c.list.row.p2.check.box",
                "c.list.row.p2.action.plus",
                "c.list.row.p2.action.more",
            ]
        );
    }

    #[test]
    fn crumb_and_tree_row_buttons_stay_out_of_the_targets() {
        let mut nodes = window();
        // Кнопка строки крошек (`CrumbBar`) и кнопка-значок вне ячейки таблицы — не цели:
        // правило прототипа для них не задано, сцена `hints-f-label` держит 29 целей.
        nodes.push(classed(
            "right.crumbs",
            "CrumbBar",
            "right.body",
            [803.0, 600.0, 370.0, 34.0],
        ));
        nodes.push(classed(
            "right.crumbs.button.1",
            "BarButton",
            "right.crumbs",
            [1100.0, 606.0, 60.0, 22.0],
        ));
        nodes.push(classed(
            "right.list.row.a.action.more",
            "IconButton",
            "right.list.row.a",
            [1140.0, 615.0, 22.0, 22.0],
        ));
        assert_eq!(keys(&nodes), keys(&window()));
    }

    /// Строка списка каталога сбоку (`K.row` с `lead`): цель — сама строка; её флажок и кнопки в
    /// части справа (`.row[data-do]` прототипа) — не цели.
    #[test]
    fn catalog_list_row_parts_stay_out_of_the_targets() {
        let mut nodes = window();
        nodes.push(classed(
            "right.list.row.a.check",
            "CheckBox",
            "right.list.row.a",
            [811.0, 619.0, 14.0, 14.0],
        ));
        nodes.push(classed(
            "right.list.row.a.trail",
            "RowTrail",
            "right.list.row.a",
            [1112.0, 615.0, 50.0, 22.0],
        ));
        for (action, x) in [("minus", 1112.0), ("more", 1140.0)] {
            nodes.push(classed(
                &format!("right.list.row.a.action.{action}"),
                "IconButton",
                "right.list.row.a.trail",
                [x, 615.0, 22.0, 22.0],
            ));
        }
        assert_eq!(keys(&nodes), keys(&window()));
    }

    /// Кнопки деталей каталога (`.cat-actions`, `K.btn` с `data-do`) — цели меток, как кнопки
    /// строки действий.
    #[test]
    fn catalog_detail_buttons_are_targets() {
        let mut nodes = window();
        nodes.push(classed(
            "right.detail",
            "FactSheet",
            "right.body",
            [803.0, 33.0, 370.0, 400.0],
        ));
        nodes.push(classed(
            "right.detail.action.open",
            "BarButton",
            "right.detail",
            [815.0, 300.0, 80.0, 22.0],
        ));
        let mut want = keys(&window());
        want.push("right.detail.action.open".to_owned());
        let mut got = keys(&nodes);
        want.sort();
        got.sort();
        assert_eq!(got, want);
    }

    #[test]
    fn toast_buttons_follow_the_mode_plate() {
        let mut nodes = window();
        nodes.push(node(
            "status.toast.more",
            Some("status.toast.more"),
            Some("status"),
            [600.0, 3.0, 24.0, 18.0],
        ));
        nodes.push(node(
            "status.toast.action",
            Some("status.toast.action"),
            Some("status"),
            [520.0, 1.0, 70.0, 22.0],
        ));
        let keys = keys(&nodes);
        assert_eq!(
            keys[keys.len() - 3..],
            ["status.mode", "status.toast.action", "status.toast.more"]
        );
    }

    #[test]
    fn hidden_clipped_and_disabled_targets_get_no_label() {
        let mut nodes = window();
        for node in &mut nodes {
            match node.id.as_str() {
                "center.split" => node.enabled = Some(false),
                "bottom" => node.visible = false,
                _ => {}
            }
        }
        // Панель невыбранной вкладки скрыта (`visible: false`, без ключа), её строки скрыты с ней.
        let mut hidden = node(
            "right.other",
            None,
            Some("right"),
            [803.0, 33.0, 370.0, 606.0],
        );
        hidden.visible = false;
        nodes.push(hidden);
        nodes.push(node(
            "right.other.row.q",
            None,
            Some("right.other"),
            [803.0, 613.0, 370.0, 26.0],
        ));
        let keys = keys(&nodes);
        assert!(!keys.iter().any(|key| key == "right.other.row.q"));
        // Кнопка невыбранной вкладки остаётся целью, как в прототипе.
        assert!(
            keys.iter()
                .any(|key| key == "zone.center.part.1.tabs.tab.2")
        );
        assert!(!keys.iter().any(|key| key.contains("split")));
        assert!(!keys.iter().any(|key| key.starts_with("zone.bottom")));
        // Строка за нижним краем списка (y 7 при начале списка 33) меток не получает.
        assert!(!keys.iter().any(|key| key == "right.list.row.z"));
        // Крестик вкладки — не цель.
        assert!(!keys.iter().any(|key| key.ends_with("tab.1.close")));
    }

    #[test]
    fn floating_surfaces_cover_targets_under_them() {
        let mut nodes = window();
        nodes.push(node(
            "menu",
            Some("zone.center.part.1.menu"),
            None,
            [600.0, 400.0, 200.0, 260.0],
        ));
        nodes.push(node(
            "menu.item",
            Some("zone.center.part.1.menu.item.1"),
            Some("menu"),
            [600.0, 600.0, 200.0, 26.0],
        ));
        let keys = keys(&nodes);
        assert!(!keys.iter().any(|key| key == "zone.center.part.1.tabs.menu"));
        assert!(
            keys.iter()
                .any(|key| key == "zone.center.part.1.tabs.tab.1")
        );
    }

    #[test]
    fn an_open_filter_row_covers_the_tab_strip_buttons_under_it() {
        let mut nodes = window();
        nodes.push(node(
            "center.filter",
            Some("zone.center.part.1.filter"),
            Some("center"),
            [600.0, 640.0, 195.0, 26.0],
        ));
        let keys = keys(&nodes);
        assert!(!keys.iter().any(|key| key == "zone.center.part.1.tabs.menu"));
        assert!(
            keys.iter()
                .any(|key| key == "zone.center.part.1.tabs.tab.1")
        );
    }

    #[test]
    fn a_target_is_found_again_by_its_node_name_at_press_time() {
        let mut nodes = window();
        for (object, node) in (1..).zip(nodes.iter_mut()) {
            node.object = object;
        }
        let opened = hint_targets(&nodes);
        let row = opened
            .iter()
            .find(|target| target.id == "right.list.row.a")
            .cloned()
            .expect("строка списка — цель");
        assert_eq!(retarget(&nodes, &row.id), Some(row.clone()));

        // Строка сдвинулась прокруткой: нажимается тот же вид с новым кадром.
        let mut moved = nodes.clone();
        if let Some(node) = moved.iter_mut().find(|node| node.id == row.id) {
            node.frame.y = 400.0;
        }
        let found = retarget(&moved, &row.id).expect("сдвинутая строка видна");
        assert_eq!((found.object, found.frame.y), (row.object, 400.0));

        // Исчезнувшая, отключённая, ушедшая за край и перекрытая цели не нажимаются.
        let gone: Vec<ComponentView> = nodes
            .iter()
            .filter(|node| node.id != row.id)
            .cloned()
            .collect();
        assert_eq!(retarget(&gone, &row.id), None);
        let mut disabled = nodes.clone();
        for node in &mut disabled {
            if node.id == "center.split" {
                node.enabled = Some(false);
            }
        }
        assert_eq!(retarget(&disabled, "center.split"), None);
        let mut clipped = nodes.clone();
        if let Some(node) = clipped.iter_mut().find(|node| node.id == row.id) {
            node.frame.y = 7.0;
        }
        assert_eq!(retarget(&clipped, &row.id), None);
        let mut covered = nodes.clone();
        covered.push(node(
            "picker",
            Some("picker"),
            None,
            [800.0, 580.0, 380.0, 80.0],
        ));
        assert_eq!(retarget(&covered, &row.id), None);
        // Имя, которого не было среди целей, целью не становится.
        assert_eq!(retarget(&nodes, "right.body"), None);
    }

    #[test]
    fn targets_stop_at_the_label_limit() {
        let mut nodes = vec![node(
            "body",
            Some("zone.right.part.1.body"),
            None,
            [0.0, 0.0, 0.0, 0.0],
        )];
        nodes.extend((0..300).map(|n| {
            node(
                &format!("list.row.{n}"),
                None,
                Some("body"),
                [0.0, f64::from(n) * 26.0, 300.0, 26.0],
            )
        }));
        let targets = hint_targets(&nodes);
        assert_eq!(targets.len(), shellio_keymap::MAX_HINT_TARGETS);
        assert_eq!(targets[0].id, "list.row.0");
    }
}
