//! Вывод `shellioctl`: кадры ответа как есть при `--json`, иначе текст для человека.
//!
//! При `--json` в stdout идут только кадры: ответ сервера как есть или кадр `error` без
//! номера с отказом клиента. Локальные сбои без кода протокола — профиль, негодный ответ,
//! запись вывода — идут текстом в stderr в обоих режимах.

use std::fmt::{self, Write as _};
use std::io::{self, Write};

use shellio_control::{
    Activation, AxisSource, ClientError, ComponentState, ComponentView, Contrast, ControlError,
    Exit, GalleryView, HelloReply, InspectView, IntentKind, KeymapEdited, KeymapEffects, KeymapRow,
    KeymapView, LaunchReceipt, Lightness, Motion, OkValue, OwnerState, ReceiptsView, Rect,
    Response, SettingsView, StatsView, TabRegime, UiReply, WindowView, encode_line,
};
use shellio_control::{
    CmdlineRunView, HistoryView, HomeReceiver, InputJournalView, KeymapSheetView, ModeReceiver,
    ModeView, OverlayView, OverlayViewKind,
};
use shellio_core::{
    CatalogView, CausesView, Change, CommandValue, Event, EventsSince, FolderAdded, FolderRefusal,
    FolderResult, ListSlot, MemberState, OpenOutcome, Origin, ProjectId, ProjectOpenOutcome, Reply,
    ReplyValue, RootKind, Route, SetMember, StatusView, TreeView, WorkbenchId,
};

use shellio_layout::{SizeClass, Zone};

use crate::args::{USAGE, Usage};

fn zone_text(zone: Zone) -> &'static str {
    match zone {
        Zone::Left => "left",
        Zone::Right => "right",
        Zone::Center => "center",
        Zone::Bottom => "bottom",
    }
}

/// Сообщение в stderr. Если и stderr закрыт, сообщить уже некуда.
fn complain(message: impl fmt::Display) {
    let _ = writeln!(io::stderr().lock(), "shellioctl: {message}");
}

/// Ошибка использования: сообщение и подсказка в stderr.
pub fn usage_error(usage: &Usage) -> Exit {
    complain(usage);
    complain("справка: shellioctl --help");
    Exit::Usage
}

/// Локальный сбой без кода протокола.
pub fn failure(message: impl fmt::Display) -> Exit {
    complain(message);
    Exit::Failure
}

/// Справка в stdout.
pub fn help() -> Exit {
    match write_stdout(USAGE) {
        Ok(()) => Exit::Success,
        Err(error) => failure(format_args!("вывод не записан: {error}")),
    }
}

fn write_stdout(text: &str) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    stdout.write_all(text.as_bytes())?;
    stdout.flush()
}

/// Печать исходов вызова.
#[derive(Clone, Copy, Debug)]
pub struct Printer {
    json: bool,
}

impl Printer {
    pub const fn new(json: bool) -> Self {
        Self { json }
    }

    /// Напечатать кадр сервера и вернуть код выхода по нему.
    pub fn frame(&self, frame: &Response) -> Exit {
        let printed = if self.json {
            json_line(frame)
        } else {
            match text(frame) {
                Text::Out(text) => write_stdout(&text),
                Text::Err(text) => {
                    complain(text);
                    Ok(())
                }
            }
        };
        match printed {
            Ok(()) => Exit::of_response(frame),
            Err(error) => failure(format_args!("вывод не записан: {error}")),
        }
    }

