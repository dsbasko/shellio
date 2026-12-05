//! Sheet окна владельца на главном потоке: один вид [`Sheet`] на всё время окна. Слой sheet ведёт
//! маршрутизатор клавиш (`key_router`): окно открывает и закрывает их вместе. Чей sheet открыт,
//! решает, что делает его действие.
//!
//! Sheet тела панели и тела Home закрывает любое его действие и любой другой путь; исход закрытия
//! тело получает методом вида ([`Notice`]), а не исходом запроса.

use shellio::bodies::SheetBody;
use shellio::home::HomeSheet;
use shellio::key_record::{self, ConflictAction, RecordAction, RecordButton, Surface};
use shellio::restore_sheet::RestorePrompt;
use shellio::workspace_form::Form;
use shellio_appkit::{
    App, BannerState, BannerTone, BarButton, ButtonKind, InspectNode, MainWindow, Sheet,
    SheetAction, SheetBodyContent, SheetButton, SheetContent, SheetFormIntent, SheetPart,
    SheetRecord, SheetRow,
};
use shellio_control::{KeymapSheetView, SheetActionView, SheetOwnerView, SheetStateView};
use shellio_core::ProjectId;
use shellio_keymap::{Context, context_title};
use shellio_plugin_view::SheetEvent;
use shellio_theme::AppTheme;

/// Чей открытый sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetOwner {
    /// Пробный sheet галереи `gallery.sheet`: любое действие закрывает его.
    Gallery,
    /// Sheet тела панели своего поколения: любое действие закрывает его и уходит телу.
    Panel(SheetBody),
    /// Форма воркспейса окна: что делает действие, решает окно.
    Workspace(Form),
    /// Sheet тела вида Home своего поколения: любое действие закрывает его и уходит телу.
    Home(HomeSheet),
    /// Форма каталога окна своего поколения: этап формы держит окно, что делает действие, решает
    /// оно же.
    Catalog(u64),
    /// Sheet переноса окна своего поколения: состав и замок держит окно.
    Move(u64),
    /// «Вернуть и открыть» окна: что открыть после возврата, решает окно.
    Restore(RestorePrompt),
    /// Форма новой рабочей области окна в этом проекте: что делает действие, решает окно.
    Workbench(ProjectId),
    /// Sheet записи сочетания или конфликта клавиш окна: сеанс держит оконная модель записи
    /// ([`key_record::Recorder`]), что делает действие, решает она.
    Keymap(Surface),
}

/// Тело-владелец sheet, которому уходит исход: тело панели или тело Home.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Teller {
    Panel(SheetBody),
    Home(HomeSheet),
}

impl SheetOwner {
    fn view(self) -> SheetOwnerView {
        match self {
            Self::Gallery => SheetOwnerView::Gallery,
            Self::Panel(_) => SheetOwnerView::Panel,
            Self::Workspace(_) => SheetOwnerView::Workspace,
            Self::Home(_) => SheetOwnerView::Home,
            Self::Catalog(_) => SheetOwnerView::Catalog,
            Self::Move(_) => SheetOwnerView::Move,
            Self::Restore(_) => SheetOwnerView::Restore,
            Self::Workbench(_) => SheetOwnerView::Workbench,
            Self::Keymap(surface) => surface.owner(),
        }
    }

    fn panel(self) -> Option<SheetBody> {
        match self {
            Self::Gallery
            | Self::Workspace(_)
            | Self::Home(_)
            | Self::Catalog(_)
            | Self::Move(_)
            | Self::Restore(_)
            | Self::Workbench(_)
            | Self::Keymap(_) => None,
            Self::Panel(body) => Some(body),
        }
    }

    /// Тело, которому уходит исход sheet; у пробного sheet и форм окна его нет.
    fn teller(self) -> Option<Teller> {
        match self {
            Self::Gallery
            | Self::Workspace(_)
            | Self::Catalog(_)
            | Self::Move(_)
            | Self::Restore(_)
            | Self::Workbench(_)
            | Self::Keymap(_) => None,
            Self::Panel(body) => Some(Teller::Panel(body)),
            Self::Home(body) => Some(Teller::Home(body)),
        }
    }
}

/// Почему sheet закрывается.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closing {
    /// Нажато действие номер `n`.
    Action(usize),
    /// Закрыт без действия: `Esc`, закрытие или пересоздание окна, сброс галереи, уход тела из
    /// показанной рабочей области.
    Dismiss,
    /// Тела-владельца больше нет: сообщать некому.
    Gone,
}

/// Исход sheet для тела-владельца.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Notice {
    pub body: Teller,
    pub event: SheetEvent,
}

/// Владелец открытого sheet без вида: кто и какой исход получает при закрытии и замене.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Owners {
    open: Option<SheetOwner>,
}

impl Owners {
    /// Sheet владельца `owner` открыт вместо прежнего. Замена sheet другого тела — закрытие без
    /// действия для него; тот же владелец показывает новый состав, и его действие не бросается.
    pub fn open(&mut self, owner: SheetOwner) -> Option<Notice> {
        let previous = self.open.replace(owner)?;
        let body = previous.teller().filter(|_| previous != owner)?;
        Some(Notice {
            body,
            event: SheetEvent::Dismissed,
        })
    }

