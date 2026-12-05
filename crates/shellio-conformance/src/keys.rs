//! Таблица шаблонов ключей сверки (ADR-0037, «Ключ сверки»).
//!
//! Ключ — путь по смыслу из сегментов через точку, без названий, процессов и порядковых id.
//! Номер части, вкладки, пункта — порядок на экране, с единицы. Псевдоэлемент — ключ элемента с
//! суффиксом `::before` или `::after`. Таблица одна: ей следуют `data-ck` прототипа и поле `ck`
//! узлов `ui.inspect` продукта.
//!
//! Подстановки шаблона: `{zone}` — `left|right|center|bottom`, `{n}` — номер с единицы без
//! ведущего нуля, `{button}` — кнопка окна `close|minimize|zoom`, `{tool}` — контрол строки
//! вкладок `split|zoom|restore|menu`, `{column}` — колонка таблицы каталога
//! `check|title|folder|workbenches|sessions|opened|actions`.
//!
//! Шаблон ключа в исключении реестра ([`glob_matches`]) — другое: `*` в нём заменяет один или
//! несколько сегментов, например `*.menu.item.*`.

use std::collections::BTreeSet;

/// Таблица шаблонов ключей сверки.
pub const TEMPLATES: &[&str] = &[
    // Заголовок окна.
    "chrome",
    "chrome.window.{button}",
    "chrome.workspace",
    "chrome.workspace.label",
    "chrome.workspace.count",
    "chrome.workspace.chevron",
    // Поповер воркспейса: строки воркспейсов и действий сверху вниз через обе группы.
    "chrome.workspace.popover",
    "chrome.workspace.popover.title",
    "chrome.workspace.popover.row.{n}",
    "chrome.workspace.popover.row.{n}.check",
    "chrome.workspace.popover.row.{n}.icon",
    "chrome.workspace.popover.row.{n}.label",
    "chrome.workspace.popover.row.{n}.sub",
    "chrome.workspace.popover.row.{n}.count",
    "chrome.workspace.popover.row.{n}.key",
    // Выбор «Проекты в списке»: подсказка шапки, поле, список строк с флажком и текст пустой
    // выдачи, подпись предела с кнопкой каталога, кнопки добавления по порядку.
    "chrome.picker",
    "chrome.picker.title",
    "chrome.picker.hint.key",
    "chrome.picker.hint.text",
    "chrome.picker.field",
    "chrome.picker.list",
    "chrome.picker.list.empty",
    "chrome.picker.row.{n}",
    "chrome.picker.row.{n}.check",
    "chrome.picker.row.{n}.label",
    "chrome.picker.row.{n}.sub",
    "chrome.picker.row.{n}.trail",
    "chrome.picker.count",
    "chrome.picker.catalog",
    "chrome.picker.catalog.label",
    "chrome.picker.action.{n}",
    "chrome.picker.action.{n}.label",
    // Переключатель «Проект и рабочая область»: плашки групп подсказки шапки, строка «Сейчас» с «Вернуть»,
    // поле, две колонки — заголовок, список со строками и текстом пустой колонки, линия между ними.
    "chrome.switcher",
    "chrome.switcher.title",
    "chrome.switcher.hint.{n}.key.{n}",
    "chrome.switcher.now.closed",
    "chrome.switcher.now.label",
    "chrome.switcher.now.project",
    "chrome.switcher.now.dot",
    "chrome.switcher.now.workbench",
    "chrome.switcher.now.removed",
    "chrome.switcher.now.restore",
    "chrome.switcher.now.restore.label",
    "chrome.switcher.field",
    "chrome.switcher.projects.title",
    "chrome.switcher.projects.list",
    "chrome.switcher.projects.list.empty",
    "chrome.switcher.projects.row.{n}",
    "chrome.switcher.projects.row.{n}.icon",
    "chrome.switcher.projects.row.{n}.label",
    "chrome.switcher.projects.row.{n}.sub",
    "chrome.switcher.workbenches.title",
    "chrome.switcher.workbenches.list",
    "chrome.switcher.workbenches.list.empty",
    "chrome.switcher.workbenches.row.{n}",
    "chrome.switcher.workbenches.row.{n}.icon",
    "chrome.switcher.workbenches.row.{n}.label",
    "chrome.switcher.workbenches.row.{n}.sub",
    "chrome.switcher.divider.{n}",
    "chrome.search",
    "chrome.search.icon",
    "chrome.search.label",
    "chrome.search.kbd",
    "chrome.zones",
    "chrome.zones.{zone}",
    "chrome.zones.{zone}.icon",
    "chrome.appearance",
    "chrome.appearance.icon",
    // Строка статуса.
    "status",
    "status.mode",
    // Набранное начало последовательности значками клавиш по правилу `K.kbd`: один значок —
    // `status.prefix`, несколько — `status.prefix.{n}` по порядку.
    "status.prefix",
    "status.prefix.{n}",
    "status.message",
    "status.load",
    "status.load.label",
    "status.load.value",
    // Уведомление в слоте сообщения: точка тона, заголовок, текст, действие и счётчик `+N`;
    // поповер списка с заголовком и строками по порядку сверху вниз.
    "status.toast",
    "status.toast.tone",
    "status.toast.title",
    "status.toast.text",
    "status.toast.action",
    "status.toast.more",
    "status.toast.list",
    "status.toast.list.title",
    "status.toast.list.row.{n}",
    "status.toast.list.row.{n}.label",
    "status.toast.list.row.{n}.sub",
    "status.toast.list.row.{n}.trail",
    // Рабочая область и зоны.
    "workbench",
    "workbench.empty",
    "workbench.empty.title",
    "workbench.empty.hint",
    "workbench.empty.action.{n}",
    "workbench.empty.action.{n}.icon",
    "workbench.empty.action.{n}.label",
    "zone.{zone}",
    "zone.{zone}.divider.{n}",
    "zone.{zone}.part.{n}",
    "zone.{zone}.part.{n}.tabs",
    "zone.{zone}.part.{n}.tabs.tab.{n}",
    "zone.{zone}.part.{n}.tabs.tab.{n}.icon",
    "zone.{zone}.part.{n}.tabs.tab.{n}.label",
    "zone.{zone}.part.{n}.tabs.tab.{n}.close",
    "zone.{zone}.part.{n}.tabs.tab.{n}.close.icon",
    "zone.{zone}.part.{n}.tabs.{tool}",
    "zone.{zone}.part.{n}.tabs.{tool}.icon",
    "zone.{zone}.part.{n}.body",
    "zone.{zone}.part.{n}.body.stub",
    "zone.{zone}.part.{n}.body.stub.label",
    "zone.{zone}.part.{n}.body.stub.expand",
    "zone.{zone}.part.{n}.body.stub.expand.label",
    "zone.{zone}.part.{n}.body.empty",
    "zone.{zone}.part.{n}.body.empty.icon",
    "zone.{zone}.part.{n}.body.empty.title",
    "zone.{zone}.part.{n}.body.empty.hint",
    "zone.{zone}.part.{n}.body.empty.action.{n}",
    "zone.{zone}.part.{n}.body.empty.action.{n}.label",
    "zone.{zone}.part.{n}.body.empty.action.{n}.key",
    // Каталог в центре: строка действий с сегментами разделов и кнопками, строка выбора, таблица
    // с заголовками колонок и строками по порядку выдачи; кнопки строки — по порядку в строке.
    "zone.{zone}.part.{n}.body.toolbar",
    "zone.{zone}.part.{n}.body.toolbar.title",
    "zone.{zone}.part.{n}.body.toolbar.sections",
    "zone.{zone}.part.{n}.body.toolbar.sections.{n}",
    "zone.{zone}.part.{n}.body.toolbar.sections.{n}.label",
    "zone.{zone}.part.{n}.body.toolbar.sections.{n}.count",
    "zone.{zone}.part.{n}.body.toolbar.button.{n}",
    "zone.{zone}.part.{n}.body.toolbar.button.{n}.label",
    "zone.{zone}.part.{n}.body.toolbar.button.{n}.icon",
    "zone.{zone}.part.{n}.body.toolbar.button.{n}.key",
    "zone.{zone}.part.{n}.body.bulk",
    "zone.{zone}.part.{n}.body.bulk.count",
    "zone.{zone}.part.{n}.body.bulk.button.{n}",
    "zone.{zone}.part.{n}.body.bulk.button.{n}.label",
    "zone.{zone}.part.{n}.body.bulk.button.{n}.key",
    "zone.{zone}.part.{n}.body.table",
    "zone.{zone}.part.{n}.body.table.head.{column}",
    "zone.{zone}.part.{n}.body.table.head.{column}.label",
    "zone.{zone}.part.{n}.body.table.head.{column}.box",
    "zone.{zone}.part.{n}.body.table.row.{n}",
    "zone.{zone}.part.{n}.body.table.row.{n}.{column}",
    "zone.{zone}.part.{n}.body.table.row.{n}.{column}.box",
    "zone.{zone}.part.{n}.body.table.row.{n}.{column}.label",
    "zone.{zone}.part.{n}.body.table.row.{n}.{column}.mark",
    "zone.{zone}.part.{n}.body.table.row.{n}.{column}.input",
    "zone.{zone}.part.{n}.body.table.row.{n}.action.{n}",
    "zone.{zone}.part.{n}.body.table.row.{n}.action.{n}.icon",
    // Каталог сбоку и внизу: компактная кнопка раздела, строки списка по порядку выдачи с флажком
    // и кнопками справа, детали проекта — строка «К списку» с крошкой, пары, кнопки действий,
    // раздел «Сессии»; линия колонок низа — `body.divider.{n}` обзора. Настройки: подпись строки
    // контекста разделов `toolbar.title`, строка раздела — подпись `detail.title` и «К разделам».
    "zone.{zone}.part.{n}.body.toolbar.section",
    "zone.{zone}.part.{n}.body.toolbar.section.label",
    "zone.{zone}.part.{n}.body.toolbar.section.key",
    "zone.{zone}.part.{n}.body.list.row.{n}",
    "zone.{zone}.part.{n}.body.list.row.{n}.check",
    "zone.{zone}.part.{n}.body.list.row.{n}.icon",
    "zone.{zone}.part.{n}.body.list.row.{n}.label",
    "zone.{zone}.part.{n}.body.list.row.{n}.input",
    "zone.{zone}.part.{n}.body.list.row.{n}.sub",
    "zone.{zone}.part.{n}.body.list.row.{n}.trail",
    "zone.{zone}.part.{n}.body.list.row.{n}.sessions",
    "zone.{zone}.part.{n}.body.list.row.{n}.action.{n}",
    "zone.{zone}.part.{n}.body.list.row.{n}.action.{n}.icon",
    "zone.{zone}.part.{n}.body.detail.toolbar",
    "zone.{zone}.part.{n}.body.detail.title",
    "zone.{zone}.part.{n}.body.detail.back",
    "zone.{zone}.part.{n}.body.detail.back.icon",
    "zone.{zone}.part.{n}.body.detail.back.label",
    "zone.{zone}.part.{n}.body.detail.crumbs",
    "zone.{zone}.part.{n}.body.detail.crumbs.{n}",
    "zone.{zone}.part.{n}.body.detail.crumbs.sep.{n}",
    "zone.{zone}.part.{n}.body.detail.fact",
    "zone.{zone}.part.{n}.body.detail.fact.{n}.key",
    "zone.{zone}.part.{n}.body.detail.fact.{n}.value",
    "zone.{zone}.part.{n}.body.detail.action.{n}",
    "zone.{zone}.part.{n}.body.detail.action.{n}.label",
    "zone.{zone}.part.{n}.body.detail.action.{n}.key",
    "zone.{zone}.part.{n}.body.detail.section.{n}.title",
    "zone.{zone}.part.{n}.body.detail.section.{n}.detail",
    "zone.{zone}.part.{n}.body.detail.row.{n}",
    "zone.{zone}.part.{n}.body.detail.row.{n}.status",
    "zone.{zone}.part.{n}.body.detail.row.{n}.label",
    "zone.{zone}.part.{n}.body.detail.row.{n}.sub",
    // Список тела панели: разделы и строки по порядку списка сверху вниз, каждые со своим счётом
    // (прокрутка номера не меняет); кнопки — по порядку в строке; оставленный запрос фильтра.
    "zone.{zone}.part.{n}.body.query",
    "zone.{zone}.part.{n}.body.query.icon",
    "zone.{zone}.part.{n}.body.query.label",
    "zone.{zone}.part.{n}.body.query.clear",
    "zone.{zone}.part.{n}.body.section.{n}",
    "zone.{zone}.part.{n}.body.section.{n}.title",
    "zone.{zone}.part.{n}.body.section.{n}.detail",
    "zone.{zone}.part.{n}.body.section.{n}.action.{n}",
    "zone.{zone}.part.{n}.body.section.{n}.action.{n}.icon",
    "zone.{zone}.part.{n}.body.row.{n}",
    "zone.{zone}.part.{n}.body.row.{n}.chevron",
    "zone.{zone}.part.{n}.body.row.{n}.icon",
    "zone.{zone}.part.{n}.body.row.{n}.title",
    "zone.{zone}.part.{n}.body.row.{n}.mark",
    "zone.{zone}.part.{n}.body.row.{n}.action.{n}",
    "zone.{zone}.part.{n}.body.row.{n}.action.{n}.icon",
    "zone.{zone}.part.{n}.body.row.{n}.input",
    // Переключатель строки с ручкой и радио-кнопка строки (`K.toggle`, `K.radio`).
    "zone.{zone}.part.{n}.body.row.{n}.toggle",
    "zone.{zone}.part.{n}.body.row.{n}.toggle.knob",
    "zone.{zone}.part.{n}.body.row.{n}.radio",
    // Плашки клавиш строки (`kbd`) по правилу `K.kbd` подряд через все слоты: одна — `.key`,
    // несколько — `.key.{n}`; часть справа с одними плашками ключа не несёт, «Не назначено» —
    // текст части справа `.trail`.
    "zone.{zone}.part.{n}.body.row.{n}.key",
    "zone.{zone}.part.{n}.body.row.{n}.key.{n}",
    // Баннер тела (`K.banner`): значок тона, заголовок, текст и малые кнопки по порядку.
    "zone.{zone}.part.{n}.body.banner",
    "zone.{zone}.part.{n}.body.banner.icon",
    "zone.{zone}.part.{n}.body.banner.title",
    "zone.{zone}.part.{n}.body.banner.text",
    "zone.{zone}.part.{n}.body.banner.action.{n}",
    "zone.{zone}.part.{n}.body.banner.action.{n}.label",
    // Поле над строками тела (`.form-l` с `.field`, «Найти команду» раздела «Клавиши»): подпись и
    // поле.
    "zone.{zone}.part.{n}.body.form.label",
    "zone.{zone}.part.{n}.body.form.field",
    // Обзор проекта в центре: название с плашкой и кнопкой, поле имени, строка под названием,
    // линии колонок, заметки и части строк; заголовки и строки — счёт списка выше, сквозной через
    // колонки.
    "zone.{zone}.part.{n}.body.title",
    "zone.{zone}.part.{n}.body.chip",
    "zone.{zone}.part.{n}.body.chip.label",
    "zone.{zone}.part.{n}.body.button",
    "zone.{zone}.part.{n}.body.button.label",
    "zone.{zone}.part.{n}.body.input",
    "zone.{zone}.part.{n}.body.sub",
    "zone.{zone}.part.{n}.body.divider.{n}",
    "zone.{zone}.part.{n}.body.note.{n}",
    "zone.{zone}.part.{n}.body.row.{n}.status",
    "zone.{zone}.part.{n}.body.row.{n}.label",
    "zone.{zone}.part.{n}.body.row.{n}.sub",
    "zone.{zone}.part.{n}.body.row.{n}.trail",
    // Строка крошек внизу: крошки и разделители, плашки и кнопки по порядку в строке.
    "zone.{zone}.part.{n}.body.crumbs",
    "zone.{zone}.part.{n}.body.crumbs.{n}",
    "zone.{zone}.part.{n}.body.crumbs.sep.{n}",
    "zone.{zone}.part.{n}.body.chip.{n}",
    "zone.{zone}.part.{n}.body.chip.{n}.label",
    "zone.{zone}.part.{n}.body.button.{n}",
    "zone.{zone}.part.{n}.body.button.{n}.label",
    "zone.{zone}.part.{n}.body.button.{n}.icon",
    // Строка фильтра хоста над телом панели.
    "zone.{zone}.part.{n}.filter",
    "zone.{zone}.part.{n}.filter.icon",
    "zone.{zone}.part.{n}.filter.input",
    // Меню «…» части.
    "zone.{zone}.part.{n}.menu",
    "zone.{zone}.part.{n}.menu.item.{n}",
    "zone.{zone}.part.{n}.menu.item.{n}.label",
    "zone.{zone}.part.{n}.menu.separator.{n}",
    // Выбор «Открыть в новой части».
    "picker",
    "picker.title",
    "picker.item.{n}",
    "picker.item.{n}.label",
    // Sheet: затемнение, плашка с шапкой, тело с содержимым и низ с кнопками по порядку. Форма тела —
    // подпись и поле, строка порядка с клавишей и малыми кнопками, примечание.
    "sheet",
    "sheet.dim",
    "sheet.icon",
    "sheet.title",
    "sheet.sub",
    "sheet.body",
    "sheet.body.content",
    "sheet.body.content.form.label",
    "sheet.body.content.form.field",
    "sheet.body.content.form.order.label",
    "sheet.body.content.form.order.key",
    "sheet.body.content.form.order.up",
    "sheet.body.content.form.order.up.label",
    "sheet.body.content.form.order.down",
    "sheet.body.content.form.order.down.label",
    "sheet.body.content.form.note",
    "sheet.body.content.form.choices.label",
    // Строки тела sheet по `bodyKeys` прототипа: заголовки разделов с правой частью, строки со
    // значком, подписью, пояснением, текстом справа и малыми кнопками по порядку, выборы с радио.
    "sheet.body.content.section.{n}.title",
    "sheet.body.content.section.{n}.detail",
    "sheet.body.content.row.{n}",
    "sheet.body.content.row.{n}.icon",
    "sheet.body.content.row.{n}.label",
    "sheet.body.content.row.{n}.sub",
    "sheet.body.content.row.{n}.trail",
    "sheet.body.content.row.{n}.button.{n}",
    "sheet.body.content.row.{n}.button.{n}.label",
    // Текст в поле `K.pad` по порядку тела и его набор.
    "sheet.body.content.pad.{n}",
    "sheet.body.content.pad.{n}.label",
    "sheet.body.content.opt.{n}",
    "sheet.body.content.opt.{n}.radio",
    "sheet.body.content.opt.{n}.toggle",
    "sheet.body.content.opt.{n}.toggle.knob",
    "sheet.body.content.opt.{n}.label",
    "sheet.body.content.opt.{n}.sub",
    // Баннер тела sheet (`K.banner`) — те же части, что у баннера тела панели.
    "sheet.body.content.banner",
    "sheet.body.content.banner.icon",
    "sheet.body.content.banner.title",
    "sheet.body.content.banner.text",
    "sheet.body.content.banner.action.{n}",
    "sheet.body.content.banner.action.{n}.label",
    // Запись сочетания (`recordKey` прототипа): место записи с подсказкой или плашками клавиш,
    // пояснение, малые кнопки с подписью и плашками клавиш по порядку.
    "sheet.body.content.record",
    "sheet.body.content.record.hint",
    "sheet.body.content.record.key",
    "sheet.body.content.record.key.{n}",
    "sheet.body.content.record.note",
    "sheet.body.content.record.action.{n}",
    "sheet.body.content.record.action.{n}.label",
    "sheet.body.content.record.action.{n}.key",
    "sheet.body.content.record.action.{n}.key.{n}",
    // Форма папок каталога: вкладки, подпись и поле с кнопкой, выбор папок, примечание, строки путей
    // с названием, подписью, кнопками по порядку и галочкой «Показать слева».
    "sheet.body.content.folders.tabs",
    "sheet.body.content.folders.tabs.{n}",
    "sheet.body.content.folders.tabs.{n}.label",
    "sheet.body.content.folders.label",
    "sheet.body.content.folders.field",
    "sheet.body.content.folders.field.button",
    "sheet.body.content.folders.field.button.label",
    "sheet.body.content.folders.choose",
    "sheet.body.content.folders.choose.label",
    "sheet.body.content.folders.note",
    "sheet.body.content.folders.row.{n}",
    "sheet.body.content.folders.row.{n}.label",
    "sheet.body.content.folders.row.{n}.sub",
    "sheet.body.content.folders.row.{n}.button.{n}",
    "sheet.body.content.folders.row.{n}.button.{n}.label",
    "sheet.body.content.folders.row.{n}.pick",
    "sheet.body.content.folders.row.{n}.show",
    "sheet.body.content.folders.row.{n}.show.check",
    "sheet.body.content.folders.row.{n}.show.label",
    "sheet.footer",
    "sheet.note",
    "sheet.action.{n}",
    "sheet.action.{n}.label",
    "sheet.action.{n}.key",
    "sheet.action.{n}.key.{n}",
    // Палитра.
    "palette",
    "palette.header",
    "palette.header.icon",
    "palette.query",
    "palette.category",
    "palette.escape",
    "palette.list",
    "palette.group.{n}",
    "palette.group.{n}.title",
    "palette.group.{n}.row.{n}",
    "palette.group.{n}.row.{n}.icon",
    "palette.group.{n}.row.{n}.title",
    "palette.group.{n}.row.{n}.detail",
    "palette.group.{n}.row.{n}.key",
    "palette.group.{n}.row.{n}.key.{n}",
    "palette.empty",
    "palette.footer",
    "palette.footer.hint.{n}",
    "palette.footer.hint.{n}.key",
    "palette.footer.hint.{n}.key.{n}",
    "palette.footer.hint.{n}.label",
    // Подсказка which-key.
    "whichkey",
    "whichkey.prefix",
    "whichkey.prefix.{n}",
    "whichkey.title",
    "whichkey.item.{n}",
    "whichkey.item.{n}.key",
    "whichkey.item.{n}.key.{n}",
    "whichkey.item.{n}.label",
    // Метки `f`: номер — исходный номер цели.
    "hints.item.{n}",
    "hints.item.{n}.typed",
    "hints.item.{n}.remaining",
    // Командная строка `:`.
    "cmdline",
    "cmdline.prompt",
    "cmdline.input",
];