    /// `config get`: значение параметра `key` из ответа `query.settings`. Неизвестный параметр —
    /// отказ `invalid_argument`, как у `config set`; отказ сервера печатается как есть.
    pub fn setting(&self, frame: &Response, key: &str) -> Exit {
        let Response::Ok {
            value: OkValue::Settings(view),
            ..
        } = frame
        else {
            return self.frame(frame);
        };
        let Some(setting) = view.get(key) else {
            let error =
                ControlError::invalid_argument(format_args!("неизвестный параметр «{key}»"));
            return self.client_error(&ClientError::Control(error));
        };
        if self.json {
            return self.frame(frame);
        }
        let value = match &setting.value {
            serde_json::Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        match write_stdout(&format!("{value}\n")) {
            Ok(()) => Exit::Success,
            Err(error) => failure(format_args!("вывод не записан: {error}")),
        }
    }

    /// Напечатать отказ клиента и вернуть код выхода по нему.
    pub fn client_error(&self, error: &ClientError) -> Exit {
        match error {
            ClientError::Control(control) if self.json => {
                let frame = Response::Error {
                    id: None,
                    error: control.clone(),
                };
                match json_line(&frame) {
                    Ok(()) => Exit::of_error(error),
                    Err(error) => failure(format_args!("вывод не записан: {error}")),
                }
            }
            ClientError::Control(control) => {
                complain(control_text(control));
                Exit::of_error(error)
            }
            ClientError::Failed(reason) => failure(reason),
        }
    }
}

fn json_line(frame: &Response) -> io::Result<()> {
    let line = encode_line(frame).map_err(io::Error::other)?;
    let mut stdout = io::stdout().lock();
    stdout.write_all(&line)?;
    stdout.flush()
}

/// Текст кадра: успех — в stdout, отказ — в stderr.
enum Text {
    Out(String),
    Err(String),
}

/// Отказ транспорта: код и текст, затем детали отказа записи `keymap.toml` — набор эффектов с
/// отпечатком, привязка-препятствие с действием, `args` и контекстом, сочетание системы.
fn control_text(error: &ControlError) -> String {
    let mut lines = vec![format!("{}: {}", error.code(), error.message())];
    if let Some(binding) = error
        .detail("binding")
        .and_then(|value| serde_json::from_value::<KeymapRow>(value.clone()).ok())
    {
        lines.push(format!("  занято: {}", binding_text(&binding)));
    }
    if let Some(chord) = error.detail("chord").and_then(serde_json::Value::as_str) {
        lines.push(format!("  сочетание системы: {chord}"));
    }
    if let Some(effects) = error
        .detail("effects")
        .and_then(|value| serde_json::from_value::<KeymapEffects>(value.clone()).ok())
    {
        if error.detail("stale") == Some(&serde_json::Value::Bool(true)) {
            lines.push("  набор изменился после подтверждения, новый:".to_owned());
        }
        lines.extend(effects_lines(&effects));
    }
    lines.join("\n")
}

/// Привязка: контекст, последовательность, действие с `args` и источник.
fn binding_text(row: &KeymapRow) -> String {
    let args = row
        .args
        .as_ref()
        .map(|args| format!(" {args}"))
        .unwrap_or_default();
    format!(
        "{}  {}  {}{args}  [{}]",
        row.context,
        row.sequence,
        row.action,
        row.source.as_str()
    )
}

/// Набор эффектов: цель, новая привязка, снимаемые привязки цели и конфликтующие, отпечаток.
fn effects_lines(effects: &KeymapEffects) -> Vec<String> {
    let args = effects
        .args
        .as_ref()
        .map(|args| format!(" {args}"))
        .unwrap_or_default();
    let mut lines = vec![format!("  цель {}{args}", effects.action)];
    if let Some(write) = &effects.write {
        lines.push(format!("  привязка  {}  {}", write.context, write.sequence));
    }
    for row in &effects.replaced {
        lines.push(format!("  снимается  {}", binding_text(row)));
    }
    for conflict in &effects.conflicts {
        let row = KeymapRow {
            context: conflict.context.clone(),
            sequence: conflict.sequence.clone(),
            action: conflict.action.clone(),
            args: conflict.args.clone(),
            source: conflict.source,
        };
        let own = if conflict.own { "своя " } else { "" };
        lines.push(format!("  {own}конфликт  {}", binding_text(&row)));
    }
    lines.push(format!("  отпечаток {}", effects.fingerprint));
    lines
}

/// Запись сеанса sheet `keymap-record` или `keymap-conflict`: цель, аккорды, ошибка, набор эффектов.
fn keymap_sheet_text(record: &KeymapSheetView) -> String {
    let args = record
        .args
        .as_ref()
        .map(|args| format!(" {args}"))
        .unwrap_or_default();
    let pending = if record.pending {
        ", запись ждёт ответа"
    } else {
        ""
    };
    let chords = if record.chords.is_empty() {
        "пусто".to_owned()
    } else {
        record.chords.join(" ")
    };
    let mut out = format!(
        "запись {}{args} «{}»: {chords}{pending}\n",
        record.action, record.title
    );
    if let Some(error) = &record.error {
        out.push_str(&format!("ошибка: {error}\n"));
    }
    if let Some(effects) = &record.effects {
        for line in effects_lines(effects) {
            out.push_str(&line);
            out.push('\n');
        }
    }
    out
}

/// Ответ записи `keymap.toml`: применённый набор эффектов и версия таблицы после применения.
fn keymap_edit_text(edited: &KeymapEdited) -> String {
    let head = if edited.effects.write.is_some() {
        "keymap записан"
    } else {
        "привязки сняты"
    };
    let mut lines = vec![format!("{head}, версия {}", edited.keymap.version)];
    lines.extend(effects_lines(&edited.effects));
    lines.join("\n")
}

fn text(frame: &Response) -> Text {
    match frame {
        Response::Ok { value, .. } => Text::Out(match value {
            OkValue::Hello(hello) => hello_text(hello),
            OkValue::Reply(reply) => reply_text(reply),
            OkValue::EventsSince(since) => events_since_text(since),
            OkValue::Launch(receipt) => receipt_text(receipt),
            OkValue::Ui(reply) => ui_text(reply),
            OkValue::Keymap(view) => keymap_text(view),
            OkValue::KeymapEdit(edited) => keymap_edit_text(edited),
            OkValue::Settings(view) => settings_text(view),
        }),
        Response::Snapshot { snapshot, .. } => {
            Text::Out(format!("снимок: ревизия {}\n", snapshot.revision.0))
        }
        Response::Event { event, .. } => Text::Out(event_text(event)),
        Response::Keymap { keymap, .. } => Text::Out(keymap_text(keymap)),
        Response::Settings { settings, .. } => Text::Out(settings_text(settings)),
        Response::Reset { snapshot, .. } => Text::Out(format!(
            "сброс: подписка отстала, снимок на ревизии {}\n",
            snapshot.revision.0
        )),
        Response::CoreError { error, .. } => {
            Text::Err(format!("{}: {}", error.code(), error.message()))
        }
        Response::Error { error, .. } => Text::Err(control_text(error)),
    }
}

/// Таблица клавиш: версия и лидер, строки по одной, затем диагностика последнего разбора.
fn keymap_text(view: &KeymapView) -> String {
    let mut lines = vec![format!(
        "keymap версия {}, лидер {}, строк {}, диагностика {}",
        view.version,
        view.leader,
        view.bindings.len(),
        view.diagnostics.len()
    )];
    for row in &view.bindings {
        lines.push(format!("  {}", binding_text(row)));
    }
    for diagnostic in &view.diagnostics {
        lines.push(format!("  ! {}", diagnostic.message));
    }
    lines.join("\n")
}

/// Настройки: версия, параметры по одному с источником, затем диагностика последнего разбора.
fn settings_text(view: &SettingsView) -> String {
    let mut lines = vec![format!(
        "настройки версия {}, параметров {}, диагностика {}",
        view.version,
        view.values.len(),
        view.diagnostics.len()
    )];
    for setting in &view.values {
        let value = match &setting.value {
            serde_json::Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        lines.push(format!(
            "  {} = {value}  [{}]",
            setting.key,
            setting.source.as_str()
        ));
    }
    for diagnostic in &view.diagnostics {
        lines.push(format!("  ! {}", diagnostic.message));
    }
    lines.join("\n") + "\n"
}

fn hello_text(hello: &HelloReply) -> String {
    let owner = match hello.owner {
        OwnerState::Ready => "готов",
        OwnerState::Leaving => "завершает работу",
    };
    format!(
        "shellio {}, протокол {}, PID {}, владелец {owner}\n",
        hello.server, hello.protocol, hello.pid
    )
}

fn reply_text(reply: &Reply) -> String {
    let revision = reply.revision.0;
    match &reply.value {
        ReplyValue::Tree(tree) => tree_text(revision, tree),
        ReplyValue::Status(status) => status_text(revision, status),
        ReplyValue::Layout(view) => match serde_json::to_string_pretty(view) {
            Ok(json) => format!("{json}\n"),
            Err(error) => format!("ревизия {revision}: раскладка не выводится: {error}\n"),
        },
        ReplyValue::Panel(view) => match serde_json::to_string_pretty(view) {
            Ok(json) => format!("{json}\n"),
            Err(error) => format!("ревизия {revision}: панель не выводится: {error}\n"),
        },
        ReplyValue::Plugins(view) => match serde_json::to_string_pretty(view) {
            Ok(json) => format!("{json}\n"),
            Err(error) => format!("ревизия {revision}: плагины не выводятся: {error}\n"),
        },
        ReplyValue::Catalog(view) => catalog_text(revision, view),
        ReplyValue::Causes(view) => causes_text(revision, view),
        ReplyValue::Command(value) => {
            let value = match value {
                CommandValue::Opened {
                    panel,
                    workbench,
                    outcome,
                } => {
                    let outcome = outcome_text(*outcome);
                    format!("панель {panel} в рабочей области {workbench}: {outcome}")
                }
                CommandValue::Workspace { workspace } => format!("воркспейс {workspace}"),
                CommandValue::Project {
                    project,
                    root,
                    restored,
                } => {
                    let restored = if *restored {
                        ", возвращён"
                    } else {
                        ""
                    };
                    format!("проект {project}, корень {root}{restored}")
                }
                CommandValue::Added { added } => {
                    let lines: Vec<String> = added
                        .iter()
                        .map(|result| match result {
                            FolderResult::Added(added) => folder_added_text(added),
                            FolderResult::Refused(refusal) => folder_refusal_text(refusal),
                        })
                        .collect();
                    format!("папки:\n{}", lines.join("\n"))
                }
                CommandValue::Scanned {
                    registered,
                    taken,
                    failed,
                    truncated,
                } => {
                    let mut lines = vec![format!(
                        "новые: {}, заняты: {}, отказ: {}{}",
                        registered.len(),
                        taken.len(),
                        failed.len(),
                        if *truncated {
                            ", поиск остановлен на пределе находок"
                        } else {
                            ""
                        }
                    )];
                    lines.extend(registered.iter().map(folder_added_text));
                    lines.extend(taken.iter().chain(failed).map(folder_refusal_text));
                    lines.join("\n")
                }
                CommandValue::ProjectOpened {
                    project,
                    workbench,
                    outcome,
                } => project_opened_text(*project, *workbench, *outcome),
                CommandValue::Composition { ready, refused } => {
                    format!("пройдут: {}{}", ids_text(ready), refused_text(refused))
                }
                CommandValue::ForgetPreview {
                    free,
                    blocked,
                    refused,
                } => {
                    let blocked: Vec<String> = blocked
                        .iter()
                        .map(|blocked| {
                            let causes: Vec<&str> = blocked
                                .causes
                                .iter()
                                .map(|cause| cause.id.as_str())
                                .collect();
                            format!("{} ({})", blocked.project, causes.join(", "))
                        })
                        .collect();
                    let blocked = if blocked.is_empty() {
                        "нет".to_owned()
                    } else {
                        blocked.join(", ")
                    };
                    format!(
                        "свободны: {}; заняты: {blocked}{}",
                        ids_text(free),
                        refused_text(refused)
                    )
                }
                CommandValue::MovePreview {
                    moving,
                    obstacles,
                    conflicts,
                } => {
                    let obstacles: Vec<String> = obstacles
                        .iter()
                        .map(|cause| format!("{} ({})", cause.id, cause.project))
                        .collect();
                    let obstacles = if obstacles.is_empty() {
                        "нет".to_owned()
                    } else {
                        obstacles.join(", ")
                    };
                    format!(
                        "переносятся: {}; препятствия: {obstacles}; имя занято: {}",
                        ids_text(moving),
                        ids_text(conflicts)
                    )
                }
                CommandValue::Moved { moved, from, to } => {
                    format!("перенесены: {}; из {from} в {to}", ids_text(moved))
                }
                CommandValue::Removed { removed } => format!("убраны: {}", ids_text(removed)),
                CommandValue::Restored { restored } => {
                    format!("возвращены: {}", ids_text(restored))
                }
                CommandValue::Forgotten { forgotten, kept } => format!(
                    "забыты: {}; сохранены: {}",
                    ids_text(forgotten),
                    ids_text(kept)
                ),
                CommandValue::Workbench { workbench } => format!("рабочая область {workbench}"),
                CommandValue::Panel { panel } => format!("панель {panel}"),
                CommandValue::Hidden { hidden } => slots_text("скрыты", "прежние позиции", hidden),
                CommandValue::Shown { shown } => slots_text("показаны", "позиции", shown),
                CommandValue::Snapshot { snapshot } => format!("снимок порядка {}", snapshot.0),
                CommandValue::None => "готово".to_owned(),
            };
            format!("ревизия {revision}: {value}\n")
        }
    }
}

/// Папка, ставшая проектом.
fn folder_added_text(added: &FolderAdded) -> String {
    let restored = if added.restored {
        ", возвращён"
    } else {
        ""
    };
    format!(
        "  {}: проект {}, корень {}{restored}",
        added.path.display(),
        added.project,
        added.root
    )
}

/// Папка, не ставшая проектом.
fn folder_refusal_text(refusal: &FolderRefusal) -> String {
    format!(
        "  {}: {}: {}",
        refusal.path.display(),
        refusal.error.code(),
        refusal.error.message()
    )
}

/// Страница каталога: итоги, затем строка на проект.
fn catalog_text(revision: u64, view: &CatalogView) -> String {
    let totals = &view.totals;
    let mut out = format!(
        "ревизия {revision}\nворкспейс {}: в списке {}, зарегистрировано {}, убрано {}, найдено {}\n",
        view.workspace, totals.listed, totals.registered, totals.removed, totals.found
    );
    for row in &view.rows {
        let mut marks = Vec::new();
        if let (true, Some(position)) = (row.listed, row.position) {
            marks.push(format!("в списке: {position}"));
        }
        if row.removed {
            marks.push("убран".to_owned());
        }
        marks.push(format!("областей {}", row.workbenches));
        let _ = writeln!(
            out,
            "проект {} «{}» ({})",
            row.id,
            row.title,
            marks.join(", ")
        );
        for root in &row.roots {
            let _ = writeln!(out, "  корень {}", root.display());
        }
    }
    out
}

/// Причины области и агрегат внимания.
fn causes_text(revision: u64, view: &CausesView) -> String {
    let mut out = format!("ревизия {revision}\n");
    if view.causes.is_empty() {
        out.push_str("причин нет\n");
    }
    for cause in &view.causes {
        let kind = serde_json::to_value(cause.kind)
            .ok()
            .and_then(|kind| kind.as_str().map(str::to_owned))
            .unwrap_or_default();
        let _ = writeln!(
            out,
            "причина {} {kind} проекта {}: {}",
            cause.id, cause.project, cause.title
        );
        for related in &cause.related {
            let _ = writeln!(out, "  связан с {related}");
        }
    }
    for count in &view.attention {
        let _ = writeln!(
            out,
            "внимание: воркспейс {} — {}",
            count.workspace, count.count
        );
    }
    out
}

/// Проекты через запятую, пустой набор — «нет».
fn ids_text(projects: &[ProjectId]) -> String {
    if projects.is_empty() {
        return "нет".to_owned();
    }
    let projects: Vec<String> = projects.iter().map(ToString::to_string).collect();
    projects.join(", ")
}

/// Не проходящие участники массовой команды с причиной.
fn refused_text(refused: &[SetMember]) -> String {
    if refused.is_empty() {
        return String::new();
    }
    let refused: Vec<String> = refused
        .iter()
        .map(|member| {
            let state = match member.state {
                MemberState::Missing => "нет",
                MemberState::Unchanged => "уже в этом состоянии",
                MemberState::NameTaken => "имя занято",
                MemberState::NotRemoved => "не убран",
            };
            format!("{} ({state})", member.project)
        })
        .collect();
    format!("; не пройдут: {}", refused.join(", "))
}

/// Места проектов ответа `project.hide` и `project.show`: пустой набор — ничего не изменилось.
fn slots_text(verb: &str, positions: &str, slots: &[ListSlot]) -> String {
    if slots.is_empty() {
        return "без изменений".to_owned();
    }
    let slots: Vec<String> = slots
        .iter()
        .map(|slot| {
            format!(
                "проект {} в {}: {}",
                slot.project, slot.workspace, slot.position
            )
        })
        .collect();
    format!("{verb}, {positions}: {}", slots.join(", "))
}

const fn outcome_text(outcome: OpenOutcome) -> &'static str {
    match outcome {
        OpenOutcome::Created => "создана",
        OpenOutcome::Focused => "в фокусе",
        OpenOutcome::Moved => "переехала",
        OpenOutcome::Routed => "окно перешло к ней",
    }
}

fn route_text(route: Route) -> String {
    match route {
        Route::WorkspaceHome => "главная".to_owned(),
        Route::Workbench(workbench) => format!("рабочая область {workbench}"),
    }
}

fn tree_text(revision: u64, tree: &TreeView) -> String {
    let mut out = format!("ревизия {revision}\n");
    match (tree.active_workspace, tree.route) {
        (Some(active), Some(route)) => {
            let _ = writeln!(out, "окно: воркспейс {active}, {}", route_text(route));
        }
        // У области всех воркспейсов маршрут есть всегда, а активного воркспейса нет, пока
        // не создан ни один.
        (None, Some(_)) => out.push_str("окно: активного воркспейса нет\n"),
        (_, None) => out.push_str("окно: вне области\n"),
    }
    for workspace in &tree.workspaces {
        let _ = writeln!(out, "воркспейс {} «{}»", workspace.id, workspace.title);
        for project in &workspace.projects {
            let listed = match project.list_position {
                Some(_) => "",
                None => " (вне списка)",
            };
            let _ = writeln!(out, "  проект {} «{}»{listed}", project.id, project.title);
            for root in &project.roots {
                let kind = match root.kind {
                    RootKind::Git => "git",
                    RootKind::Folder => "папка",
                };
                let _ = writeln!(out, "    корень {} ({kind})", root.path.display());
            }
            for workbench in &project.workbenches {
                let _ = writeln!(
                    out,
                    "    рабочая область {} «{}»",
                    workbench.id, workbench.title
                );
            }
        }
    }
    out
}

fn status_text(revision: u64, status: &StatusView) -> String {
    let mut out = format!(
        "ревизия {revision}\nсхема {}\nбаза {}\n",
        status.schema_version,
        status.state_db.display()
    );
    if status.diagnostics.is_empty() {
        out.push_str("диагностика: нет\n");
    } else {
        let _ = writeln!(out, "диагностика: {}", status.diagnostics.len());
        for diagnostic in &status.diagnostics {
            let _ = writeln!(
                out,
                "  {}#{}: {}",
                diagnostic.table, diagnostic.rowid, diagnostic.reason
            );
        }
    }
    out
}

fn events_since_text(since: &EventsSince) -> String {
    match since {
        EventsSince::Events(events) if events.is_empty() => "событий нет\n".to_owned(),
        EventsSince::Events(events) => events.iter().map(event_text).collect(),
        EventsSince::Reset(snapshot) => format!(
            "сброс: курсор вне буфера, снимок на ревизии {}\n",
            snapshot.revision.0
        ),
    }
}

fn event_text(event: &Event) -> String {
    let changes: Vec<String> = event.changes.iter().map(change_text).collect();
    let origin = match event.origin {
        None => "",
        Some(Origin::Interface) => " (интерфейс)",
        Some(Origin::Socket) => " (сокет)",
    };
    format!(
        "ревизия {}{origin}: {}\n",
        event.revision.0,
        changes.join("; ")
    )
}

fn change_text(change: &Change) -> String {
    match change {
        Change::WorkspaceInserted { workspace } => {
            format!("workspace_inserted {} «{}»", workspace.id, workspace.title)
        }
        Change::WorkspaceRenamed { workspace, title } => {
            format!("workspace_renamed {workspace} «{title}»")
        }
        Change::CausesChanged {} => "causes_changed".to_owned(),
        Change::WorkspacePositionSet {
            workspace,
            from,
            to,
        } => format!("workspace_position_set {workspace} {from} → {to}"),
        Change::WorkspaceDeleted { workspace, .. } => format!("workspace_deleted {workspace}"),
        Change::WorkspaceRestored { workspace } => format!("workspace_restored {workspace}"),
        Change::WorkspaceLastWorkbenchSet {
            workspace,
            workbench,
        } => match workbench {
            Some(workbench) => format!("workspace_last_workbench_set {workspace} {workbench}"),
            None => format!("workspace_last_workbench_set {workspace} нет"),
        },
        Change::ProjectInserted { project, .. } => {
            format!("project_inserted {} «{}»", project.id, project.title)
        }
        Change::ProjectRemoved {
            project, workspace, ..
        } => format!("project_removed {project} в {workspace}"),
        Change::ProjectRestored { project, workspace } => {
            format!("project_restored {project} в {workspace}")
        }
        Change::ProjectForgotten { project, workspace } => {
            format!("project_forgotten {project} в {workspace}")
        }
        Change::ProjectMoved {
            project, from, to, ..
        } => format!("project_moved {project} {from} → {to}"),
        Change::ProjectOpened { project, .. } => format!("project_opened {project}"),
        Change::ProjectRenamed { project, title } => {
            format!("project_renamed {project} «{title}»")
        }
        Change::ProjectPositionSet {
            project,
            workspace,
            from,
            to,
        } => format!(
            "project_position_set {project} в {workspace} {} → {}",
            position_text(*from),
            position_text(*to)
        ),
        Change::ProjectLastWorkbenchSet { project, workbench } => match workbench {
            Some(workbench) => format!("project_last_workbench_set {project} {workbench}"),
            None => format!("project_last_workbench_set {project} нет"),
        },
        Change::WorkbenchInserted { workbench } => {
            format!("workbench_inserted {} «{}»", workbench.id, workbench.title)
        }
        Change::WorkbenchRenamed { workbench, title } => {
            format!("workbench_renamed {workbench} «{title}»")
        }
        Change::WindowSet { active, route } => {
            format!("window_set {active}, {}", route_text(*route))
        }
        Change::PanelAdd { panel } => format!(
            "panel_add {} {} «{}» в {}",
            panel.id, panel.plugin, panel.title, panel.workbench
        ),
        Change::PanelRemove { panel } => format!("panel_remove {panel}"),
        Change::PanelRehome { panel, workbench } => format!("panel_rehome {panel} в {workbench}"),
        Change::PanelData { panel, version, .. } => {
            format!("panel_data {panel} версии {version}")
        }
        Change::PanelOpenedFrom { panel, opened_from } => match opened_from {
            Some(caller) => format!("panel_opened_from {panel} {caller}"),
            None => format!("panel_opened_from {panel} нет"),
        },
        Change::PanelStatus { panel, status } => {
            format!("panel_status {panel} {}", status.as_str())
        }
        Change::LayoutSet { workbench, .. } => format!("layout_set {workbench}"),
    }
}

fn position_text(position: Option<u32>) -> String {
    position.map_or_else(|| "вне списка".to_owned(), |position| position.to_string())
}

/// Ответ `project.open` и `folder.open`.
fn project_opened_text(
    project: ProjectId,
    workbench: Option<WorkbenchId>,
    outcome: ProjectOpenOutcome,
) -> String {
    let Some(workbench) = workbench else {
        return match outcome {
            ProjectOpenOutcome::ChoiceRequired => format!(
                "проект {project} убран в другом воркспейсе: ничего не открыто, выберите project \
                 restore или project move"
            ),
            ProjectOpenOutcome::WorkspaceDeleted => {
                format!("проект {project} в удалённом воркспейсе: ничего не открыто")
            }
            _ => format!("проект {project}: папка не найдена, ничего не открыто"),
        };
    };
    let what = match outcome {
        ProjectOpenOutcome::NewWorkbench => "создана и открыта рабочая область",
        ProjectOpenOutcome::Created => "добавлен, открыта рабочая область",
        ProjectOpenOutcome::Restored => "возвращён в каталог, открыта рабочая область",
        ProjectOpenOutcome::OtherWorkspace => "открыт в своём воркспейсе, рабочая область",
        ProjectOpenOutcome::Opened
        | ProjectOpenOutcome::Found
        | ProjectOpenOutcome::FolderMissing
        | ProjectOpenOutcome::ChoiceRequired
        | ProjectOpenOutcome::WorkspaceDeleted => "открыта рабочая область",
    };
    format!("проект {project}: {what} {workbench}")
}

fn receipt_text(receipt: &LaunchReceipt) -> String {
    let activation = match receipt.activation {
        Activation::Requested => "запрошена",
        Activation::NoUi => "без UI",
    };
    let mut out = format!("активация: {activation}\n");
    for opened in &receipt.opened {
        let _ = writeln!(
            out,
            "{}: {}",
            opened.arg,
            project_opened_text(opened.project, opened.workbench, opened.outcome)
        );
    }
    for refused in &receipt.refused {
        let _ = writeln!(out, "{}: {}", refused.arg, refused.reason.message());
    }
    out
}

fn ui_text(reply: &UiReply) -> String {
    match reply {
        UiReply::Window(window) => window_text(window),
        UiReply::Inspect(inspect) => inspect_text(inspect),
        UiReply::Stats(stats) => stats_text(stats),
        UiReply::Receipts(receipts) => receipts_text(receipts),
        UiReply::Cell(cell) => format!(
            "ячейка: светлота {} ({}), контраст {} ({}), движение {} ({}), PID {}, поколение {}\n",
            lightness_text(cell.lightness.value),
            source_text(cell.lightness.source),
            contrast_text(cell.contrast.value),
            source_text(cell.contrast.source),
            motion_text(cell.motion.value),
            source_text(cell.motion.source),
            cell.pid,
            cell.generation
        ),
        UiReply::Mode(mode) => mode_text(mode),
        UiReply::History(history) => history_text(history),
        UiReply::Overlay(overlay) => overlay_text(overlay),
        UiReply::Cmdline(run) => cmdline_text(run),
        UiReply::Notifications(view) => notifications_text(view),
        UiReply::Notification(run) => notification_run_text(run),
        UiReply::InputJournal(journal) => input_journal_text(journal),
        UiReply::Accepted(accepted) => format!(
            "принято: {}, PID {}, поколение {}\n",
            accepted.command, accepted.pid, accepted.generation
        ),
    }
}

/// Режим панели с фокусом и автомат аккорда выхода.
fn mode_text(view: &ModeView) -> String {
    let panel = view
        .panel
        .map_or_else(|| "нет".to_owned(), |panel| panel.to_string());
    let receiver = match view.receiver {
        Some(ModeReceiver::Panel(_)) => "панель",
        Some(ModeReceiver::GalleryInput(_)) => "приёмник галереи",
        Some(ModeReceiver::Home(_)) => "часть Home",
        None => "нет",
    };
    let exit = match view.exit_receiver {
        Some(ModeReceiver::Panel(panel)) => format!("{}, панель {panel}", view.exit.as_str()),
        Some(ModeReceiver::GalleryInput(generation)) => {
            format!("{}, приёмник галереи {generation}", view.exit.as_str())
        }
        Some(ModeReceiver::Home(home)) => format!("{}, {}", view.exit.as_str(), home_text(home)),
        None => view.exit.as_str().to_owned(),
    };
    format!(
        "режим: {}, панель {panel}, получатель ввода: {receiver}, аккорд выхода: {exit}, PID {}\n",
        view.mode.as_str(),
        view.pid
    )
}

/// Часть вида Home как получатель: `Home navigator, вид 3`.
fn home_text(home: HomeReceiver) -> String {
    format!("Home {}, вид {}", home.part.as_str(), home.view)
}

/// Журнал приёмника ввода галереи: итог и по строке на событие.
fn input_journal_text(view: &InputJournalView) -> String {
    let receiver = match view.receiver {
        ModeReceiver::Panel(panel) => format!("панель {panel}"),
        ModeReceiver::GalleryInput(generation) => format!("приёмник {generation}"),
        ModeReceiver::Home(home) => home_text(home),
    };
    let mut out = format!(
        "журнал ввода: событий {}, {receiver}, режим {}, PID {}\n",
        view.events.len(),
        view.mode.as_str(),
        view.pid
    );
    for (at, event) in view.events.iter().enumerate() {
        let mut mods = String::new();
        for (held, name) in [
            (event.cmd, " cmd"),
            (event.ctrl, " ctrl"),
            (event.alt, " alt"),
            (event.shift, " shift"),
        ] {
            if held {
                mods.push_str(name);
            }
        }
        let repeat = if event.repeat { " повтор" } else { "" };
        out.push_str(&format!(
            "  {}: {} {}{mods}{repeat}\n",
            at + 1,
            event.kind.as_str(),
            event.key_code
        ));
    }
    out
}

/// История переходов активного воркспейса: итог и по строке на точку, текущая отмечена `*`.
/// Открытое наложение, его источник и состав.
fn overlay_text(view: &OverlayView) -> String {
    // Подсказка which-key не модальна: она идёт при `kind` `null`.
    let mut out = format!(
        "наложение: {}, PID {}\n",
        view.kind.map_or("нет", OverlayViewKind::as_str),
        view.pid
    );
    if let Some(source) = &view.source {
        let panel = source
            .panel
            .map_or_else(|| "нет".to_owned(), |panel| panel.to_string());
        let field = if source.field { ", поле" } else { "" };
        out.push_str(&format!(
            "источник: панель {panel}, режим {}{field}\n",
            source.mode.as_str()
        ));
    }
    if let Some(palette) = &view.palette {
        out.push_str(&format!(
            "запрос «{}», категория {}, совпадений {}\n",
            palette.query,
            palette.category.as_str(),
            palette.matched
        ));
        for group in &palette.groups {
            out.push_str(&format!("{}\n", group.title));
            for row in &group.rows {
                let mark = if palette.selected.as_deref() == Some(row.id.as_str()) {
                    '*'
                } else {
                    ' '
                };
                let key = row.key.as_deref().unwrap_or("");
                out.push_str(&format!("{mark} {} ({}) {key}\n", row.title, row.id));
            }
        }
    }
    if let Some(hints) = &view.hints {
        out.push_str(&format!(
            "набрано «{}», меток {}\n",
            hints.typed,
            hints.labels.len()
        ));
        for label in &hints.labels {
            out.push_str(&format!("  {}: {}\n", label.text, label.target));
        }
    }
    if let Some(cmdline) = &view.cmdline {
        out.push_str(&format!(":{}\n", cmdline.text));
    }
    if let Some(popover) = &view.popover {
        let title = popover.title.as_deref().unwrap_or("");
        let focus = if popover.focused {
            ", ввод у него"
        } else {
            ""
        };
        out.push_str(&format!(
            "поповер {} ({}) {title}{focus}\n",
            popover.ck,
            popover.owner.as_str()
        ));
        if let Some(picker) = &popover.picker {
            out.push_str(&format!(
                "запрос «{}»: показано {} из {}\n",
                picker.query, picker.shown, picker.found
            ));
        }
        if let Some(switcher) = &popover.switcher {
            let column = match switcher.column {
                shellio_control::SwitcherColumnView::Projects => "проекты",
                shellio_control::SwitcherColumnView::Workbenches => "рабочие области",
            };
            let id = |id: Option<String>| id.unwrap_or_else(|| "—".to_owned());
            out.push_str(&format!(
                "запрос «{}», колонка: {column}, проект {}, область {}\n",
                switcher.query,
                id(switcher.project.map(|project| project.to_string())),
                id(switcher.workbench.map(|workbench| workbench.to_string())),
            ));
        }
        for row in &popover.rows {
            let mark = if popover.cursor.as_deref() == Some(row.id.as_str()) {
                '*'
            } else {
                ' '
            };
            let action = if row.action {
                ""
            } else {
                ", без действия"
            };
            let sub = row
                .sub
                .as_deref()
                .map(|sub| format!(" — {sub}"))
                .unwrap_or_default();
            let trail = row
                .trail
                .as_deref()
                .map(|trail| format!(" [{trail}]"))
                .unwrap_or_default();
            let key = row
                .key
                .as_deref()
                .map(|key| format!(" <{key}>"))
                .unwrap_or_default();
            let check = if row.current { "✓ " } else { "" };
            out.push_str(&format!(
                "{mark} {check}{}{sub}{trail}{key} ({}{action})\n",
                row.title, row.id
            ));
        }
    }
    if let Some(sheet) = &view.sheet {
        let focus = if sheet.focused {
            ", ввод у него"
        } else {
            ""
        };
        let owner = match sheet.panel {
            Some(panel) => format!("{} {panel}", sheet.owner.as_str()),
            None => sheet.owner.as_str().to_owned(),
        };
        out.push_str(&format!(
            "sheet {} ({owner}) {}{focus}\n",
            sheet.ck, sheet.title
        ));
        for (index, action) in sheet.actions.iter().enumerate() {
            let mark = if sheet.focus_action == Some(index) {
                '*'
            } else {
                ' '
            };
            let key = action
                .key
                .as_deref()
                .map(|key| format!(" {key}"))
                .unwrap_or_default();
            let enabled = if action.enabled {
                ""
            } else {
                ", недоступно"
            };
            out.push_str(&format!(
                "{mark} {}{key} ({}{enabled})\n",
                action.title, action.kind
            ));
        }
        if let Some(record) = &sheet.keymap {
            out.push_str(&keymap_sheet_text(record));
        }
    }
    if let Some(which) = &view.which_key {
        let title = which.title.as_deref().unwrap_or("");
        out.push_str(&format!("префикс {} {title}\n", which.prefix.join(" ")));
        for item in &which.items {
            let group = if item.group { " +" } else { "" };
            out.push_str(&format!("  {} {}{group}\n", item.key, item.label));
        }
    }
    out
}

/// Исход строки `:`.
fn cmdline_text(run: &CmdlineRunView) -> String {
    let mut out = format!(
        ":{} — {}, PID {}\n",
        run.text,
        run.outcome.as_str(),
        run.pid
    );
    if let Some(action) = &run.action {
        let args = run
            .args
            .as_ref()
            .map_or_else(String::new, |args| format!(" {args}"));
        out.push_str(&format!("действие: {action}{args}\n"));
    }
    if let Some(message) = &run.message {
        out.push_str(&format!("{message}\n"));
    }
    out
}

/// Поток уведомлений воркспейса: итог и по строке на уведомление, показанное отмечено `*`.
fn notifications_text(view: &shellio_control::NotificationsView) -> String {
    let workspace = view
        .workspace
        .map_or_else(|| "нет".to_owned(), |workspace| workspace.to_string());
    let mut out = format!(
        "уведомления: {}, +{}, воркспейс {workspace}, PID {}\n",
        view.items.len(),
        view.more,
        view.pid
    );
    for item in &view.items {
        let mark = if view.shown == Some(item.id) {
            '*'
        } else {
            ' '
        };
        out.push_str(&format!(
            "{mark} {} [{}] {}",
            item.id,
            item.tone.as_str(),
            item.title
        ));
        if !item.text.is_empty() {
            out.push_str(&format!(" — {}", item.text));
        }
        if let Some(action) = &item.action {
            out.push_str(&format!(" → {action}"));
        }
        out.push('\n');
    }
    out
}

/// Исход действия уведомления: команда ядра или сообщение отказа.
fn notification_run_text(run: &shellio_control::NotificationRunView) -> String {
    let mut out = format!(
        "уведомление {} — {}, PID {}\n",
        run.id,
        run.outcome.as_str(),
        run.pid
    );
    if let Some(command) = &run.command {
        out.push_str(&format!("команда: {command}\n"));
    }
    if let (Some(reason), Some(message)) = (&run.reason, &run.message) {
        out.push_str(&format!("{reason}: {message}\n"));
    }
    out
}

fn history_text(view: &HistoryView) -> String {
    let workspace = view
        .workspace
        .map_or_else(|| "нет".to_owned(), |workspace| workspace.to_string());
    let cursor = view
        .cursor
        .map_or_else(|| "нет".to_owned(), |cursor| (cursor + 1).to_string());
    let mut out = format!(
        "история: точек {}, текущая {cursor}, воркспейс {workspace}, PID {}\n",
        view.points.len(),
        view.pid
    );
    for (at, point) in view.points.iter().enumerate() {
        let mark = if view.cursor == Some(at) { '*' } else { ' ' };
        out.push_str(&format!(
            "{mark} {}: рабочая область {}, панель {}, режим {}\n",
            at + 1,
            point.workbench,
            point.panel,
            point.mode.as_str()
        ));
    }
    out
}

/// Квитанции действий главного потока: итог и по строке на запись.
fn receipts_text(view: &ReceiptsView) -> String {
    let mut out = format!(
        "квитанций {}, последняя {}\n",
        view.receipts.len(),
        view.last
    );
    for receipt in &view.receipts {
        let revision = receipt
            .revision
            .map_or_else(String::new, |revision| format!(", ревизия {}", revision.0));
        let result = match (receipt.outcome, receipt.panel, &receipt.error) {
            (_, _, Some(error)) => format!("отказ {error}"),
            (Some(outcome), Some(panel), None) => {
                format!("панель {panel} {}{revision}", outcome_text(outcome))
            }
            _ => format!("выполнено{revision}"),
        };
        let source = receipt.source.as_str();
        let _ = match &receipt.plugin {
            Some(plugin) => {
                let workbench = receipt.workbench.map_or_else(
                    || "без рабочей области".to_owned(),
                    |workbench| format!("рабочая область {workbench}"),
                );
                writeln!(
                    out,
                    "  {}: {} ({source}) {plugin}, {workbench}: {result}",
                    receipt.seq, receipt.action
                )
            }
            None => writeln!(
                out,
                "  {}: {} ({source}): {result}",
                receipt.seq, receipt.action
            ),
        };
    }
    out
}

fn rect_text(rect: &Rect) -> String {
    format!("{}×{} в ({}, {})", rect.width, rect.height, rect.x, rect.y)
}

fn yes_no(fact: bool) -> &'static str {
    if fact { "да" } else { "нет" }
}