    /// Sheet закрыт по причине `closing`. Исход получает только тело-владелец, которое ещё живо.
    pub fn close(&mut self, closing: Closing) -> Option<Notice> {
        let body = self.open.take()?.teller()?;
        let event = match closing {
            Closing::Action(index) => SheetEvent::Action(index),
            Closing::Dismiss => SheetEvent::Dismissed,
            Closing::Gone => return None,
        };
        Some(Notice { body, event })
    }

    pub fn owner(&self) -> Option<SheetOwner> {
        self.open
    }
}

/// Что открывается: владелец и состав.
pub struct SheetOpen {
    pub owner: SheetOwner,
    pub content: SheetContent,
}

/// Sheet окна.
pub struct SheetUi {
    view: Sheet,
    owners: Owners,
    content: Option<SheetContent>,
    /// Имя в поле формы воркспейса: поле его держит, окно читает при действии.
    form_name: String,
}

impl SheetUi {
    /// `on_action` получает номер нажатой кнопки, `on_form` — намерение формы тела на главном
    /// потоке изнутри AppKit; оба не должны синхронно трогать sheet.
    pub fn new(
        app: &App,
        theme: &AppTheme,
        on_action: impl Fn(usize) + 'static,
        on_form: impl Fn(SheetFormIntent) + 'static,
    ) -> SheetUi {
        SheetUi {
            view: Sheet::new(app, theme, on_action, on_form),
            owners: Owners::default(),
            content: None,
            form_name: String::new(),
        }
    }

    /// Показывает sheet `open` в окне `window` вместо открытого. Возвращает действия подвала для
    /// слоя маршрутизатора и исход для тела, чей sheet заменён. Новая форма отдаёт ввод своему полю.
    pub fn open(
        &mut self,
        window: &MainWindow,
        open: SheetOpen,
    ) -> (Vec<SheetAction>, Option<Notice>) {
        let fresh = self.owners.owner() != Some(open.owner);
        self.view.set_content(open.content.clone());
        self.view.show(window);
        if fresh {
            self.view.focus_form();
        }
        let notice = self.owners.open(open.owner);
        self.content = Some(open.content);
        (self.view.actions(), notice)
    }

    /// Новый состав открытого sheet того же владельца: доступность кнопок, примечание, строка
    /// порядка. Возвращает действия подвала для слоя маршрутизатора; `None` — состав тот же или
    /// sheet закрыт.
    pub fn update(
        &mut self,
        window: &MainWindow,
        content: SheetContent,
    ) -> Option<Vec<SheetAction>> {
        if !self.is_open() || self.content.as_ref() == Some(&content) {
            return None;
        }
        self.view.set_content(content.clone());
        self.view.show(window);
        self.content = Some(content);
        Some(self.view.actions())
    }

    /// Имя в поле формы воркспейса.
    pub fn form_name(&self) -> &str {
        &self.form_name
    }

    pub fn set_form_name(&mut self, name: String) {
        self.form_name = name;
    }

    /// Прячет sheet по причине `closing`; ввод, который ещё у него, возвращается прежнему
    /// ответчику. Возвращает исход для тела-владельца.
    pub fn close(&mut self, closing: Closing) -> Option<Notice> {
        if !self.is_open() {
            return None;
        }
        self.content = None;
        self.view.hide();
        self.owners.close(closing)
    }

    pub fn owner(&self) -> Option<SheetOwner> {
        self.owners.owner()
    }

    pub fn is_open(&self) -> bool {
        self.owners.owner().is_some()
    }

    /// Отдаёт ввод полю формы тела: вкладка формы сменилась, а поле прежней спрятано.
    pub fn focus_form(&self) {
        if self.is_open() {
            self.view.focus_form();
        }
    }

    /// Переводит фокус по кругу контролов sheet.
    pub fn focus_step(&self, forward: bool) -> bool {
        self.is_open() && self.view.focus_step(forward)
    }

    /// Нажимает контрол sheet под фокусом.
    pub fn press(&self) -> bool {
        self.is_open() && self.view.press()
    }

    pub fn set_theme(&self, theme: &AppTheme) {
        self.view.set_theme(theme);
    }

    /// Узлы `ui.inspect`; пусто, пока sheet закрыт.
    pub fn inspect(&self) -> Vec<InspectNode> {
        if !self.is_open() {
            return Vec::new();
        }
        self.view.inspect()
    }

    /// Состав для `ui.overlay`; запись сеанса sheet записи и конфликта — `keymap`.
    pub fn view_state(&self, keymap: Option<KeymapSheetView>) -> Option<SheetStateView> {
        let owner = self.owners.owner()?;
        let content = self.content.as_ref()?;
        Some(SheetStateView {
            owner: owner.view(),
            panel: owner.panel().map(|body| body.panel),
            ck: content.ck.clone(),
            title: content.title.clone(),
            actions: content
                .buttons
                .iter()
                .map(|button| SheetActionView {
                    title: button.title.clone(),
                    kind: kind_name(button.kind).to_owned(),
                    enabled: button.enabled,
                    key: button.key.clone(),
                })
                .collect(),
            focus_action: self.view.focused_action(),
            focused: self.view.holds_focus(),
            keymap: keymap.filter(|_| matches!(owner, SheetOwner::Keymap(_))),
        })
    }
}