const PSEUDO: [&str; 2] = ["::before", "::after"];

fn placeholder_matches(placeholder: &str, segment: &str) -> bool {
    match placeholder {
        "{zone}" => matches!(segment, "left" | "right" | "center" | "bottom"),
        "{n}" => {
            !segment.is_empty()
                && !segment.starts_with('0')
                && segment.bytes().all(|b| b.is_ascii_digit())
        }
        "{button}" => matches!(segment, "close" | "minimize" | "zoom"),
        "{tool}" => matches!(segment, "split" | "zoom" | "restore" | "menu"),
        "{column}" => matches!(
            segment,
            "check" | "title" | "folder" | "workbenches" | "sessions" | "opened" | "actions"
        ),
        literal => literal == segment,
    }
}

fn template_matches(template: &str, key: &str) -> bool {
    let mut template = template.split('.');
    let mut key = key.split('.');
    loop {
        match (template.next(), key.next()) {
            (None, None) => return true,
            (Some(t), Some(k)) if placeholder_matches(t, k) => {}
            _ => return false,
        }
    }
}

/// Шаблон таблицы, которому соответствует ключ, с учётом суффикса псевдоэлемента.
pub fn template_of(key: &str) -> Option<&'static str> {
    let base = PSEUDO
        .iter()
        .find_map(|suffix| key.strip_suffix(suffix))
        .unwrap_or(key);
    TEMPLATES
        .iter()
        .copied()
        .find(|template| template_matches(template, base))
}