fn source_text(source: AxisSource) -> &'static str {
    match source {
        AxisSource::System => "система",
        AxisSource::UiAppearance => "ui.appearance",
        AxisSource::Gallery => "галерея",
        AxisSource::Override => "ui.cell",
    }
}

fn window_text(window: &WindowView) -> String {
    let mut out = format!(
        "окно {} владельца PID {}, режим {}\n",
        window.window_number,
        window.pid,
        match window.mode {
            shellio_control::WindowMode::Normal => "normal",
            shellio_control::WindowMode::Gallery => "gallery",
        }
    );
    let _ = writeln!(out, "заголовок «{}»", window.title);
    let _ = writeln!(
        out,
        "кадр {}, масштаб {}, видимо — {}, key — {}",
        rect_text(&window.frame),
        window.backing_scale_factor,
        yes_no(window.visible),
        yes_no(window.key)
    );
    let _ = writeln!(
        out,
        "пространство цвета {}, sRGB — {}",
        window.color_space.name.as_deref().unwrap_or("нет"),
        yes_no(window.color_space.srgb)
    );
    let _ = writeln!(
        out,
        "оформление {}: светлота {} ({}), контраст {} ({}), движение {} ({})",
        window.appearance_choice.as_str(),
        lightness_text(window.lightness.value),
        source_text(window.lightness.source),
        contrast_text(window.contrast.value),
        source_text(window.contrast.source),
        motion_text(window.motion.value),
        source_text(window.motion.source),
    );
    for screen in &window.screens {
        let current = if window.screen == Some(screen.index) {
            ", окно здесь"
        } else {
            ""
        };
        let _ = writeln!(
            out,
            "экран {} «{}»: {}, масштаб {}, до {} кадров/с{current}",
            screen.index,
            screen.name,
            rect_text(&screen.frame),
            screen.backing_scale_factor,
            screen.maximum_frames_per_second
        );
    }
    for owned in &window.windows {
        let screen = owned
            .screen
            .map_or_else(|| "нет".to_owned(), |index| index.to_string());
        let _ = writeln!(
            out,
            "окно {} {}: кадр {}, масштаб {}, экран {screen}, видимо — {}, key — {}",
            match owned.role {
                shellio_control::OwnedWindowRole::Main => "главное",
                shellio_control::OwnedWindowRole::Palette => "палитры",
            },
            owned.window_number,
            rect_text(&owned.frame),
            owned.backing_scale_factor,
            yes_no(owned.visible),
            yes_no(owned.key)
        );
    }
    if let Some(sheet) = &window.sheet {
        let _ = writeln!(
            out,
            "открыт sheet, под замком: {}",
            ids_text(&sheet.projects)
        );
    }
    if window.cross_attention {
        out.push_str("внимание других воркспейсов: показывается\n");
    }
    let revision = window
        .mirror_revision
        .map_or_else(|| "нет".to_owned(), |revision| revision.to_string());
    let _ = writeln!(
        out,
        "ревизия зеркала {revision}, поколение {}",
        window.generation
    );
    out
}