/// Состав sheet «Записать сочетание» по записи сеанса `view` оконной модели записи
/// ([`key_record::Recorder::view`]): название цели под заголовком, место записи с аккордами или
/// подсказкой, пояснение, баннер ошибки сеанса, малые кнопки «Добавить Enter» и «Очистить запись»,
/// подвал «Отменить» и «Сохранить».
pub fn record_content(view: &KeymapSheetView) -> SheetContent {
    SheetContent {
        ck: key_record::CK.to_owned(),
        icon: Some(key_record::ICON.to_owned()),
        title: key_record::RECORD_TITLE.to_owned(),
        sub: Some(view.title.clone()),
        note: None,
        width: Some(key_record::RECORD_WIDTH),
        body: SheetBodyContent::Record(SheetRecord {
            chords: view.chords.clone(),
            hint: key_record::RECORD_HINT.to_owned(),
            note: key_record::RECORD_NOTE.to_owned(),
            error: view.error.as_ref().map(|error| BannerState {
                tone: BannerTone::Err,
                title: key_record::RECORD_ERROR.to_owned(),
                text: Some(error.clone()),
                actions: Vec::new(),
            }),
            buttons: RecordButton::ALL
                .iter()
                .map(|button| BarButton {
                    id: format!("{button:?}").to_lowercase(),
                    title: button.title().to_owned(),
                    icon: None,
                    kind: ButtonKind::Plain,
                    keys: button.key().map(str::to_owned).into_iter().collect(),
                    tip: button.title().to_owned(),
                })
                .collect(),
        }),
        buttons: RecordAction::ALL
            .iter()
            .map(|action| SheetButton {
                title: action.title().to_owned(),
                kind: if action.primary() {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Plain
                },
                enabled: true,
                key: Some(action.key().to_owned()),
            })
            .collect(),
    }
}

/// Состав открытого sheet записи `surface` по записи сеанса `view`: одна дорога для показа и
/// перерисовки. `title_of` — название цели в общей таблице.
pub fn keymap_content(
    surface: Surface,
    view: &KeymapSheetView,
    title_of: impl Fn(&str, Option<&serde_json::Value>) -> Option<String>,
) -> SheetContent {
    match surface {
        Surface::Record => record_content(view),
        Surface::Conflict => conflict_content(view, title_of),
    }
}

/// Состав sheet «Конфликт клавиш» по записи сеанса `view` с набором эффектов: последовательность
/// записи под заголовком; раздел «Изменяемая команда» с названием цели; раздел «Будут сняты
/// пересекающиеся привязки» строками «название — клавиши — контекст»: одна строка на цель в одном
/// контексте, её клавиши через запятую в порядке набора; без снимаемых привязок раздела нет.
/// Отказ службы после «Заменить» — примечание подвала. Подвал «Отменить», «Записать другое» и
/// главная «Заменить». `title_of` — название цели в общей таблице, без него — имя действия.
pub fn conflict_content(
    view: &KeymapSheetView,
    title_of: impl Fn(&str, Option<&serde_json::Value>) -> Option<String>,
) -> SheetContent {
    let sequence = view
        .effects
        .as_ref()
        .and_then(|effects| effects.write.as_ref())
        .map_or_else(|| view.chords.join(" "), |write| write.sequence.clone());
    let mut groups: Vec<(&str, Option<&serde_json::Value>, &str, Vec<&str>)> = Vec::new();
    for conflict in view.effects.iter().flat_map(|effects| &effects.conflicts) {
        let key = (
            conflict.action.as_str(),
            conflict.args.as_ref(),
            conflict.context.as_str(),
        );
        match groups
            .iter_mut()
            .find(|(action, args, context, _)| (*action, *args, *context) == key)
        {
            Some((.., sequences)) => sequences.push(&conflict.sequence),
            None => groups.push((key.0, key.1, key.2, vec![&conflict.sequence])),
        }
    }
    let mut parts = vec![
        SheetPart::Section {
            title: key_record::CONFLICT_CHANGED.to_owned(),
            count: None,
        },
        SheetPart::Pad {
            text: view.title.clone(),
        },
    ];
    if !groups.is_empty() {
        parts.push(SheetPart::Section {
            title: key_record::CONFLICT_REMOVED.to_owned(),
            count: None,
        });
    }
    parts.extend(
        groups
            .into_iter()
            .enumerate()
            .map(|(n, (action, args, context, sequences))| {
                SheetPart::Row(SheetRow {
                    id: (n + 1).to_string(),
                    icon: None,
                    title: title_of(action, args).unwrap_or_else(|| action.to_owned()),
                    sub: Some(sequences.join(", ")),
                    trail: Some(
                        Context::parse(context)
                            .as_ref()
                            .and_then(context_title)
                            .map_or_else(|| context.to_owned(), str::to_owned),
                    ),
                    button: None,
                })
            }),
    );
    SheetContent {
        ck: key_record::CK.to_owned(),
        icon: Some(key_record::ICON.to_owned()),
        title: key_record::CONFLICT_TITLE.to_owned(),
        sub: Some(key_record::conflict_sub(&sequence)),
        note: view.error.clone(),
        width: Some(key_record::CONFLICT_WIDTH),
        body: SheetBodyContent::Parts(parts),
        buttons: ConflictAction::ALL
            .iter()
            .map(|action| SheetButton {
                title: action.title().to_owned(),
                kind: if action.primary() {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Plain
                },
                enabled: true,
                key: Some(action.key().to_owned()),
            })
            .collect(),
    }
}