/// Шаблоны плашек наложения (ADR-0037, правило «Закрытое наложением»): sheet, поповеры воркспейса
/// и уведомлений, переключатель, выбор проекта, палитра, плитка which-key и меню части. Затемнение sheet и кнопка
/// «…» строки вкладок плашками не являются.
pub const OVERLAY_PLATES: &[&str] = &[
    "sheet",
    "chrome.workspace.popover",
    "status.toast.list",
    "chrome.switcher",
    "chrome.picker",
    "palette",
    "whichkey",
    "zone.{zone}.part.{n}.menu",
];

/// Ключ — плашка наложения [`OVERLAY_PLATES`]; псевдоэлемент плашки плашкой не считается.
pub fn overlay_plate(key: &str) -> bool {
    !PSEUDO.iter().any(|suffix| key.ends_with(suffix))
        && template_of(key).is_some_and(|template| OVERLAY_PLATES.contains(&template))
}

/// Ключ соответствует таблице шаблонов.
pub fn check_key(key: &str) -> Result<(), String> {
    template_of(key)
        .map(|_| ())
        .ok_or_else(|| format!("ключ «{key}» не соответствует таблице шаблонов"))
}

/// Ключи уникальны.
pub fn check_unique<'a>(keys: impl IntoIterator<Item = &'a str>) -> Result<(), String> {
    let mut seen = BTreeSet::new();
    for key in keys {
        if !seen.insert(key) {
            return Err(format!("ключ «{key}» повторяется"));
        }
    }
    Ok(())
}