fn component_text(component: &ComponentView) -> String {
    let mut facts = vec![rect_text(&component.frame)];
    if let Some(role) = &component.role {
        facts.push(format!("роль {role}"));
    }
    if let Some(label) = &component.label {
        facts.push(format!("«{label}»"));
    }
    if let Some(ck) = &component.ck {
        facts.push(format!("ключ {ck}"));
    }
    if component.truncated == Some(true) {
        facts.push("текст обрезан".to_owned());
    }
    if let Some(font) = component
        .style
        .as_ref()
        .and_then(|style| style.font.as_ref())
    {
        facts.push(format!("шрифт {} {}", font.face, font.size));
    }
    if let Some(enabled) = component.enabled {
        facts.push(format!("доступен — {}", yes_no(enabled)));
    }
    facts.push(format!("видим — {}", yes_no(component.visible)));
    if component.first_responder {
        facts.push("first responder".to_owned());
    }
    if component.animation_keys > 0 {
        facts.push(format!("анимаций {}", component.animation_keys));
    }
    match &component.state {
        Some(ComponentState::Chrome(chrome)) => facts.push(format!(
            "воркспейс «{}», оформление {}",
            chrome.workspace_text,
            chrome.appearance_choice.as_str()
        )),
        Some(ComponentState::TextField(field)) => facts.push(format!(
            "значение «{}», ввод — {}",
            field.value,
            yes_no(field.editing)
        )),
        Some(ComponentState::Menu(menu)) => facts.push(format!(
            "меню открыто — {}, пунктов {}",
            yes_no(menu.open),
            menu.items.len()
        )),
        Some(ComponentState::TabStrip(strip)) => facts.push(format!(
            "вкладок {}, выбрана {}, режим {}, нагрузка в строке — {}, смещение {}",
            strip.tabs.len(),
            strip.selected.as_deref().unwrap_or("нет"),
            strip.regime.map_or("нет", |regime| match regime {
                TabRegime::Visible => "visible",
                TabRegime::InMenu => "in_menu",
                TabRegime::Scroll => "scroll",
            }),
            yes_no(strip.payload_visible),
            strip.offset
        )),
        Some(ComponentState::VirtualList(list)) => facts.push(format!(
            "строк {}, выбрана {}, видимы {}…{}, смещение {}, создано видов строк {}",
            list.count,
            list.selected.as_deref().unwrap_or("нет"),
            list.visible.first().map_or("нет", |row| row.id.as_str()),
            list.visible.last().map_or("нет", |row| row.id.as_str()),
            list.offset,
            list.row_views_created
        )),
        Some(ComponentState::TreeList(tree)) => facts.push(format!(
            "строк {}, узлов {}, выбран {}, раскрыты {}, смещение {}, создано видов строк {}",
            tree.count,
            tree.nodes,
            tree.selected.as_deref().unwrap_or("нет"),
            if tree.expanded.is_empty() {
                "нет".to_owned()
            } else {
                tree.expanded.join(" ")
            },
            tree.offset,
            tree.row_views_created
        )),
        Some(ComponentState::Part(part)) => facts.push(format!(
            "часть {} {}, вкладок {}, активна {}, показана — {}, фокус — {}, развёрнута — {}",
            zone_text(part.zone),
            part.index,
            part.tabs.len(),
            part.active,
            yes_no(part.shown),
            yes_no(part.focused),
            yes_no(part.zoomed)
        )),
        Some(ComponentState::Panel(panel)) => facts.push(format!(
            "панель {} ({}), вид {}, показана — {}, зона {}, класс {}, статус {}, активна — {}, \
             фокус — {}, вариант {}",
            panel.panel,
            panel.plugin,
            panel.component,
            yes_no(panel.shown),
            panel.zone.map_or("нет", zone_text),
            panel.size.map_or("нет", |size| match size {
                SizeClass::Narrow => "narrow",
                SizeClass::Regular => "regular",
                SizeClass::Wide => "wide",
                SizeClass::ShortBar => "short_bar",
            }),
            panel.status.as_str(),
            yes_no(panel.active),
            yes_no(panel.focused),
            panel.variant.as_deref().unwrap_or("нет")
        )),
        None => {}
    }
    format!(
        "{} ({}): {}\n",
        component.id,
        component.class,
        facts.join(", ")
    )
}