/// Имя вида кнопки на проводе: классы `K.btn` прототипа.
fn kind_name(kind: ButtonKind) -> &'static str {
    match kind {
        ButtonKind::Plain => "plain",
        ButtonKind::Primary => "primary",
        ButtonKind::Danger => "danger",
        ButtonKind::Flat => "flat",
    }
}

#[cfg(test)]
mod tests {
    use shellio_core::PanelId;

    use super::*;

    fn body(n: u8, generation: u64) -> SheetBody {
        let panel: PanelId = serde_json::from_value(serde_json::json!(format!(
            "00000000-0000-0000-0000-0000000000{n:02x}"
        )))
        .unwrap();
        SheetBody { panel, generation }
    }

    fn notice(body: SheetBody, event: SheetEvent) -> Option<Notice> {
        Some(Notice {
            body: Teller::Panel(body),
            event,
        })
    }

    fn keymap_view(chords: &[&str], error: Option<&str>) -> KeymapSheetView {
        KeymapSheetView {
            action: "palette.open".to_owned(),
            args: None,
            title: "Палитра команд".to_owned(),
            chords: chords.iter().map(|chord| (*chord).to_owned()).collect(),
            error: error.map(str::to_owned),
            effects: None,
            pending: false,
        }
    }

    fn record_of(content: &SheetContent) -> &SheetRecord {
        match &content.body {
            SheetBodyContent::Record(record) => record,
            other => panic!("тело не запись: {other:?}"),
        }
    }