/// Шаблон ключа исключения: сегменты через точку, `*` — один или несколько сегментов.
pub fn glob_matches(pattern: &str, key: &str) -> bool {
    let pattern: Vec<&str> = pattern.split('.').collect();
    let key: Vec<&str> = key.split('.').collect();
    glob_from(&pattern, &key)
}

fn glob_from(pattern: &[&str], key: &[&str]) -> bool {
    match pattern.split_first() {
        None => key.is_empty(),
        Some((&"*", rest)) => (1..=key.len()).any(|taken| glob_from(rest, &key[taken..])),
        Some((segment, rest)) => key
            .split_first()
            .is_some_and(|(k, key_rest)| k == segment && glob_from(rest, key_rest)),
    }
}

/// Шаблон ключа исключения правильный: непустые сегменты, `*` — только целым сегментом.
pub fn check_glob(pattern: &str) -> Result<(), String> {
    if pattern
        .split('.')
        .all(|segment| !segment.is_empty() && (segment == "*" || !segment.contains('*')))
    {
        Ok(())
    } else {
        Err(format!("шаблон ключа «{pattern}» неправильный"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_plates_are_templates_and_spare_their_parts_and_the_scrim() {
        for template in OVERLAY_PLATES {
            assert!(TEMPLATES.contains(template), "{template}");
        }
        for key in [
            "sheet",
            "chrome.workspace.popover",
            "status.toast.list",
            "chrome.switcher",
            "chrome.picker",
            "palette",
            "whichkey",
            "zone.center.part.1.menu",
            "zone.right.part.2.menu",
        ] {
            assert!(overlay_plate(key), "{key}");
        }
        for key in [
            "sheet.dim",
            "sheet::after",
            "sheet.body",
            "chrome.workspace",
            "chrome.switcher.field",
            "status.toast.list.row.1",
            "status.toast.title",
            "palette.list",
            "picker",
            "zone.center.part.1.tabs.menu",
            "zone.center.part.1.menu.item.1",
            "zone.center.part.1",
        ] {
            assert!(!overlay_plate(key), "{key}");
        }
    }

    #[test]
    fn keys_section_of_the_settings_body_keys_its_field_banner_and_row_badges() {
        for key in [
            "zone.center.part.1.body.form.label",
            "zone.left.part.2.body.form.field",
            "zone.center.part.1.body.banner",
            "zone.center.part.1.body.banner.action.1.label",
            "zone.bottom.part.1.body.row.4.key",
            "zone.bottom.part.1.body.row.4.key.2",
            "zone.center.part.1.body.row.5.trail",
        ] {
            assert!(template_of(key).is_some(), "{key}");
        }
        assert_eq!(template_of("zone.center.part.1.body.form"), None);
    }

    #[test]
    fn filter_row_keys_belong_to_a_part_and_not_to_its_body() {
        for key in [
            "zone.center.part.1.filter",
            "zone.right.part.2.filter.icon",
            "zone.bottom.part.1.filter.input",
        ] {
            assert_eq!(check_key(key), Ok(()), "{key}");
            assert!(!glob_matches("zone.*.body.*", key), "{key}");
        }
        for key in [
            "zone.center.part.1.body.filter",
            "zone.center.filter",
            "zone.center.part.1.filter.label",
        ] {
            assert!(check_key(key).is_err(), "{key}");
        }
    }

    #[test]
    fn body_list_keys_are_sections_rows_and_the_left_query() {
        use crate::cdp::kind_of;
        use crate::fields::ElementKind;
        for (tag, key, kind) in [
            (
                "button",
                "zone.left.part.1.body.query",
                ElementKind::Control,
            ),
            ("svg", "zone.left.part.1.body.query.icon", ElementKind::Icon),
            (
                "span",
                "zone.left.part.1.body.query.label",
                ElementKind::Text,
            ),
            (
                "svg",
                "zone.left.part.1.body.query.clear",
                ElementKind::Icon,
            ),
            (
                "div",
                "zone.left.part.1.body.section.1",
                ElementKind::Container,
            ),
            (
                "span",
                "zone.left.part.1.body.section.1.title",
                ElementKind::Text,
            ),
            (
                "span",
                "zone.left.part.1.body.section.2.detail",
                ElementKind::Text,
            ),
            (
                "button",
                "zone.left.part.1.body.section.1.action.1",
                ElementKind::Control,
            ),
            (
                "svg",
                "zone.left.part.1.body.section.2.action.2.icon",
                ElementKind::Icon,
            ),
            (
                "button",
                "zone.right.part.2.body.row.1",
                ElementKind::Control,
            ),
            (
                "svg",
                "zone.left.part.1.body.row.1.chevron",
                ElementKind::Icon,
            ),
            (
                "svg",
                "zone.left.part.1.body.row.12.icon",
                ElementKind::Icon,
            ),
            (
                "span",
                "zone.left.part.1.body.row.3.title",
                ElementKind::Text,
            ),
            (
                "span",
                "zone.left.part.1.body.row.3.mark",
                ElementKind::Text,
            ),
            (
                "span",
                "zone.left.part.1.body.row.3.action.1",
                ElementKind::Control,
            ),
            (
                "svg",
                "zone.left.part.1.body.row.3.action.2.icon",
                ElementKind::Icon,
            ),
            ("div", "zone.left.part.1.body.row.4", ElementKind::Container),
            (
                "input",
                "zone.left.part.1.body.row.4.input",
                ElementKind::Text,
            ),
        ] {
            assert_eq!(check_key(key), Ok(()), "{key}");
            assert!(glob_matches("zone.*.body.*", key), "{key}");
            assert_eq!(kind_of(tag, key), kind, "{tag} {key}");
        }
        for key in [
            "zone.left.part.1.body.row",
            "zone.left.part.1.body.row.0",
            "zone.left.part.1.body.row.1.detail",
            "zone.left.part.1.body.section.1.mark",
            "zone.left.part.1.body.section.title",
            "zone.left.part.1.row.1",
            "zone.left.part.1.body.query.input",
        ] {
            assert!(check_key(key).is_err(), "{key}");
        }
        // Кнопкой становится только кнопка строки: подпись с номером в другом месте — текст.
        assert_eq!(
            kind_of("span", "palette.footer.hint.1.key.2"),
            ElementKind::Text
        );
        assert_eq!(
            kind_of("span", "zone.left.part.1.body.empty.action.1"),
            ElementKind::Text
        );
    }

    #[test]
    fn overview_and_crumb_keys_are_parts_of_the_body() {
        use crate::cdp::kind_of;
        use crate::fields::ElementKind;
        for (tag, key, kind) in [
            ("span", "zone.center.part.1.body.title", ElementKind::Text),
            ("span", "zone.center.part.1.body.chip", ElementKind::Plate),
            (
                "span",
                "zone.center.part.1.body.chip.label",
                ElementKind::Text,
            ),
            (
                "button",
                "zone.center.part.1.body.button",
                ElementKind::Control,
            ),
            (
                "span",
                "zone.center.part.1.body.button.label",
                ElementKind::Text,
            ),
            ("input", "zone.center.part.1.body.input", ElementKind::Text),
            ("span", "zone.center.part.1.body.sub", ElementKind::Text),
            (
                "div",
                "zone.center.part.1.body.divider.1",
                ElementKind::Container,
            ),
            ("span", "zone.center.part.1.body.note.1", ElementKind::Text),
            (
                "span",
                "zone.center.part.1.body.row.2.status",
                ElementKind::Container,
            ),
            (
                "svg",
                "zone.center.part.1.body.row.3.icon",
                ElementKind::Icon,
            ),
            (
                "span",
                "zone.center.part.1.body.row.3.label",
                ElementKind::Text,
            ),
            (
                "span",
                "zone.center.part.1.body.row.3.sub",
                ElementKind::Text,
            ),
            (
                "span",
                "zone.center.part.1.body.row.3.trail",
                ElementKind::Text,
            ),
            (
                "span",
                "zone.bottom.part.1.body.crumbs",
                ElementKind::Container,
            ),
            (
                "span",
                "zone.bottom.part.1.body.crumbs.3",
                ElementKind::Text,
            ),
            (
                "i",
                "zone.bottom.part.1.body.crumbs.sep.2",
                ElementKind::Text,
            ),
            ("span", "zone.bottom.part.1.body.chip.1", ElementKind::Plate),
            (
                "span",
                "zone.bottom.part.1.body.chip.1.label",
                ElementKind::Text,
            ),
            (
                "button",
                "zone.bottom.part.1.body.button.4",
                ElementKind::Control,
            ),
            (
                "span",
                "zone.bottom.part.1.body.button.1.label",
                ElementKind::Text,
            ),
            (
                "svg",
                "zone.bottom.part.1.body.button.4.icon",
                ElementKind::Icon,
            ),
        ] {
            assert_eq!(check_key(key), Ok(()), "{key}");
            assert!(glob_matches("zone.*.body.*", key), "{key}");
            assert_eq!(kind_of(tag, key), kind, "{tag} {key}");
        }
        for key in [
            "zone.center.part.1.body.divider",
            "zone.center.part.1.body.note",
            "zone.bottom.part.1.body.crumbs.sep",
            "zone.bottom.part.1.body.chip.0",
            "zone.bottom.part.1.body.button.1.key",
        ] {
            assert!(check_key(key).is_err(), "{key}");
        }
        // Плашка и строка крошек вне тела — прежние правила.
        assert_eq!(kind_of("span", "status.mode"), ElementKind::Text);
    }

    #[test]
    fn prefix_keys_are_key_badges_of_the_status_line() {
        use crate::cdp::kind_of;
        use crate::fields::ElementKind;
        use crate::registry::Surface;
        for key in ["status.prefix", "status.prefix.1", "status.prefix.2"] {
            assert_eq!(check_key(key), Ok(()), "{key}");
            assert!(Surface::Statusline.owns(key), "{key}");
            assert_eq!(kind_of("kbd", key), ElementKind::Badge, "{key}");
        }
        for key in ["status.prefix.0", "status.prefix.1.key", "status.hint.1"] {
            assert!(check_key(key).is_err(), "{key}");
        }
    }

    #[test]
    fn toast_keys_take_their_element_kinds() {
        use crate::cdp::kind_of;
        use crate::fields::ElementKind;
        for (tag, key, kind) in [
            ("span", "status.toast", ElementKind::Container),
            ("span", "status.toast.tone", ElementKind::Container),
            ("span", "status.toast.title", ElementKind::Text),
            ("span", "status.toast.text", ElementKind::Text),
            ("button", "status.toast.action", ElementKind::Control),
            ("button", "status.toast.more", ElementKind::Control),
            ("div", "status.toast.list", ElementKind::Plate),
            ("span", "status.toast.list.title", ElementKind::Text),
            ("div", "status.toast.list.row.2", ElementKind::Container),
            ("span", "status.toast.list.row.2.label", ElementKind::Text),
            ("span", "status.toast.list.row.2.trail", ElementKind::Text),
        ] {
            assert_eq!(check_key(key), Ok(()), "{key}");
            assert_eq!(kind_of(tag, key), kind, "{tag} {key}");
        }
    }

    #[test]
    fn workspace_popover_keys_take_their_element_kinds() {
        use crate::cdp::kind_of;
        use crate::fields::ElementKind;
        use crate::registry::Surface;
        for (tag, key, kind) in [
            ("div", "chrome.workspace.popover", ElementKind::Plate),
            ("span", "chrome.workspace.popover.title", ElementKind::Text),
            (
                "div",
                "chrome.workspace.popover.row.2",
                ElementKind::Container,
            ),
            (
                "svg",
                "chrome.workspace.popover.row.2.check",
                ElementKind::Icon,
            ),
            (
                "svg",
                "chrome.workspace.popover.row.4.icon",
                ElementKind::Icon,
            ),
            (
                "span",
                "chrome.workspace.popover.row.1.label",
                ElementKind::Text,
            ),
            (
                "span",
                "chrome.workspace.popover.row.1.sub",
                ElementKind::Text,
            ),
            (
                "kbd",
                "chrome.workspace.popover.row.7.key",
                ElementKind::Badge,
            ),
        ] {
            assert_eq!(check_key(key), Ok(()), "{key}");
            assert_eq!(kind_of(tag, key), kind, "{tag} {key}");
            assert!(Surface::Layout.owns(key), "{key}");
        }
        assert!(check_key("chrome.workspace.popover.row.1.trail").is_err());
    }

    #[test]
    fn switcher_keys_take_their_element_kinds() {
        use crate::cdp::kind_of;
        use crate::fields::ElementKind;
        use crate::registry::Surface;
        for (tag, key, kind) in [
            ("div", "chrome.switcher", ElementKind::Plate),
            ("span", "chrome.switcher.title", ElementKind::Text),
            ("kbd", "chrome.switcher.hint.1.key.2", ElementKind::Badge),
            ("span", "chrome.switcher.now.closed", ElementKind::Text),
            ("b", "chrome.switcher.now.project", ElementKind::Text),
            ("span", "chrome.switcher.now.workbench", ElementKind::Text),
            (
                "button",
                "chrome.switcher.now.restore",
                ElementKind::Control,
            ),
            (
                "span",
                "chrome.switcher.now.restore.label",
                ElementKind::Text,
            ),
            (
                "div",
                "chrome.switcher.projects.list",
                ElementKind::Container,
            ),
            (
                "div",
                "chrome.switcher.workbenches.list.empty",
                ElementKind::Text,
            ),
            (
                "div",
                "chrome.switcher.projects.row.2",
                ElementKind::Container,
            ),
            (
                "svg",
                "chrome.switcher.workbenches.row.1.icon",
                ElementKind::Icon,
            ),
            (
                "span",
                "chrome.switcher.projects.row.1.sub",
                ElementKind::Text,
            ),
            ("div", "chrome.switcher.divider.1", ElementKind::Container),
        ] {
            assert_eq!(check_key(key), Ok(()), "{key}");
            assert_eq!(kind_of(tag, key), kind, "{tag} {key}");
            assert!(Surface::Layout.owns(key), "{key}");
        }
        assert!(check_key("chrome.switcher.hint.1.text").is_err());
        assert!(check_key("chrome.switcher.now.area").is_err());
    }

    #[test]
    fn sheet_body_row_and_option_keys_take_their_element_kinds() {
        use crate::cdp::kind_of;
        use crate::fields::ElementKind;
        for (tag, key, kind) in [
            (
                "span",
                "sheet.body.content.section.2.title",
                ElementKind::Text,
            ),
            (
                "span",
                "sheet.body.content.section.2.detail",
                ElementKind::Text,
            ),
            ("div", "sheet.body.content.row.3", ElementKind::Container),
            ("svg", "sheet.body.content.row.3.icon", ElementKind::Icon),
            ("span", "sheet.body.content.row.3.label", ElementKind::Text),
            ("span", "sheet.body.content.row.3.sub", ElementKind::Text),
            ("span", "sheet.body.content.row.3.trail", ElementKind::Text),
            (
                "button",
                "sheet.body.content.row.3.button.2",
                ElementKind::Control,
            ),
            (
                "span",
                "sheet.body.content.row.3.button.2.label",
                ElementKind::Text,
            ),
            ("div", "sheet.body.content.opt.1", ElementKind::Container),
            ("span", "sheet.body.content.opt.1.radio", ElementKind::Plate),
            ("b", "sheet.body.content.opt.1.label", ElementKind::Text),
            ("span", "sheet.body.content.opt.1.sub", ElementKind::Text),
            (
                "span",
                "sheet.body.content.opt.4.toggle",
                ElementKind::Plate,
            ),
            (
                "i",
                "sheet.body.content.opt.4.toggle.knob",
                ElementKind::Plate,
            ),
            (
                "label",
                "sheet.body.content.form.choices.label",
                ElementKind::Text,
            ),
        ] {
            assert_eq!(check_key(key), Ok(()), "{key}");
            assert_eq!(kind_of(tag, key), kind, "{tag} {key}");
        }
        assert!(check_key("sheet.body.content.section.1").is_err());
        assert!(check_key("sheet.body.content.opt.1.key").is_err());
    }

    /// Переключатель строки тела с ручкой `<ck>.knob`, радио-кнопка строки и плашка тела с подписью
    /// `<ck>.label` — плитки без своего текста, подпись — текст.
    #[test]
    fn body_row_switch_and_chip_keys_take_their_element_kinds() {
        use crate::cdp::kind_of;
        use crate::fields::ElementKind;
        for (tag, key, kind) in [
            (
                "span",
                "zone.center.part.1.body.row.4.toggle",
                ElementKind::Plate,
            ),
            (
                "i",
                "zone.center.part.1.body.row.4.toggle.knob",
                ElementKind::Plate,
            ),
            (
                "span",
                "zone.right.part.2.body.row.1.radio",
                ElementKind::Plate,
            ),
            ("span", "zone.center.part.1.body.chip.2", ElementKind::Plate),
            (
                "span",
                "zone.center.part.1.body.chip.2.label",
                ElementKind::Text,
            ),
        ] {
            assert_eq!(check_key(key), Ok(()), "{key}");
            assert_eq!(kind_of(tag, key), kind, "{tag} {key}");
        }
        assert!(check_key("zone.center.part.1.body.row.4.radio.knob").is_err());
        assert!(check_key("zone.center.part.1.body.row.4.toggle.label").is_err());
    }

    #[test]
    fn project_picker_keys_take_their_element_kinds() {
        use crate::cdp::kind_of;
        use crate::fields::ElementKind;
        use crate::registry::Surface;
        for (tag, key, kind) in [
            ("div", "chrome.picker", ElementKind::Plate),
            ("span", "chrome.picker.title", ElementKind::Text),
            ("kbd", "chrome.picker.hint.key", ElementKind::Badge),
            ("span", "chrome.picker.hint.text", ElementKind::Text),
            ("input", "chrome.picker.field", ElementKind::Text),
            ("div", "chrome.picker.list", ElementKind::Container),
            ("div", "chrome.picker.list.empty", ElementKind::Text),
            ("div", "chrome.picker.row.3", ElementKind::Container),
            ("span", "chrome.picker.row.3.check", ElementKind::Plate),
            ("span", "chrome.picker.row.3.label", ElementKind::Text),
            ("span", "chrome.picker.row.3.sub", ElementKind::Text),
            ("span", "chrome.picker.row.3.trail", ElementKind::Text),
            ("span", "chrome.picker.count", ElementKind::Text),
            ("button", "chrome.picker.catalog", ElementKind::Control),
            ("span", "chrome.picker.catalog.label", ElementKind::Text),
            ("button", "chrome.picker.action.2", ElementKind::Control),
            ("span", "chrome.picker.action.2.label", ElementKind::Text),
        ] {
            assert_eq!(check_key(key), Ok(()), "{key}");
            assert_eq!(kind_of(tag, key), kind, "{tag} {key}");
            assert!(Surface::Layout.owns(key), "{key}");
        }
        assert!(check_key("chrome.picker.body").is_err());
        assert!(check_key("chrome.picker.row.1.key").is_err());
        // Отметка строки поповера воркспейса — по-прежнему значок.
        assert_eq!(
            kind_of("svg", "chrome.workspace.popover.row.1.check"),
            ElementKind::Icon
        );
    }

    #[test]
    fn catalog_folder_form_keys_take_their_element_kinds() {
        use crate::cdp::kind_of;
        use crate::fields::ElementKind;
        use crate::registry::Surface;
        let base = "sheet.body.content.folders";
        for (tag, part, kind) in [
            ("span", "tabs", ElementKind::Plate),
            ("button", "tabs.2", ElementKind::Control),
            ("span", "tabs.2.label", ElementKind::Text),
            ("label", "label", ElementKind::Text),
            ("textarea", "field", ElementKind::Text),
            ("input", "field", ElementKind::Text),
            ("button", "field.button", ElementKind::Control),
            ("span", "field.button.label", ElementKind::Text),
            ("div", "note", ElementKind::Text),
            ("div", "row.1", ElementKind::Container),
            ("span", "row.1.label", ElementKind::Text),
            ("span", "row.1.sub", ElementKind::Text),
            ("button", "row.1.button.2", ElementKind::Control),
            ("span", "row.1.button.2.label", ElementKind::Text),
            ("span", "row.1.pick", ElementKind::Plate),
            ("span", "row.1.show", ElementKind::Container),
            ("span", "row.1.show.check", ElementKind::Plate),
            ("span", "row.1.show.label", ElementKind::Text),
        ] {
            let key = format!("{base}.{part}");
            assert_eq!(check_key(&key), Ok(()), "{key}");
            assert_eq!(kind_of(tag, &key), kind, "{tag} {key}");
            assert!(Surface::Layout.owns(&key), "{key}");
        }
        assert_eq!(check_key(&format!("{base}.choose.label")), Ok(()));
        assert!(check_key(&format!("{base}.row.1.trail")).is_err());
        assert!(check_key(&format!("{base}.add")).is_err());
    }

    #[test]
    fn sheet_form_keys_take_their_element_kinds() {
        use crate::cdp::kind_of;
        use crate::fields::ElementKind;
        use crate::registry::Surface;
        for (tag, key, kind) in [
            ("div", "sheet", ElementKind::Plate),
            ("div", "sheet.dim", ElementKind::Container),
            ("svg", "sheet.icon", ElementKind::Icon),
            ("div", "sheet.title", ElementKind::Text),
            ("div", "sheet.sub", ElementKind::Text),
            ("div", "sheet.body", ElementKind::Container),
            ("div", "sheet.body.content", ElementKind::Container),
            ("label", "sheet.body.content.form.label", ElementKind::Text),
            ("input", "sheet.body.content.form.field", ElementKind::Text),
            (
                "label",
                "sheet.body.content.form.order.label",
                ElementKind::Text,
            ),
            (
                "kbd",
                "sheet.body.content.form.order.key",
                ElementKind::Badge,
            ),
            (
                "button",
                "sheet.body.content.form.order.up",
                ElementKind::Control,
            ),
            (
                "span",
                "sheet.body.content.form.order.down.label",
                ElementKind::Text,
            ),
            ("div", "sheet.body.content.form.note", ElementKind::Text),
            ("div", "sheet.footer", ElementKind::Container),
            ("button", "sheet.action.3", ElementKind::Control),
            ("span", "sheet.action.3.label", ElementKind::Text),
            ("kbd", "sheet.action.3.key", ElementKind::Badge),
        ] {
            assert_eq!(check_key(key), Ok(()), "{key}");
            assert_eq!(kind_of(tag, key), kind, "{tag} {key}");
            assert!(Surface::Layout.owns(key), "{key}");
        }
        assert!(check_key("sheet.body.content.form.field.input").is_err());
    }

    #[test]
    fn which_key_keys_are_a_floating_plate_of_the_layout_surface() {
        use crate::cdp::kind_of;
        use crate::fields::ElementKind;
        use crate::registry::Surface;
        for key in [
            "whichkey",
            "whichkey.prefix",
            "whichkey.prefix.2",
            "whichkey.title",
            "whichkey.item.3",
            "whichkey.item.1.key",
            "whichkey.item.1.key.2",
            "whichkey.item.14.label",
        ] {
            assert_eq!(check_key(key), Ok(()), "{key}");
            assert!(Surface::Layout.owns(key), "{key}");
        }
        assert!(check_key("whichkey.item.1.title").is_err());
        assert_eq!(kind_of("div", "whichkey"), ElementKind::Plate);
        assert_eq!(kind_of("div", "whichkey.item.1"), ElementKind::Container);
        assert_eq!(kind_of("kbd", "whichkey.item.1.key"), ElementKind::Badge);
        assert_eq!(kind_of("b", "whichkey.item.1.label"), ElementKind::Text);
        assert_eq!(kind_of("span", "whichkey.title"), ElementKind::Text);
    }

    #[test]
    fn hint_keys_are_plates_of_the_layout_surface() {
        use crate::cdp::kind_of;
        use crate::fields::ElementKind;
        use crate::registry::Surface;
        for key in [
            "hints.item.1",
            "hints.item.28",
            "hints.item.3.typed",
            "hints.item.240.remaining",
        ] {
            assert_eq!(check_key(key), Ok(()), "{key}");
            assert!(Surface::Layout.owns(key), "{key}");
        }
        assert!(check_key("hints.item.1.label").is_err());
        assert_eq!(kind_of("span", "hints.item.7"), ElementKind::Plate);
        assert_eq!(kind_of("em", "hints.item.7.typed"), ElementKind::Text);
        assert_eq!(kind_of("span", "hints.item.7.remaining"), ElementKind::Text);
    }

    #[test]
    fn palette_keys_belong_to_the_palette_surface() {
        use crate::cdp::kind_of;
        use crate::fields::ElementKind;
        use crate::registry::Surface;
        for key in [
            "palette",
            "palette.query",
            "palette.group.2.title",
            "palette.group.1.row.3.key.2",
            "palette.footer.hint.1.key.2",
            "palette.empty",
        ] {
            assert_eq!(check_key(key), Ok(()), "{key}");
            assert!(Surface::Palette.owns(key), "{key}");
        }
        assert!(check_key("palette.row.1").is_err());
        assert!(!Surface::Palette.owns("status.message"));
        assert!(!Surface::Palette.owns("palettes"));
        assert_eq!(kind_of("div", "palette"), ElementKind::Plate);
        assert_eq!(kind_of("span", "palette.category"), ElementKind::Badge);
        assert_eq!(kind_of("div", "palette.empty"), ElementKind::Text);
        assert_eq!(
            kind_of("span", "palette.footer.hint.2"),
            ElementKind::Container
        );
        assert_eq!(kind_of("div", "palette.group.1.title"), ElementKind::Text);
        assert_eq!(
            kind_of("button", "palette.group.1.row.1"),
            ElementKind::Control
        );
    }

    #[test]
    fn row_badges_and_banner_keys_take_their_element_kinds() {
        use crate::cdp::kind_of;
        use crate::fields::ElementKind;
        for (tag, key, kind) in [
            (
                "kbd",
                "zone.center.part.1.body.row.3.key",
                ElementKind::Badge,
            ),
            (
                "kbd",
                "zone.left.part.1.body.row.12.key.4",
                ElementKind::Badge,
            ),
            (
                "span",
                "zone.center.part.1.body.row.5.trail",
                ElementKind::Text,
            ),
            (
                "div",
                "zone.center.part.1.body.banner",
                ElementKind::Container,
            ),
            (
                "svg",
                "zone.center.part.1.body.banner.icon",
                ElementKind::Icon,
            ),
            (
                "b",
                "zone.bottom.part.2.body.banner.title",
                ElementKind::Text,
            ),
            (
                "span",
                "zone.center.part.1.body.banner.text",
                ElementKind::Text,
            ),
            (
                "button",
                "zone.center.part.1.body.banner.action.1",
                ElementKind::Control,
            ),
            (
                "span",
                "zone.center.part.1.body.banner.action.1.label",
                ElementKind::Text,
            ),
            ("div", "sheet.body.content.banner", ElementKind::Container),
            ("svg", "sheet.body.content.banner.icon", ElementKind::Icon),
            ("b", "sheet.body.content.banner.title", ElementKind::Text),
            ("span", "sheet.body.content.banner.text", ElementKind::Text),
            (
                "button",
                "sheet.body.content.banner.action.2",
                ElementKind::Control,
            ),
        ] {
            assert_eq!(check_key(key), Ok(()), "{key}");
            assert_eq!(kind_of(tag, key), kind, "{key}");
        }
        for key in [
            "zone.center.part.1.body.row.3.key.0",
            "zone.center.part.1.body.row.3.key.1.2",
            "zone.center.part.1.body.banner.action",
            "zone.center.part.1.body.banner.sub",
            "sheet.body.banner",
        ] {
            assert!(check_key(key).is_err(), "{key}");
        }
    }
}