fn inspect_text(inspect: &InspectView) -> String {
    let mut out = format!(
        "окно {}, содержимое {}×{}, поколение {}\n",
        inspect.window_number, inspect.content.width, inspect.content.height, inspect.generation
    );
    for component in &inspect.components {
        out.push_str(&component_text(component));
    }
    if inspect.materials.is_empty() {
        out.push_str("материал: нет\n");
    }
    for material in &inspect.materials {
        let _ = writeln!(
            out,
            "материал {}: видим — {}, свой — {}",
            material.class,
            yes_no(material.visible),
            yes_no(material.own)
        );
    }
    if let Some(gallery) = &inspect.gallery {
        out.push_str(&gallery_text(gallery));
    }
    out
}

const fn lightness_text(value: Lightness) -> &'static str {
    match value {
        Lightness::Light => "светлая",
        Lightness::Dark => "тёмная",
    }
}

const fn contrast_text(value: Contrast) -> &'static str {
    match value {
        Contrast::Normal => "обычный",
        Contrast::Increased => "повышенный",
    }
}

const fn motion_text(value: Motion) -> &'static str {
    match value {
        Motion::Normal => "обычное",
        Motion::Reduced => "уменьшенное",
    }
}

const fn intent_text(value: IntentKind) -> &'static str {
    match value {
        IntentKind::Changed => "changed",
        IntentKind::Submitted => "submitted",
        IntentKind::Cancelled => "cancelled",
        IntentKind::Chosen => "chosen",
        IntentKind::Select => "select",
        IntentKind::Close => "close",
        IntentKind::Split => "split",
        IntentKind::Zoom => "zoom",
        IntentKind::Restore => "restore",
        IntentKind::Activate => "activate",
        IntentKind::Toggle => "toggle",
    }
}