    /// Пустая запись: шапка `recordKey` с названием цели, подсказка вместо плашек, пояснение без
    /// баннера, малые кнопки «Добавить Enter» с `Ctrl-Enter` и «Очистить запись», подвал
    /// «Отменить» с `Esc` и главная «Сохранить» с `Enter`.
    #[test]
    fn record_sheet_is_built_from_the_session_view() {
        let content = record_content(&keymap_view(&[], None));
        assert_eq!(content.ck, "sheet");
        assert_eq!(content.icon.as_deref(), Some("keys"));
        assert_eq!(content.title, "Записать сочетание");
        assert_eq!(content.sub.as_deref(), Some("Палитра команд"));
        assert_eq!(content.width, Some(480.0));
        assert_eq!(content.note, None);
        let record = record_of(&content);
        assert!(record.chords.is_empty());
        assert_eq!(record.hint, "Нажмите клавиши по порядку.");
        assert_eq!(
            record.note,
            "Enter сохраняет запись, Backspace удаляет последнюю клавишу. Ctrl-Enter добавляет Enter в последовательность."
        );
        assert_eq!(record.error, None);
        let buttons: Vec<(&str, &[String])> = record
            .buttons
            .iter()
            .map(|button| (button.title.as_str(), button.keys.as_slice()))
            .collect();
        assert_eq!(
            buttons,
            [
                ("Добавить Enter", &["Ctrl-Enter".to_owned()][..]),
                ("Очистить запись", &[][..]),
            ]
        );
        assert!(
            record
                .buttons
                .iter()
                .all(|button| button.kind == ButtonKind::Plain)
        );
        let footer: Vec<(&str, ButtonKind, bool, Option<&str>)> = content
            .buttons
            .iter()
            .map(|button| {
                (
                    button.title.as_str(),
                    button.kind,
                    button.enabled,
                    button.key.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            footer,
            [
                ("Отменить", ButtonKind::Plain, true, Some("Esc")),
                ("Сохранить", ButtonKind::Primary, true, Some("Enter")),
            ]
        );
    }

    /// Аккорды сеанса идут в место записи как есть, их может быть больше четырёх; ошибка сеанса —
    /// баннер тона ошибки «Сочетание не записано» с её текстом.
    #[test]
    fn record_sheet_shows_the_chords_and_the_session_error() {
        let chords = ["Space", "z", "j", "k", "l"];
        let error = "Последовательность длиннее четырёх клавиш. Сократите её.";
        let content = record_content(&keymap_view(&chords, Some(error)));
        let record = record_of(&content);
        assert_eq!(record.chords, chords);
        assert_eq!(
            record.error,
            Some(BannerState {
                tone: BannerTone::Err,
                title: "Сочетание не записано".to_owned(),
                text: Some(error.to_owned()),
                actions: Vec::new(),
            })
        );
    }

    /// Номера кнопок тела и подвала разбираются в действия модели записи в порядке состава.
    #[test]
    fn record_buttons_map_back_to_their_actions() {
        let content = record_content(&keymap_view(&[], None));
        for (index, button) in record_of(&content).buttons.iter().enumerate() {
            let action = RecordButton::at(index).expect("кнопка тела");
            assert_eq!(button.title, action.title());
        }
        assert_eq!(RecordButton::at(2), None);
        for (index, button) in content.buttons.iter().enumerate() {
            let action = RecordAction::at(index).expect("кнопка подвала");
            assert_eq!(button.title, action.title());
        }
        assert_eq!(RecordAction::at(2), None);
        assert_eq!(shellio_appkit::RECORD_ROW, "record");
    }

    /// Каждый ключ тела записи — с плашками, подсказкой, баннером ошибки и кнопками — шаблон
    /// таблицы ключей сверки; плашки считаются по `K.kbd`: `Ctrl-w` — две плашки.
    #[test]
    fn record_body_keys_are_conformance_templates() {
        let parent = "sheet.body.content";
        for view in [
            keymap_view(&[], None),
            keymap_view(&["Cmd-k"], None),
            keymap_view(&["Ctrl-w", "h"], Some("Сочетание занято системой.")),
        ] {
            let content = record_content(&view);
            let keys = shellio_appkit::sheet_record_keys(parent, record_of(&content));
            for key in &keys {
                assert!(
                    shellio_conformance::keys::template_of(key).is_some(),
                    "{key}"
                );
            }
            shellio_conformance::keys::check_unique(keys.iter().map(String::as_str))
                .expect("ключи тела не повторяются");
        }
        let keys = shellio_appkit::sheet_record_keys(
            parent,
            record_of(&record_content(&keymap_view(
                &["Ctrl-w", "h"],
                Some("Сочетание занято системой."),
            ))),
        );
        assert_eq!(
            keys,
            [
                "sheet.body.content.record",
                "sheet.body.content.record.key.1",
                "sheet.body.content.record.key.2",
                "sheet.body.content.record.key.3",
                "sheet.body.content.record.note",
                "sheet.body.content.record.action.1",
                "sheet.body.content.record.action.1.label",
                "sheet.body.content.record.action.1.key.1",
                "sheet.body.content.record.action.1.key.2",
                "sheet.body.content.record.action.2",
                "sheet.body.content.record.action.2.label",
                "sheet.body.content.banner",
                "sheet.body.content.banner.icon",
                "sheet.body.content.banner.title",
                "sheet.body.content.banner.text",
            ]
        );
    }

    fn chord(name: &str) -> shellio_keymap::Chord {
        shellio_keymap::Chord::parse(name).unwrap()
    }

    fn sequence(text: &str) -> shellio_keymap::Sequence {
        shellio_keymap::Sequence::new(text.split(' ').map(chord).collect()).unwrap()
    }

    /// Набор эффектов записи `written` цели `palette.open` в `global` с конфликтами
    /// `(контекст, последовательность, действие, своя)` по порядку редактора.
    fn conflict_effects(
        written: &str,
        conflicts: &[(Context, &str, &str, bool)],
    ) -> Box<shellio_keymap::Effects> {
        let target = shellio_keymap::Target::new("palette.open", None);
        Box::new(shellio_keymap::Effects {
            target: target.clone(),
            write: Some(shellio_keymap::Write {
                context: Context::Global,
                sequence: sequence(written),
            }),
            replaced: Vec::new(),
            conflicts: conflicts
                .iter()
                .map(|(context, keys, action, own)| shellio_keymap::Conflict {
                    binding: shellio_keymap::Binding {
                        context: context.clone(),
                        sequence: sequence(keys),
                        action: (*action).to_owned(),
                        args: None,
                        source: shellio_keymap::Source::Default,
                    },
                    own: *own,
                })
                .collect(),
        })
    }

    fn title_of(action: &str, _: Option<&serde_json::Value>) -> Option<String> {
        match action {
            "palette.open" => Some("Палитра команд".to_owned()),
            "layout.equal" => Some("Выровнять части".to_owned()),
            "layout.zoom" => Some("Развернуть часть".to_owned()),
            _ => None,
        }
    }

    fn parts_of(content: &SheetContent) -> Vec<String> {
        let SheetBodyContent::Parts(parts) = &content.body else {
            panic!("тело sheet конфликта — строки: {:?}", content.body);
        };
        parts
            .iter()
            .map(|part| match part {
                SheetPart::Section { title, count } => format!("§ {title} {count:?}"),
                SheetPart::Pad { text } => format!("[{text}]"),
                SheetPart::Row(row) => format!(
                    "{}: {} | {} | {}",
                    row.id,
                    row.title,
                    row.sub.as_deref().unwrap_or("-"),
                    row.trail.as_deref().unwrap_or("-"),
                ),
                SheetPart::Option(option) => format!("( ) {}", option.id),
            })
            .collect()
    }

    fn conflict_view(effects: &shellio_keymap::Effects, error: Option<&str>) -> KeymapSheetView {
        KeymapSheetView {
            effects: Some(shellio::keymap_service::effects_view(effects)),
            ..keymap_view(&["Cmd-y"], error)
        }
    }

    /// Sheet «Конфликт клавиш» перечисляет все снимаемые привязки строками «название — клавиши —
    /// контекст»: привязки одной цели в одном контексте — одна строка с клавишами через запятую,
    /// своя привязка-препятствие — строкой с названием цели, действие без названия — своим именем.
    #[test]
    fn conflict_sheet_lists_every_binding_with_its_context() {
        let effects = conflict_effects(
            "Cmd-y",
            &[
                (Context::Global, "Cmd-y", "layout.equal", false),
                (Context::Navigation, "Cmd-y x", "layout.zoom", false),
                (Context::Navigation, "Cmd-y z", "layout.zoom", false),
                (Context::Navigation, "Cmd-y", "palette.open", true),
                (Context::Global, "Cmd-y q", "layout.zoom", false),
                (Context::Global, "Cmd-y w", "demo.unknown", false),
            ],
        );
        let content = conflict_content(&conflict_view(&effects, None), title_of);
        assert_eq!(content.ck, "sheet");
        assert_eq!(content.icon.as_deref(), Some("keys"));
        assert_eq!(content.title, "Конфликт клавиш");
        assert_eq!(
            content.sub.as_deref(),
            Some("Последовательность Cmd-y пересекается с существующими привязками.")
        );
        assert_eq!(content.width, Some(480.0));
        assert_eq!(content.note, None);
        assert_eq!(
            parts_of(&content),
            [
                "§ Изменяемая команда None",
                "[Палитра команд]",
                "§ Будут сняты пересекающиеся привязки None",
                "1: Выровнять части | Cmd-y | Везде",
                "2: Развернуть часть | Cmd-y x, Cmd-y z | Навигация",
                "3: Палитра команд | Cmd-y | Навигация",
                "4: Развернуть часть | Cmd-y q | Везде",
                "5: demo.unknown | Cmd-y w | Везде",
            ]
        );
        let footer: Vec<(&str, ButtonKind, bool, Option<&str>)> = content
            .buttons
            .iter()
            .map(|button| {
                (
                    button.title.as_str(),
                    button.kind,
                    button.enabled,
                    button.key.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            footer,
            [
                ("Отменить", ButtonKind::Plain, true, Some("Esc")),
                ("Записать другое", ButtonKind::Plain, true, Some("r")),
                ("Заменить", ButtonKind::Primary, true, Some("Enter")),
            ]
        );
        for (index, button) in content.buttons.iter().enumerate() {
            let action = ConflictAction::at(index).expect("кнопка подвала");
            assert_eq!(button.title, action.title());
        }
        assert_eq!(ConflictAction::at(3), None);
        // Ввод в контексте `input` называется «Ввод».
        let input = conflict_effects("Cmd-y", &[(Context::Input, "Cmd-y", "layout.equal", false)]);
        assert_eq!(
            parts_of(&conflict_content(&conflict_view(&input, None), title_of))[3],
            "1: Выровнять части | Cmd-y | Ввод"
        );
    }

    /// Отказ службы после «Заменить» — примечание подвала при прежнем наборе; набор без снимаемых
    /// привязок раздела «Будут сняты» не показывает.
    #[test]
    fn conflict_sheet_shows_the_refusal_and_drops_an_empty_section() {
        let effects = conflict_effects(
            "Cmd-y",
            &[(Context::Global, "Cmd-y", "layout.equal", false)],
        );
        let error = "keymap.toml не записан: нет места.";
        let content = conflict_content(&conflict_view(&effects, Some(error)), title_of);
        assert_eq!(content.note.as_deref(), Some(error));
        assert_eq!(parts_of(&content).len(), 4);
        let empty = conflict_effects("Cmd-y", &[]);
        assert_eq!(
            parts_of(&conflict_content(&conflict_view(&empty, None), title_of)),
            ["§ Изменяемая команда None", "[Палитра команд]"]
        );
    }

    /// Переходы оконной модели меняют состав одной дорогой: запись → конфликт после отказа службы
    /// → «Записать другое» → пустая запись → конфликт → «Заменить» с отпечатком → новый набор при
    /// расхождении в том же sheet конфликта → «Заменить» с новым отпечатком.
    #[test]
    fn conflict_sheet_follows_the_record_model_and_its_stale_set() {
        use shellio::key_record::{Effect, Recorder};
        use shellio::keymap_service::{KeymapChange, KeymapEditError};
        use shellio_keymap::{Editor, Keymap, RecordKey, Replace, Target};

        let keymap = Keymap::defaults(&[]).unwrap();
        let editable = |_: &str, _: Option<&serde_json::Value>| true;
        let editor = Editor::new(&keymap, &editable).unwrap();
        let press = |name: &str| RecordKey::of(chord(name), false, false);
        let content = |recorder: &Recorder| {
            let surface = recorder.surface().expect("sheet записи открыт");
            let (owner, view) = recorder.view().expect("запись сеанса");
            assert_eq!(owner, surface.owner());
            keymap_content(surface, &view, title_of)
        };
        let submitted = |effects: Vec<Effect>| match effects.as_slice() {
            [Effect::Submit(ticket, change), Effect::Redraw] => (ticket.clone(), change.clone()),
            other => panic!("ожидался запрос записи: {other:?}"),
        };

        let mut recorder = Recorder::new();
        recorder.open(None, Target::new("palette.open", None), "Палитра команд");
        assert_eq!(content(&recorder), record_content(&keymap_view(&[], None)));
        recorder.press(press("Cmd-y"), &editor);
        let (ticket, _) = submitted(recorder.press(press("Enter"), &editor));
        let first = conflict_effects(
            "Cmd-y",
            &[(Context::Global, "Cmd-y", "layout.equal", false)],
        );
        assert_eq!(
            recorder.resolve(
                &ticket,
                Err(KeymapEditError::Conflict(first.clone())),
                |_| true
            ),
            [Effect::Show(Surface::Conflict)]
        );
        let shown = content(&recorder);
        assert_eq!(shown.title, "Конфликт клавиш");
        assert_eq!(parts_of(&shown)[3], "1: Выровнять части | Cmd-y | Везде");

        // «Записать другое» — снова sheet записи той же цели, пустой.
        assert_eq!(
            recorder.conflict_action(ConflictAction::RecordOther),
            [Effect::Show(Surface::Record)]
        );
        assert_eq!(content(&recorder), record_content(&keymap_view(&[], None)));

        recorder.press(press("Cmd-y"), &editor);
        let (ticket, _) = submitted(recorder.press(press("Enter"), &editor));
        recorder.resolve(
            &ticket,
            Err(KeymapEditError::Conflict(first.clone())),
            |_| true,
        );
        let (ticket, change) = submitted(recorder.conflict_action(ConflictAction::Replace));
        assert!(matches!(
            &change,
            KeymapChange::Bind { replace: Replace::Base(base), .. } if *base == first.fingerprint()
        ));
        let pending = content(&recorder);
        assert_eq!(pending, shown, "ожидание подтверждения состав не меняет");
        assert!(recorder.view().unwrap().1.pending);

        // Набор по файлу на момент записи другой: тот же sheet, новые строки и отпечаток.
        let second = conflict_effects(
            "Cmd-y",
            &[
                (Context::Global, "Cmd-y", "layout.equal", false),
                (Context::Navigation, "Cmd-y x", "layout.zoom", false),
            ],
        );
        assert_eq!(
            recorder.resolve(&ticket, Err(KeymapEditError::Stale(second.clone())), |_| {
                true
            }),
            [Effect::Redraw]
        );
        assert_eq!(recorder.surface(), Some(Surface::Conflict));
        let fresh = recorder.view().unwrap().1;
        assert_eq!(
            fresh
                .effects
                .as_ref()
                .map(|effects| effects.fingerprint.clone()),
            Some(second.fingerprint())
        );
        assert_eq!(
            parts_of(&content(&recorder))[3..],
            [
                "1: Выровнять части | Cmd-y | Везде",
                "2: Развернуть часть | Cmd-y x | Навигация",
            ]
        );
        let (_, change) = submitted(recorder.conflict_action(ConflictAction::Replace));
        assert!(matches!(
            &change,
            KeymapChange::Bind { replace: Replace::Base(base), .. } if *base == second.fingerprint()
        ));
        assert_eq!(
            recorder.conflict_action(ConflictAction::Cancel),
            [Effect::Close]
        );
        assert_eq!(recorder.surface(), None);
    }

    /// Каждый ключ тела sheet конфликта — шаблон таблицы ключей сверки, ключи не повторяются.
    #[test]
    fn conflict_body_keys_are_conformance_templates() {
        let parent = "sheet.body.content";
        let effects = conflict_effects(
            "Cmd-y",
            &[
                (Context::Global, "Cmd-y", "layout.equal", false),
                (Context::Navigation, "Cmd-y x", "layout.zoom", false),
            ],
        );
        let content = conflict_content(&conflict_view(&effects, None), title_of);
        let SheetBodyContent::Parts(parts) = &content.body else {
            panic!("тело sheet конфликта — строки");
        };
        let keys = shellio_appkit::sheet_rows_keys(parent, parts);
        for key in &keys {
            assert!(
                shellio_conformance::keys::template_of(key).is_some(),
                "{key}"
            );
        }
        shellio_conformance::keys::check_unique(keys.iter().map(String::as_str))
            .expect("ключи тела не повторяются");
        assert_eq!(
            keys,
            [
                "sheet.body.content.section.1.title",
                "sheet.body.content.pad.1",
                "sheet.body.content.pad.1.label",
                "sheet.body.content.section.2.title",
                "sheet.body.content.row.1",
                "sheet.body.content.row.1.label",
                "sheet.body.content.row.1.sub",
                "sheet.body.content.row.1.trail",
                "sheet.body.content.row.2",
                "sheet.body.content.row.2.label",
                "sheet.body.content.row.2.sub",
                "sheet.body.content.row.2.trail",
            ]
        );
    }

    #[test]
    fn closing_of_a_panel_sheet_reaches_its_body_once() {
        let owner = body(1, 7);
        for (closing, event) in [
            (Closing::Action(1), Some(SheetEvent::Action(1))),
            (Closing::Dismiss, Some(SheetEvent::Dismissed)),
            (Closing::Gone, None),
        ] {
            let mut owners = Owners::default();
            assert_eq!(owners.open(SheetOwner::Panel(owner)), None);
            assert_eq!(owners.owner(), Some(SheetOwner::Panel(owner)));
            assert_eq!(
                owners.close(closing),
                event.and_then(|event| notice(owner, event)),
                "{closing:?}"
            );
            assert_eq!(owners.owner(), None);
            assert_eq!(
                owners.close(Closing::Dismiss),
                None,
                "закрытый sheet молчит"
            );
        }
    }

    #[test]
    fn replacement_dismisses_another_owner_and_keeps_the_same_one() {
        let (first, second) = (body(1, 7), body(2, 8));
        let mut owners = Owners::default();
        owners.open(SheetOwner::Panel(first));
        assert_eq!(
            owners.open(SheetOwner::Panel(first)),
            None,
            "новый состав того же тела — не закрытие"
        );
        assert_eq!(
            owners.open(SheetOwner::Panel(second)),
            notice(first, SheetEvent::Dismissed)
        );
        // Пересобранное тело той же панели — другой владелец.
        let reborn = body(2, 9);
        assert_eq!(
            owners.open(SheetOwner::Panel(reborn)),
            notice(second, SheetEvent::Dismissed)
        );
        assert_eq!(
            owners.open(SheetOwner::Gallery),
            notice(reborn, SheetEvent::Dismissed)
        );
        assert_eq!(owners.open(SheetOwner::Panel(first)), None);
    }

    #[test]
    fn gallery_sheet_has_nobody_to_tell() {
        let mut owners = Owners::default();
        owners.open(SheetOwner::Gallery);
        assert_eq!(owners.close(Closing::Action(0)), None);
        // Форма воркспейса тоже никому не сообщает: её действие исполняет окно.
        let form = SheetOwner::Workspace(Form::New);
        assert_eq!(owners.open(form), None);
        assert_eq!(owners.close(Closing::Action(1)), None);
        assert_eq!(form.view(), SheetOwnerView::Workspace);
        assert_eq!(form.panel(), None);
        assert_eq!(SheetOwner::Gallery.view(), SheetOwnerView::Gallery);
        assert_eq!(SheetOwner::Gallery.panel(), None);
        let owner = body(3, 1);
        assert_eq!(SheetOwner::Panel(owner).view(), SheetOwnerView::Panel);
        assert_eq!(SheetOwner::Panel(owner).panel(), Some(owner));
    }

    /// Форма каталога никому не сообщает: её этап и действия ведёт окно. Новое поколение формы —
    /// другой владелец, и поле получает ввод заново.
    #[test]
    fn catalog_form_is_a_window_form_of_its_generation() {
        let form = SheetOwner::Catalog(4);
        assert_eq!(form.view(), SheetOwnerView::Catalog);
        assert_eq!(SheetOwner::Move(1).view(), SheetOwnerView::Move);
        assert_eq!(SheetOwner::Move(1).teller(), None);
        assert_eq!(form.panel(), None);
        assert_eq!(form.teller(), None);
        let mut owners = Owners::default();
        assert_eq!(owners.open(SheetOwner::Panel(body(1, 7))), None);
        assert_eq!(
            owners.open(form),
            notice(body(1, 7), SheetEvent::Dismissed),
            "форма вместо sheet тела"
        );
        assert_eq!(owners.open(SheetOwner::Catalog(5)), None);
        assert_eq!(owners.owner(), Some(SheetOwner::Catalog(5)));
        assert_eq!(owners.close(Closing::Action(1)), None);
    }

    /// Sheet записи и конфликта — sheet окна: владелец в `ui.overlay` по открытому sheet модели
    /// записи, тела-получателя и панели нет. Sheet конфликта вместо sheet записи — другой
    /// владелец, sheet тела, которое он заменил, получает закрытие без действия.
    #[test]
    fn keymap_sheets_are_window_sheets_named_by_their_surface() {
        let record = SheetOwner::Keymap(Surface::Record);
        let conflict = SheetOwner::Keymap(Surface::Conflict);
        assert_eq!(record.view(), SheetOwnerView::KeymapRecord);
        assert_eq!(conflict.view(), SheetOwnerView::KeymapConflict);
        for owner in [record, conflict] {
            assert_eq!(owner.panel(), None);
            assert_eq!(owner.teller(), None);
        }
        let mut owners = Owners::default();
        assert_eq!(owners.open(SheetOwner::Panel(body(1, 7))), None);
        assert_eq!(
            owners.open(record),
            notice(body(1, 7), SheetEvent::Dismissed)
        );
        assert_eq!(owners.open(conflict), None);
        assert_eq!(owners.close(Closing::Dismiss), None);
    }

    /// Sheet тела Home: исход получает тело того же вида и части; sheet нового вида Home — другой
    /// владелец, прежний получает закрытие без действия; ушедшему виду сообщать некому.
    #[test]
    fn home_sheet_tells_its_own_view_and_is_replaced_by_a_new_one() {
        let workspace: shellio_core::WorkspaceId =
            serde_json::from_value(serde_json::json!("00000000-0000-0000-0000-0000000000aa"))
                .unwrap();
        let catalog = |generation| HomeSheet {
            owner: (workspace, generation),
            part: shellio::home::HomePart::Catalog,
        };
        let told = |sheet, event| {
            Some(Notice {
                body: Teller::Home(sheet),
                event,
            })
        };
        let owner = SheetOwner::Home(catalog(1));
        assert_eq!(owner.view(), SheetOwnerView::Home);
        assert_eq!(owner.panel(), None, "у sheet Home нет панели");
        for (closing, event) in [
            (Closing::Action(1), Some(SheetEvent::Action(1))),
            (Closing::Dismiss, Some(SheetEvent::Dismissed)),
            (Closing::Gone, None),
        ] {
            let mut owners = Owners::default();
            assert_eq!(owners.open(owner), None);
            assert_eq!(
                owners.close(closing),
                event.and_then(|event| told(catalog(1), event)),
                "{closing:?}"
            );
        }
        let mut owners = Owners::default();
        owners.open(owner);
        assert_eq!(owners.open(owner), None, "новый состав того же тела");
        assert_eq!(
            owners.open(SheetOwner::Home(catalog(2))),
            told(catalog(1), SheetEvent::Dismissed),
            "вид Home пересобран"
        );
        assert_eq!(
            owners.open(SheetOwner::Panel(body(1, 7))),
            told(catalog(2), SheetEvent::Dismissed)
        );
    }
}