fn gallery_text(gallery: &GalleryView) -> String {
    fn axis<T>(value: Option<T>, text: fn(T) -> &'static str) -> &'static str {
        value.map_or("системная", text)
    }
    let mut out = format!(
        "галерея: дерево {}, окно {}, светлота {}, контраст {}, движение {}, фокус {}, экран {}\n",
        gallery.tree,
        gallery.window,
        axis(gallery.appearance, lightness_text),
        axis(gallery.contrast, contrast_text),
        axis(gallery.motion, motion_text),
        gallery.focus.as_str(),
        gallery
            .screen
            .map_or_else(|| "не задан".to_owned(), |screen| screen.to_string()),
    );
    for record in &gallery.intents {
        let _ = writeln!(
            out,
            "намерение {} {}{}, поколение {}",
            record.component,
            intent_text(record.intent),
            record
                .value
                .as_ref()
                .map_or_else(String::new, |value| format!(" «{value}»")),
            record.generation
        );
    }
    out
}

fn stats_text(stats: &StatsView) -> String {
    let mut out = format!("PID {}, поколение {}\n", stats.pid, stats.generation);
    match &stats.run_loop {
        Some(run_loop) => {
            let p95 = run_loop
                .p95_ms
                .map_or_else(|| "нет".to_owned(), |p95| format!("{p95:.2} мс"));
            let _ = writeln!(
                out,
                "цикл: итераций {}, пробуждений {}, проходов отображения {}, отрисовок {}, \
                 сверх бюджета {}, максимум {:.2} мс, p95 {p95}",
                run_loop.iterations,
                run_loop.wakeups,
                run_loop.display_passes,
                run_loop.draws,
                run_loop.over_budget,
                run_loop.max_ms
            );
        }
        None => out.push_str("цикл: монитор не поставлен\n"),
    }
    match &stats.startup {
        Some(startup) => {
            let _ = writeln!(
                out,
                "старт: отрисовка {:.1} мс, key {:.1} мс, окно key с первым снимком {:.1} мс",
                startup.first_draw_ms, startup.key_ms, startup.key_draw_ms
            );
        }
        None => out.push_str("старт: не наблюдался\n"),
    }
    for instance in &stats.instances {
        let _ = writeln!(
            out,
            "{} {}: создано {}, освобождено {}, живо {}",
            match instance.kind {
                shellio_control::InstanceKind::Class => "класс",
                shellio_control::InstanceKind::Owner => "владелец",
            },
            instance.name,
            instance.created,
            instance.released,
            instance.live
        );
    }
    for body in &stats.bodies_built {
        let _ = writeln!(out, "панель {}: построено тел {}", body.panel, body.built);
    }
    let late: u64 = stats.late_callbacks.iter().map(|late| late.count).sum();
    let _ = writeln!(out, "поздних обратных вызовов: {late}");
    out
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::str::FromStr;
    use std::sync::Arc;

    use shellio_control::{RefuseReason, RefusedArg, RequestId};
    use shellio_core::{
        Diagnostic, Panel, PanelId, PanelStatus, PluginId, ProjectId, ProjectRootId, Revision,
        RootKey, Snapshot, State, Title, TreeProject, TreeRoot, TreeWorkbench, TreeWorkspace,
        UnixMillis, WorkbenchId, WorkbenchLayout, WorkspaceId,
    };

    use super::*;

    fn out(frame: &Response) -> String {
        match text(frame) {
            Text::Out(text) => text,
            Text::Err(text) => panic!("ожидался вывод, получена ошибка {text}"),
        }
    }

    #[test]
    fn overlay_text_shows_which_key_without_a_modal_overlay() {
        let view = OverlayView {
            pid: 7,
            kind: None,
            source: None,
            palette: None,
            hints: None,
            cmdline: None,
            which_key: Some(shellio_control::WhichKeyView {
                prefix: vec!["Ctrl-w".to_owned()],
                title: Some("окно".to_owned()),
                items: vec![
                    shellio_control::WhichItemView {
                        key: "v".to_owned(),
                        label: "Разделить вертикально".to_owned(),
                        group: false,
                    },
                    shellio_control::WhichItemView {
                        key: "z".to_owned(),
                        label: "зоны".to_owned(),
                        group: true,
                    },
                ],
            }),
            popover: None,
            sheet: None,
        };
        assert_eq!(
            overlay_text(&view),
            "наложение: нет, PID 7\nпрефикс Ctrl-w окно\n  v Разделить вертикально\n  z зоны +\n"
        );
        let closed = OverlayView {
            which_key: None,
            ..view
        };
        assert_eq!(overlay_text(&closed), "наложение: нет, PID 7\n");
        let popover = OverlayView {
            popover: Some(shellio_control::PopoverStateView {
                owner: shellio_control::PopoverOwnerView::Gallery,
                ck: "gallery.popover".to_owned(),
                title: Some("Уведомления".to_owned()),
                rows: vec![
                    shellio_control::PopoverRowView {
                        id: "r1".to_owned(),
                        title: "Проект скрыт".to_owned(),
                        sub: None,
                        trail: Some("Показать".to_owned()),
                        count: 0,
                        action: true,
                        current: true,
                        key: Some("⌘1".to_owned()),
                    },
                    shellio_control::PopoverRowView {
                        id: "r2".to_owned(),
                        title: "Проект забыт".to_owned(),
                        sub: Some("Папки на диске не затронуты.".to_owned()),
                        trail: None,
                        count: 0,
                        action: false,
                        current: false,
                        key: None,
                    },
                ],
                cursor: Some("r1".to_owned()),
                focused: true,
                picker: None,
                switcher: None,
            }),
            ..closed
        };
        assert_eq!(
            overlay_text(&popover),
            "наложение: нет, PID 7\nпоповер gallery.popover (gallery) Уведомления, ввод у него\n\
             * ✓ Проект скрыт [Показать] <⌘1> (r1)\n  \
             Проект забыт — Папки на диске не затронуты. (r2, без действия)\n"
        );
        let mut picker = popover.clone();
        if let Some(popover) = picker.popover.as_mut() {
            popover.owner = shellio_control::PopoverOwnerView::Picker;
            popover.ck = "chrome.picker".to_owned();
            popover.title = Some("Проекты в списке".to_owned());
            popover.rows.truncate(1);
            popover.picker = Some(shellio_control::PickerView {
                query: "api".to_owned(),
                shown: 100,
                found: 151,
            });
        }
        assert_eq!(
            overlay_text(&picker),
            "наложение: нет, PID 7\nпоповер chrome.picker (picker) Проекты в списке, ввод у него\n\
             запрос «api»: показано 100 из 151\n\
             * ✓ Проект скрыт [Показать] <⌘1> (r1)\n"
        );
        let mut switcher = picker.clone();
        if let Some(popover) = switcher.popover.as_mut() {
            popover.owner = shellio_control::PopoverOwnerView::Switcher;
            popover.ck = "chrome.switcher".to_owned();
            popover.title = Some("Проект и рабочая область".to_owned());
            popover.picker = None;
            popover.switcher = Some(shellio_control::SwitcherView {
                query: "orb".to_owned(),
                column: shellio_control::SwitcherColumnView::Workbenches,
                project: None,
                workbench: None,
            });
        }
        assert_eq!(
            overlay_text(&switcher),
            "наложение: нет, PID 7\nпоповер chrome.switcher (switcher) Проект и рабочая область, \
             ввод у него\nзапрос «orb», колонка: рабочие области, проект —, область —\n\
             * ✓ Проект скрыт [Показать] <⌘1> (r1)\n"
        );
        let action = |title: &str, kind: &str, enabled, key: Option<&str>| {
            shellio_control::SheetActionView {
                title: title.to_owned(),
                kind: kind.to_owned(),
                enabled,
                key: key.map(str::to_owned),
            }
        };
        let sheet = OverlayView {
            popover: None,
            sheet: Some(shellio_control::SheetStateView {
                owner: shellio_control::SheetOwnerView::Gallery,
                panel: None,
                ck: "gallery.sheet".to_owned(),
                title: "Перенести проект".to_owned(),
                actions: vec![
                    action("Убрать", "danger", false, None),
                    action("Перенести", "primary", true, Some("Cmd-Enter")),
                ],
                focus_action: Some(1),
                focused: true,
                keymap: None,
            }),
            ..popover
        };
        assert_eq!(
            overlay_text(&sheet),
            "наложение: нет, PID 7\nsheet gallery.sheet (gallery) Перенести проект, ввод у него\n  \
             Убрать (danger, недоступно)\n\
             * Перенести Cmd-Enter (primary)\n"
        );
        // Sheet тела панели называет её.
        let panel: PanelId =
            serde_json::from_value(serde_json::json!("00000000-0000-0000-0000-000000000009"))
                .unwrap();
        let mut owned = sheet;
        if let Some(open) = owned.sheet.as_mut() {
            open.owner = shellio_control::SheetOwnerView::Panel;
            open.panel = Some(panel);
            open.focused = false;
        }
        assert!(
            overlay_text(&owned).contains(
                "sheet gallery.sheet (panel 00000000-0000-0000-0000-000000000009) Перенести проект\n"
            ),
            "{}",
            overlay_text(&owned)
        );
        // Форма воркспейса окна называет владельца без панели.
        if let Some(open) = owned.sheet.as_mut() {
            open.owner = shellio_control::SheetOwnerView::Workspace;
            open.panel = None;
        }
        assert!(
            overlay_text(&owned).contains("sheet gallery.sheet (workspace) Перенести проект\n"),
            "{}",
            overlay_text(&owned)
        ); // Sheet тела Home называет владельца без панели.
        if let Some(open) = owned.sheet.as_mut() {
            open.owner = shellio_control::SheetOwnerView::Home;
        }
        assert!(
            overlay_text(&owned).contains("sheet gallery.sheet (home) Перенести проект\n"),
            "{}",
            overlay_text(&owned)
        );
        // Форма каталога окна тоже без панели.
        if let Some(open) = owned.sheet.as_mut() {
            open.owner = shellio_control::SheetOwnerView::Catalog;
        }
        assert!(
            overlay_text(&owned).contains("sheet gallery.sheet (catalog) Перенести проект\n"),
            "{}",
            overlay_text(&owned)
        );
        // Sheet записи называет цель, аккорды, ошибку и ожидание ответа службы.
        if let Some(open) = owned.sheet.as_mut() {
            open.owner = shellio_control::SheetOwnerView::KeymapRecord;
            open.keymap = Some(KeymapSheetView {
                action: "layout.split".to_owned(),
                args: Some(serde_json::json!({ "axis": "row" })),
                title: "Разделить по горизонтали".to_owned(),
                chords: vec!["Space".to_owned(), "z".to_owned()],
                error: Some("Сочетание занято системой.".to_owned()),
                effects: None,
                pending: true,
            });
        }
        let text = overlay_text(&owned);
        assert!(
            text.contains("(keymap-record) Перенести проект\n")
                && text.contains(
                    "запись layout.split {\"axis\":\"row\"} «Разделить по горизонтали»: Space z, \
                 запись ждёт ответа\nошибка: Сочетание занято системой.\n"
                ),
            "{text}"
        );
        // Sheet конфликта печатает набор эффектов с отпечатком; пустая запись — «пусто».
        if let Some(open) = owned.sheet.as_mut() {
            open.owner = shellio_control::SheetOwnerView::KeymapConflict;
            if let Some(record) = open.keymap.as_mut() {
                record.chords.clear();
                record.error = None;
                record.pending = false;
                record.effects = Some(keymap_effects());
            }
        }
        let text = overlay_text(&owned);
        assert!(
            text.contains("(keymap-conflict) Перенести проект\n")
                && text.contains("«Разделить по горизонтали»: пусто\n")
                && text.contains("  отпечаток 5f1d0c3a9e7b2468\n")
                && !text.contains("ошибка:"),
            "{text}"
        );
    }

    fn sample_tree(workspace: WorkspaceId, workbench: WorkbenchId) -> TreeView {
        TreeView {
            active_workspace: Some(workspace),
            route: Some(Route::Workbench(workbench)),
            workspaces: vec![TreeWorkspace {
                id: workspace,
                title: Title::new("Дом").unwrap(),
                last_workbench: Some(workbench),
                projects: vec![TreeProject {
                    id: ProjectId::from_str("00000000-0000-0000-0000-000000000002").unwrap(),
                    title: Title::new("Приложение").unwrap(),
                    list_position: Some(0),
                    last_opened_at: None,
                    roots: vec![TreeRoot {
                        id: ProjectRootId::from_str("00000000-0000-0000-0000-000000000003")
                            .unwrap(),
                        path: PathBuf::from("/src/app"),
                        kind: RootKind::Folder,
                        key: RootKey::new("/src/app"),
                    }],
                    workbenches: vec![TreeWorkbench {
                        id: workbench,
                        title: Title::new("Основная").unwrap(),
                    }],
                }],
            }],
        }
    }

    #[test]
    fn keymap_text_lists_rows_and_diagnostics() {
        use shellio_control::{KeymapDiagnostic, KeymapRow, KeymapSource};

        let view = KeymapView {
            version: 2,
            leader: "Space".into(),
            bindings: vec![
                KeymapRow {
                    context: "navigation".into(),
                    sequence: "Ctrl-w v".into(),
                    action: "layout.split".into(),
                    args: Some(serde_json::json!({"axis": "row"})),
                    source: KeymapSource::Default,
                },
                KeymapRow {
                    context: "global".into(),
                    sequence: "Cmd-Alt-b".into(),
                    action: "layout.toggle.bottom".into(),
                    args: None,
                    source: KeymapSource::File,
                },
            ],
            diagnostics: vec![KeymapDiagnostic {
                line: Some(4),
                kind: "unknown_action".into(),
                reason: "неизвестное действие «x»".into(),
                message: "keymap.toml, строка 4: неизвестное действие «x» — привязка отключена"
                    .into(),
            }],
        };
        let expected = "keymap версия 2, лидер Space, строк 2, диагностика 1\n  \
                        navigation  Ctrl-w v  layout.split {\"axis\":\"row\"}  [default]\n  \
                        global  Cmd-Alt-b  layout.toggle.bottom  [file]\n  \
                        ! keymap.toml, строка 4: неизвестное действие «x» — привязка отключена";
        let reply = Response::Ok {
            id: RequestId(2),
            value: OkValue::Keymap(view.clone()),
        };
        assert_eq!(out(&reply), expected);
        let frame = Response::Keymap {
            id: RequestId(2),
            keymap: view,
        };
        assert_eq!(out(&frame), expected);
    }

    fn keymap_effects() -> KeymapEffects {
        use shellio_control::{KeymapConflict, KeymapSource, KeymapWrite};

        KeymapEffects {
            action: "layout.split".to_owned(),
            args: Some(serde_json::json!({"axis": "row"})),
            write: Some(KeymapWrite {
                context: "navigation".to_owned(),
                sequence: "Space z v".to_owned(),
            }),
            replaced: vec![KeymapRow {
                context: "navigation".to_owned(),
                sequence: "Ctrl-w v".to_owned(),
                action: "layout.split".to_owned(),
                args: Some(serde_json::json!({"axis": "row"})),
                source: KeymapSource::Default,
            }],
            conflicts: vec![
                KeymapConflict {
                    context: "navigation".to_owned(),
                    sequence: "Space z".to_owned(),
                    action: "layout.zoom".to_owned(),
                    args: None,
                    source: KeymapSource::Default,
                    own: false,
                },
                KeymapConflict {
                    context: "global".to_owned(),
                    sequence: "Space z v x".to_owned(),
                    action: "layout.split".to_owned(),
                    args: Some(serde_json::json!({"axis": "row"})),
                    source: KeymapSource::File,
                    own: true,
                },
            ],
            fingerprint: "5f1d0c3a9e7b2468".to_owned(),
        }
    }

    const EFFECTS_TEXT: &str = "  цель layout.split {\"axis\":\"row\"}\n  \
                                привязка  navigation  Space z v\n  \
                                снимается  navigation  Ctrl-w v  layout.split {\"axis\":\"row\"}  \
                                [default]\n  \
                                конфликт  navigation  Space z  layout.zoom  [default]\n  \
                                своя конфликт  global  Space z v x  layout.split \
                                {\"axis\":\"row\"}  [file]\n  \
                                отпечаток 5f1d0c3a9e7b2468";

    #[test]
    fn keymap_edit_text_lists_the_applied_effects_with_the_fingerprint() {
        let edited = KeymapEdited {
            effects: keymap_effects(),
            keymap: KeymapView {
                version: 4,
                ..KeymapView::default()
            },
        };
        let reply = Response::Ok {
            id: RequestId(2),
            value: OkValue::KeymapEdit(Box::new(edited.clone())),
        };
        assert_eq!(
            out(&reply),
            format!("keymap записан, версия 4\n{EFFECTS_TEXT}")
        );
        let mut unbound = edited;
        unbound.effects.write = None;
        unbound.effects.conflicts.clear();
        let reply = Response::Ok {
            id: RequestId(2),
            value: OkValue::KeymapEdit(Box::new(unbound)),
        };
        assert!(out(&reply).starts_with("привязки сняты, версия 4\n  цель layout.split"));
    }

    #[test]
    fn keymap_refusals_name_the_set_the_binding_and_the_chord() {
        use shellio_control::{KeymapRefusal, KeymapSource};

        let conflict = ControlError::from(KeymapRefusal::Conflict {
            message: "Сочетание занято.".to_owned(),
            effects: Box::new(keymap_effects()),
            stale: false,
        });
        assert_eq!(
            control_text(&conflict),
            format!("keymap_conflict: Сочетание занято.\n{EFFECTS_TEXT}")
        );
        let stale = ControlError::from(KeymapRefusal::Conflict {
            message: "Сочетание занято.".to_owned(),
            effects: Box::new(keymap_effects()),
            stale: true,
        });
        assert_eq!(
            control_text(&stale),
            format!(
                "keymap_conflict: Сочетание занято.\n  набор изменился после подтверждения, \
                 новый:\n{EFFECTS_TEXT}"
            )
        );
        let foreign = ControlError::from(KeymapRefusal::Foreign {
            message: "Чужая привязка.".to_owned(),
            binding: KeymapRow {
                context: "global".to_owned(),
                sequence: "Cmd-1".to_owned(),
                action: "workspace.focus.index".to_owned(),
                args: Some(serde_json::json!({"index": 1})),
                source: KeymapSource::Default,
            },
        });
        assert_eq!(
            control_text(&foreign),
            "keymap_foreign_binding: Чужая привязка.\n  занято: global  Cmd-1  \
             workspace.focus.index {\"index\":1}  [default]"
        );
        let reserved = ControlError::from(KeymapRefusal::Reserved {
            message: "Система.".to_owned(),
            chord: Some("Cmd-Tab".to_owned()),
            binding: None,
        });
        assert_eq!(
            control_text(&reserved),
            "keymap_reserved: Система.\n  сочетание системы: Cmd-Tab"
        );
    }

    #[test]
    fn settings_text_lists_values_with_sources_and_diagnostics() {
        use shellio_control::{SettingSource, SettingView, SettingsDiagnostic};

        let view = SettingsView {
            version: 3,
            values: vec![
                SettingView {
                    key: "appearance.theme".into(),
                    value: serde_json::json!("dark"),
                    source: SettingSource::File,
                },
                SettingView {
                    key: "workspaces.cross_attention".into(),
                    value: serde_json::json!(false),
                    source: SettingSource::Default,
                },
            ],
            diagnostics: vec![SettingsDiagnostic {
                line: Some(4),
                kind: "unknown_key".into(),
                reason: "неизвестный ключ «colour»".into(),
                message: "settings.toml, строка 4: неизвестный ключ «colour» — параметр пропущен"
                    .into(),
            }],
        };
        let expected = "настройки версия 3, параметров 2, диагностика 1\n  \
                        appearance.theme = dark  [file]\n  \
                        workspaces.cross_attention = false  [default]\n  \
                        ! settings.toml, строка 4: неизвестный ключ «colour» — параметр пропущен\n";
        let reply = Response::Ok {
            id: RequestId(2),
            value: OkValue::Settings(view.clone()),
        };
        assert_eq!(out(&reply), expected);
        let frame = Response::Settings {
            id: RequestId(2),
            settings: view,
        };
        assert_eq!(out(&frame), expected);
    }

    #[test]
    fn tree_text_hides_window_outside_scope() {
        let workspace = WorkspaceId::from_str("00000000-0000-0000-0000-000000000001").unwrap();
        let workbench = WorkbenchId::from_str("00000000-0000-0000-0000-000000000004").unwrap();
        let reply = |tree: TreeView| Response::Ok {
            id: RequestId(2),
            value: OkValue::Reply(Reply {
                revision: Revision(5),
                value: ReplyValue::Tree(tree),
            }),
        };
        let mut tree = sample_tree(workspace, workbench);
        let shown = out(&reply(tree.clone()));
        assert!(
            shown.contains(&format!(
                "окно: воркспейс {workspace}, рабочая область {workbench}"
            )),
            "{shown}"
        );
        assert!(shown.contains("корень /src/app (папка)"), "{shown}");
        assert!(
            shown.contains(&format!("рабочая область {workbench} «Основная»")),
            "{shown}"
        );

        tree.active_workspace = None;
        let shown = out(&reply(tree.clone()));
        assert!(shown.contains("окно: активного воркспейса нет"), "{shown}");

        tree.route = None;
        let shown = out(&reply(tree));
        assert!(shown.contains("окно: вне области"), "{shown}");
    }

    #[test]
    fn stream_command_and_events_frames_have_text() {
        let id = RequestId(2);
        let workspace = WorkspaceId::from_str("00000000-0000-0000-0000-000000000001").unwrap();
        let project = ProjectId::from_str("00000000-0000-0000-0000-000000000002").unwrap();
        let root = ProjectRootId::from_str("00000000-0000-0000-0000-000000000003").unwrap();
        let workbench = WorkbenchId::from_str("00000000-0000-0000-0000-000000000004").unwrap();
        let snapshot = Snapshot {
            revision: Revision(7),
            state: Arc::new(State::default()),
        };
        assert_eq!(
            out(&Response::Snapshot {
                id,
                snapshot: snapshot.clone()
            }),
            "снимок: ревизия 7\n"
        );
        assert_eq!(
            out(&Response::Reset {
                id,
                snapshot: snapshot.clone()
            }),
            "сброс: подписка отстала, снимок на ревизии 7\n"
        );

        let event = Event {
            revision: Revision(8),
            changes: vec![
                Change::WorkspaceRenamed {
                    workspace,
                    title: Title::new("Бета").unwrap(),
                },
                Change::WindowSet {
                    active: workspace,
                    route: Route::Workbench(workbench),
                },
            ],
            origin: Some(Origin::Socket),
        };
        let event_line = format!(
            "ревизия 8 (сокет): workspace_renamed {workspace} «Бета»; window_set {workspace}, рабочая область {workbench}\n"
        );
        assert_eq!(
            out(&Response::Event {
                id,
                event: event.clone()
            }),
            event_line
        );

        let panel = PanelId::from_str("00000000-0000-0000-0000-000000000005").unwrap();
        let layout_event = Event {
            revision: Revision(9),
            changes: vec![
                Change::PanelAdd {
                    panel: Panel {
                        id: panel,
                        workbench,
                        plugin: PluginId::new("terminal").unwrap(),
                        title: Title::new("Терминал").unwrap(),
                        created_at: UnixMillis(1),
                    },
                },
                Change::LayoutSet {
                    workbench,
                    layout: WorkbenchLayout::default_for(panel, panel),
                },
                Change::PanelRemove { panel },
            ],
            origin: None,
        };
        assert_eq!(
            out(&Response::Event {
                id,
                event: layout_event
            }),
            format!(
                "ревизия 9: panel_add {panel} terminal «Терминал» в {workbench}; \
                 layout_set {workbench}; panel_remove {panel}\n"
            )
        );

        // Данные панели в текст не идут: их читает `--json`.
        let catalog_event = Event {
            revision: Revision(11),
            changes: vec![
                Change::ProjectRenamed {
                    project,
                    title: Title::new("Приложение").unwrap(),
                },
                Change::ProjectPositionSet {
                    project,
                    workspace,
                    from: Some(1),
                    to: None,
                },
                Change::WorkspacePositionSet {
                    workspace,
                    from: 0,
                    to: 2,
                },
            ],
            origin: None,
        };
        assert_eq!(
            out(&Response::Event {
                id,
                event: catalog_event
            }),
            format!(
                "ревизия 11: project_renamed {project} «Приложение»; \
                 project_position_set {project} в {workspace} 1 → вне списка; \
                 workspace_position_set {workspace} 0 → 2\n"
            )
        );

        let panel_event = Event {
            revision: Revision(10),
            changes: vec![
                Change::PanelData {
                    panel,
                    version: 2,
                    data: r#"{"key":"c"}"#.to_owned(),
                },
                Change::PanelStatus {
                    panel,
                    status: PanelStatus::StateNewer,
                },
                Change::PanelRehome { panel, workbench },
                Change::PanelOpenedFrom {
                    panel,
                    opened_from: Some(panel),
                },
                Change::PanelOpenedFrom {
                    panel,
                    opened_from: None,
                },
            ],
            origin: None,
        };
        assert_eq!(
            out(&Response::Event {
                id,
                event: panel_event
            }),
            format!(
                "ревизия 10: panel_data {panel} версии 2; panel_status {panel} state_newer; \
                 panel_rehome {panel} в {workbench}; panel_opened_from {panel} {panel}; \
                 panel_opened_from {panel} нет\n"
            )
        );

        let command = |value| Response::Ok {
            id,
            value: OkValue::Reply(Reply {
                revision: Revision(9),
                value: ReplyValue::Command(value),
            }),
        };
        assert_eq!(
            out(&command(CommandValue::Workspace { workspace })),
            format!("ревизия 9: воркспейс {workspace}\n")
        );
        assert_eq!(
            out(&command(CommandValue::Project {
                project,
                root,
                restored: false,
            })),
            format!("ревизия 9: проект {project}, корень {root}\n")
        );
        assert_eq!(
            out(&command(CommandValue::Workbench { workbench })),
            format!("ревизия 9: рабочая область {workbench}\n")
        );
        assert_eq!(out(&command(CommandValue::None)), "ревизия 9: готово\n");
        let slot = ListSlot {
            project,
            workspace,
            position: 2,
        };
        assert_eq!(
            out(&command(CommandValue::Hidden { hidden: vec![slot] })),
            format!("ревизия 9: скрыты, прежние позиции: проект {project} в {workspace}: 2\n")
        );
        assert_eq!(
            out(&command(CommandValue::Shown { shown: vec![slot] })),
            format!("ревизия 9: показаны, позиции: проект {project} в {workspace}: 2\n")
        );
        assert_eq!(
            out(&command(CommandValue::Shown { shown: Vec::new() })),
            "ревизия 9: без изменений\n"
        );
        assert_eq!(
            out(&command(CommandValue::Panel { panel })),
            format!("ревизия 9: панель {panel}\n")
        );
        for (outcome, said) in [
            (OpenOutcome::Created, "создана"),
            (OpenOutcome::Focused, "в фокусе"),
            (OpenOutcome::Moved, "переехала"),
            (OpenOutcome::Routed, "окно перешло к ней"),
        ] {
            assert_eq!(
                out(&command(CommandValue::Opened {
                    panel,
                    workbench,
                    outcome
                })),
                format!("ревизия 9: панель {panel} в рабочей области {workbench}: {said}\n")
            );
        }

        let since = |since| Response::Ok {
            id,
            value: OkValue::EventsSince(since),
        };
        assert_eq!(
            out(&since(EventsSince::Events(Vec::new()))),
            "событий нет\n"
        );
        assert_eq!(out(&since(EventsSince::Events(vec![event]))), event_line);
        assert_eq!(
            out(&since(EventsSince::Reset(snapshot))),
            "сброс: курсор вне буфера, снимок на ревизии 7\n"
        );
    }

    #[test]
    fn status_text_lists_diagnostics() {
        let status = |diagnostics| Response::Ok {
            id: RequestId(2),
            value: OkValue::Reply(Reply {
                revision: Revision(3),
                value: ReplyValue::Status(StatusView {
                    schema_version: 1,
                    state_db: PathBuf::from("/state/state.db"),
                    diagnostics,
                }),
            }),
        };
        let shown = out(&status(Vec::new()));
        assert_eq!(
            shown,
            "ревизия 3\nсхема 1\nбаза /state/state.db\nдиагностика: нет\n"
        );
        let shown = out(&status(vec![Diagnostic {
            table: "projects".into(),
            rowid: 4,
            reason: "висячая ссылка".into(),
        }]));
        assert!(
            shown.contains("диагностика: 1\n  projects#4: висячая ссылка\n"),
            "{shown}"
        );
    }

    #[test]
    fn refusals_go_to_stderr() {
        let frame = Response::Error {
            id: Some(RequestId(2)),
            error: ControlError::owner_leaving(),
        };
        assert!(matches!(text(&frame), Text::Err(text) if text.starts_with("owner_leaving: ")));
    }

    #[test]
    fn input_journal_has_text() {
        use shellio_control::{InputEventKind, InputEventView, PanelMode};

        let down = InputEventView {
            kind: InputEventKind::Down,
            key_code: 42,
            cmd: false,
            ctrl: true,
            alt: false,
            shift: true,
            repeat: true,
        };
        let view = InputJournalView {
            pid: 42,
            receiver: ModeReceiver::GalleryInput(3),
            mode: PanelMode::Input,
            events: vec![
                down,
                InputEventView {
                    kind: InputEventKind::Up,
                    shift: false,
                    repeat: false,
                    ..down
                },
            ],
        };
        assert_eq!(
            ui_text(&UiReply::InputJournal(view.clone())),
            "журнал ввода: событий 2, приёмник 3, режим input, PID 42\n\
             \x20 1: down 42 ctrl shift повтор\n\
             \x20 2: up 42 ctrl\n"
        );
        let empty = InputJournalView {
            events: Vec::new(),
            mode: PanelMode::Navigation,
            ..view
        };
        assert_eq!(
            ui_text(&UiReply::InputJournal(empty)),
            "журнал ввода: событий 0, приёмник 3, режим navigation, PID 42\n"
        );
    }

    #[test]
    fn ui_notifications_have_text() {
        use shellio_control::{
            NotificationOutcome, NotificationRunView, NotificationTone, NotificationView,
            NotificationsView,
        };

        let empty = NotificationsView {
            pid: 42,
            workspace: None,
            items: Vec::new(),
            shown: None,
            more: 0,
        };
        assert_eq!(
            ui_text(&UiReply::Notifications(empty.clone())),
            "уведомления: 0, +0, воркспейс нет, PID 42\n"
        );
        let two = NotificationsView {
            items: vec![
                NotificationView {
                    id: 1,
                    tone: NotificationTone::Ok,
                    title: "Проект забыт".into(),
                    text: String::new(),
                    action: None,
                },
                NotificationView {
                    id: 2,
                    tone: NotificationTone::Info,
                    title: "Проект «web» убран из каталога".into(),
                    text: "Папки на диске не затронуты.".into(),
                    action: Some("Вернуть проект".into()),
                },
            ],
            shown: Some(2),
            more: 1,
            ..empty
        };
        assert_eq!(
            ui_text(&UiReply::Notifications(two)),
            "уведомления: 2, +1, воркспейс нет, PID 42\n\
             \x20 1 [ok] Проект забыт\n\
             * 2 [info] Проект «web» убран из каталога — Папки на диске не затронуты. → Вернуть проект\n"
        );
        let run = NotificationRunView {
            pid: 42,
            id: 2,
            outcome: NotificationOutcome::Run,
            command: Some("project.restore".into()),
            reason: None,
            message: None,
        };
        assert_eq!(
            ui_text(&UiReply::Notification(run)),
            "уведомление 2 — run, PID 42\nкоманда: project.restore\n"
        );
        let refused = NotificationRunView {
            pid: 42,
            id: 9,
            outcome: NotificationOutcome::Refused,
            command: None,
            reason: Some("stale".into()),
            message: Some("Уведомления уже нет".into()),
        };
        assert_eq!(
            ui_text(&UiReply::Notification(refused)),
            "уведомление 9 — refused, PID 42\nstale: Уведомления уже нет\n"
        );
    }

    #[test]
    fn ui_history_has_text() {
        use shellio_control::{HistoryPoint, PanelMode};

        let empty = HistoryView {
            pid: 42,
            workspace: None,
            points: Vec::new(),
            cursor: None,
        };
        assert_eq!(
            ui_text(&UiReply::History(empty.clone())),
            "история: точек 0, текущая нет, воркспейс нет, PID 42\n"
        );
        let workspace = "00000000-0000-0000-0000-000000000001";
        let workbench = "00000000-0000-0000-0000-000000000002";
        let (a, b) = (
            "00000000-0000-0000-0000-000000000003",
            "00000000-0000-0000-0000-000000000004",
        );
        let id = |text: &str| serde_json::json!(text);
        let point = |panel: &str, mode| HistoryPoint {
            workbench: serde_json::from_value(id(workbench)).unwrap(),
            panel: serde_json::from_value(id(panel)).unwrap(),
            mode,
        };
        let two = HistoryView {
            workspace: Some(serde_json::from_value(id(workspace)).unwrap()),
            points: vec![point(a, PanelMode::Input), point(b, PanelMode::Navigation)],
            cursor: Some(1),
            ..empty
        };
        assert_eq!(
            ui_text(&UiReply::History(two)),
            format!(
                "история: точек 2, текущая 2, воркспейс {workspace}, PID 42\n\
                 \x20 1: рабочая область {workbench}, панель {a}, режим input\n\
                 * 2: рабочая область {workbench}, панель {b}, режим navigation\n"
            )
        );
    }

    #[test]
    fn ui_mode_has_text() {
        use shellio_control::{ExitChordState, HomePartView, PanelMode};

        let idle = ModeView {
            pid: 42,
            panel: None,
            mode: PanelMode::Navigation,
            receiver: None,
            exit: ExitChordState::Idle,
            exit_receiver: None,
        };
        assert_eq!(
            ui_text(&UiReply::Mode(idle.clone())),
            "режим: navigation, панель нет, получатель ввода: нет, аккорд выхода: idle, PID 42\n"
        );
        let id = "00000000-0000-0000-0000-000000000003";
        let panel = serde_json::from_value(serde_json::json!(id)).unwrap();
        let armed = ModeView {
            panel: Some(panel),
            mode: PanelMode::Input,
            receiver: Some(ModeReceiver::Panel(panel)),
            exit: ExitChordState::Armed,
            exit_receiver: Some(ModeReceiver::Panel(panel)),
            ..idle
        };
        assert_eq!(
            ui_text(&UiReply::Mode(armed)),
            format!(
                "режим: input, панель {id}, получатель ввода: панель, аккорд выхода: armed, \
                 панель {id}, PID 42\n"
            )
        );
        let home = ModeReceiver::Home(HomeReceiver {
            part: HomePartView::Navigator,
            view: 3,
        });
        let on_home = ModeView {
            panel: None,
            mode: PanelMode::Navigation,
            receiver: Some(home),
            exit: ExitChordState::Armed,
            exit_receiver: Some(home),
            ..idle
        };
        assert_eq!(
            ui_text(&UiReply::Mode(on_home)),
            "режим: navigation, панель нет, получатель ввода: часть Home, аккорд выхода: armed, \
             Home navigator, вид 3, PID 42\n"
        );
    }

    #[test]
    fn ui_window_lists_owner_windows() {
        use shellio_control::{Axis, ColorSpaceView, OwnedWindowRole, OwnedWindowView, WindowMode};
        use shellio_core::AppearanceChoice;

        let frame = |x, y, width, height| Rect {
            x,
            y,
            width,
            height,
        };
        let window = WindowView {
            pid: 42,
            mode: WindowMode::Normal,
            window_number: 7,
            frame: frame(370.0, 240.0, 1180.0, 720.0),
            backing_scale_factor: 2.0,
            visible: true,
            key: false,
            color_space: ColorSpaceView {
                name: None,
                srgb: true,
            },
            title: "shellio".into(),
            appearance_choice: AppearanceChoice::System,
            lightness: Axis {
                value: Lightness::Light,
                source: AxisSource::System,
            },
            contrast: Axis {
                value: Contrast::Normal,
                source: AxisSource::System,
            },
            motion: Axis {
                value: Motion::Normal,
                source: AxisSource::System,
            },
            screen: Some(0),
            maximum_frames_per_second: Some(120),
            screens: Vec::new(),
            mirror_revision: None,
            generation: 3,
            sheet: Some(shellio_control::SheetView {
                projects: Vec::new(),
            }),
            cross_attention: true,
            windows: vec![
                OwnedWindowView {
                    role: OwnedWindowRole::Main,
                    window_number: 7,
                    frame: frame(370.0, 240.0, 1180.0, 720.0),
                    backing_scale_factor: 2.0,
                    visible: true,
                    key: false,
                    screen: Some(0),
                },
                OwnedWindowView {
                    role: OwnedWindowRole::Palette,
                    window_number: 9,
                    frame: frame(575.0, 324.0, 770.0, 642.0),
                    backing_scale_factor: 2.0,
                    visible: true,
                    key: true,
                    screen: None,
                },
            ],
        };
        let shown = ui_text(&UiReply::Window(Box::new(window)));
        assert!(shown.contains("открыт sheet, под замком: нет"), "{shown}");
        assert!(
            shown.contains("внимание других воркспейсов: показывается"),
            "{shown}"
        );
        assert!(
            shown.contains(
                "окно главное 7: кадр 1180×720 в (370, 240), масштаб 2, экран 0, видимо — да, key — нет"
            ),
            "{shown}"
        );
        assert!(
            shown.contains(
                "окно палитры 9: кадр 770×642 в (575, 324), масштаб 2, экран нет, видимо — да, key — да"
            ),
            "{shown}"
        );
    }

    #[test]
    fn ui_accepted_and_reads_have_text() {
        use shellio_control::{Accepted, InspectView, Size, StatsView};

        let accepted = UiReply::Accepted(Accepted {
            command: "app.quit".into(),
            pid: 42,
            generation: 3,
        });
        assert_eq!(
            ui_text(&accepted),
            "принято: app.quit, PID 42, поколение 3\n"
        );
        let empty = InspectView {
            window_number: 7,
            content: Size {
                width: 1180.0,
                height: 720.0,
            },
            generation: 3,
            components: Vec::new(),
            materials: Vec::new(),
            gallery: None,
        };
        let shown = ui_text(&UiReply::Inspect(Box::new(empty.clone())));
        assert!(shown.starts_with("окно 7, содержимое 1180×720"), "{shown}");
        assert!(shown.contains("материал: нет"), "{shown}");
        assert!(!shown.contains("галерея"), "{shown}");
        let gallery = InspectView {
            gallery: Some(GalleryView {
                tree: 2,
                window: 1,
                appearance: None,
                contrast: Some(shellio_control::Contrast::Increased),
                motion: None,
                focus: shellio_control::GalleryFocus::Field,
                screen: None,
                intents: vec![shellio_control::IntentRecord {
                    generation: 4,
                    component: "gallery.menu".into(),
                    intent: IntentKind::Chosen,
                    value: Some("copy".into()),
                }],
            }),
            ..empty
        };
        let shown = ui_text(&UiReply::Inspect(Box::new(gallery)));
        assert!(
            shown.contains("галерея: дерево 2, окно 1, светлота системная, контраст повышенный"),
            "{shown}"
        );
        assert!(
            shown.contains("намерение gallery.menu chosen «copy», поколение 4"),
            "{shown}"
        );
        let stats = StatsView {
            pid: 42,
            generation: 3,
            instances: Vec::new(),
            late_callbacks: Vec::new(),
            run_loop: None,
            startup: None,
            animations: Vec::new(),
            row_views: Vec::new(),
            gallery_trees: Vec::new(),
            bodies_built: Vec::new(),
            key_latency: None,
            palette_latency: None,
        };
        let shown = ui_text(&UiReply::Stats(Box::new(stats)));
        assert!(shown.contains("монитор не поставлен"), "{shown}");
        assert!(shown.contains("старт: не наблюдался"), "{shown}");
    }

    #[test]
    fn ui_receipts_text_tells_success_from_refusal() {
        use shellio_control::{ReceiptSource, ReceiptView};
        use shellio_core::Revision;

        let empty = ui_text(&UiReply::Receipts(ReceiptsView::default()));
        assert_eq!(empty, "квитанций 0, последняя 0\n");

        let panel: shellio_core::PanelId = "00000000-0000-0000-0000-000000000003".parse().unwrap();
        let workbench: shellio_core::WorkbenchId =
            "00000000-0000-0000-0000-000000000002".parse().unwrap();
        let record = |seq, plugin: &str| ReceiptView {
            seq,
            action: "panel.open".into(),
            source: ReceiptSource::Menu,
            workbench: Some(workbench),
            plugin: Some(plugin.into()),
            outcome: None,
            panel: None,
            revision: None,
            error: None,
        };
        let view = ReceiptsView {
            last: 19,
            receipts: vec![
                ReceiptView {
                    outcome: Some(OpenOutcome::Created),
                    panel: Some(panel),
                    revision: Some(Revision(41)),
                    ..record(17, "demo-list")
                },
                ReceiptView {
                    error: Some("busy".into()),
                    ..record(18, "terminal")
                },
                ReceiptView {
                    workbench: None,
                    error: Some("invalid_argument".into()),
                    ..record(19, "demo-native")
                },
                ReceiptView {
                    action: "layout.toggle.navigator".into(),
                    source: ReceiptSource::Key,
                    workbench: None,
                    plugin: None,
                    revision: Some(Revision(42)),
                    ..record(20, "")
                },
                ReceiptView {
                    action: "ui.appearance.cycle".into(),
                    source: ReceiptSource::Button,
                    workbench: None,
                    plugin: None,
                    ..record(21, "")
                },
            ],
        };
        assert_eq!(
            ui_text(&UiReply::Receipts(view)),
            format!(
                "квитанций 5, последняя 19\n\
                 \x20 17: panel.open (menu) demo-list, рабочая область {workbench}: панель {panel} создана, ревизия 41\n\
                 \x20 18: panel.open (menu) terminal, рабочая область {workbench}: отказ busy\n\
                 \x20 19: panel.open (menu) demo-native, без рабочей области: отказ invalid_argument\n\
                 \x20 20: layout.toggle.navigator (key): выполнено, ревизия 42\n\
                 \x20 21: ui.appearance.cycle (button): выполнено\n"
            )
        );
        for (outcome, said) in [
            (OpenOutcome::Focused, "в фокусе"),
            (OpenOutcome::Moved, "переехала"),
            (OpenOutcome::Routed, "окно перешло к ней"),
        ] {
            let shown = ui_text(&UiReply::Receipts(ReceiptsView {
                last: 1,
                receipts: vec![ReceiptView {
                    outcome: Some(outcome),
                    panel: Some(panel),
                    revision: Some(Revision(2)),
                    ..record(1, "demo-list")
                }],
            }));
            assert!(
                shown.ends_with(&format!("панель {panel} {said}, ревизия 2\n")),
                "{shown}"
            );
        }
    }

    #[test]
    fn receipt_text_names_opened_and_refused_folders() {
        let project = ProjectId::from_bytes([2; 16]);
        let workbench = WorkbenchId::from_bytes([4; 16]);
        let receipt = LaunchReceipt {
            opened: vec![shellio_control::OpenedArg {
                arg: "/src/a".into(),
                project,
                workbench: Some(workbench),
                outcome: ProjectOpenOutcome::Created,
            }],
            activation: Activation::NoUi,
            refused: vec![RefusedArg {
                arg: "/tmp/f".into(),
                reason: RefuseReason::NotADirectory,
            }],
        };
        let shown = receipt_text(&receipt);
        assert!(
            shown.contains(&format!(
                "/src/a: проект {project}: добавлен, открыта рабочая область {workbench}"
            )),
            "{shown}"
        );
        assert!(shown.contains("/tmp/f: не открыт: это не папка"), "{shown}");
        assert_eq!(
            project_opened_text(project, None, ProjectOpenOutcome::ChoiceRequired),
            format!(
                "проект {project} убран в другом воркспейсе: ничего не открыто, выберите project \
                 restore или project move"
            )
        );
    }
}
