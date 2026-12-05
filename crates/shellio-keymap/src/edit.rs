//! Правка `keymap.toml` редактором клавиш (ADR-0018, «Уточнено в P1.8 (планирование): редактор
//! клавиш»): план правки по таблице, построенной из тех же байтов, набор эффектов и его отпечаток,
//! применение плана к тексту с сохранением формата и постусловия на собранной таблице.
//!
//! Строки файла меняются только свои: комментарии, порядок, пробелы, неизвестные таблицы, чужие
//! и неверные строки остаются. Строки сравниваются по аккордам, а не по тексту ключа.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde_json::Value;
use toml_edit::{DocumentMut, InlineTable, Item, Table, TableLike};

use crate::chord::Chord;
use crate::defaults::PanelKeys;
use crate::editor::{Conflict, Editable, Editor, Refusal, SLOTS, Target};
use crate::keymap::{Binding, Context, DiagnosticKind, Keymap, Source};
use crate::sequence::Sequence;
use crate::toml::{ActionCheck, Op, line_at, op};

/// Сколько раз план дополняется строками `false` для вернувшихся умолчаний. Каждый проход
/// закрывает все вернувшиеся сразу, поэтому хватает двух; остальное — запас.
const ROUNDS: usize = 8;

/// Подтверждение замены конфликтующих привязок.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Replace {
    /// Без замены: конфликт — отказ с набором эффектов.
    No,
    /// Заменить всё, что конфликтует сейчас.
    Current,
    /// Заменить, если набор эффектов по файлу на момент записи имеет этот отпечаток.
    Base(String),
}

/// Изменение привязок цели.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Bind {
        target: Target,
        chords: Vec<Chord>,
        replace: Replace,
    },
    Unbind {
        target: Target,
    },
}

/// Новая привязка: контекст записи и последовательность с раскрытым лидером.
#[derive(Clone, Debug, PartialEq)]
pub struct Write {
    pub context: Context,
    pub sequence: Sequence,
}

/// Что сделает правка: цель, новая привязка и все снимаемые привязки с контекстами.
#[derive(Clone, Debug, PartialEq)]
pub struct Effects {
    pub target: Target,
    /// `None` у снятия привязок.
    pub write: Option<Write>,
    /// Действующие привязки цели, которые снимаются: в контексте записи, кроме новой, или во всех
    /// трёх контекстах при снятии. По контексту и последовательности.
    pub replaced: Vec<Binding>,
    /// Привязки, которые снимет «Заменить», в порядке редактора.
    pub conflicts: Vec<Conflict>,
}

impl Effects {
    /// Все привязки, которые после правки не действуют.
    pub fn removed(&self) -> impl Iterator<Item = &Binding> {
        self.replaced
            .iter()
            .chain(self.conflicts.iter().map(|conflict| &conflict.binding))
    }

    /// Отпечаток набора: цель с `args`, контекст и последовательность записи, снимаемые привязки.
    /// Источник привязки, версия таблицы и номера строк в него не входят: правка комментария и
    /// привязка цели в другом слоте его не меняют.
    pub fn fingerprint(&self) -> String {
        let mut text = format!("target {}\n", target_text(&self.target));
        if let Some(write) = &self.write {
            text.push_str(&format!("write {} {}\n", write.context, write.sequence));
        }
        for binding in &self.replaced {
            text.push_str(&format!("replaced {}\n", binding_text(binding)));
        }
        for conflict in &self.conflicts {
            let own = if conflict.own { " own" } else { "" };
            text.push_str(&format!(
                "conflict {}{own}\n",
                binding_text(&conflict.binding)
            ));
        }
        format!("{:016x}", fnv1a(text.as_bytes()))
    }
}

fn target_text(target: &Target) -> String {
    match &target.args {
        Some(args) => format!("{} {}", target.action, canonical(args)),
        None => target.action.clone(),
    }
}

fn binding_text(binding: &Binding) -> String {
    format!(
        "{} {} {}",
        binding.context,
        binding.sequence,
        target_text(&Target::of(binding))
    )
}

/// JSON с ключами объектов по порядку: отпечаток не зависит от порядка ключей `args`.
fn canonical(value: &Value) -> String {
    match value {
        Value::Array(items) => {
            let items: Vec<String> = items.iter().map(canonical).collect();
            format!("[{}]", items.join(","))
        }
        Value::Object(map) => {
            let mut entries: Vec<(&String, &Value)> = map.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            let entries: Vec<String> = entries
                .into_iter()
                .map(|(key, value)| format!("{}:{}", Value::from(key.as_str()), canonical(value)))
                .collect();
            format!("{{{}}}", entries.join(","))
        }
        other => other.to_string(),
    }
}

/// FNV-1a: отпечаток одинаков между запусками и версиями компилятора.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// Отказ правки. Файл и таблица при отказе прежние.
#[derive(Clone, Debug, PartialEq)]
pub enum EditError {
    /// Проверки записи или снятия.
    Refused(Refusal),
    /// Запись без замены пересекается с действующими привязками.
    Conflict(Box<Effects>),
    /// Отпечаток подтверждения не совпал с набором по файлу на момент записи: новый набор.
    Stale(Box<Effects>),
    /// Текст файла не разобран как TOML.
    Unreadable { line: Option<u32>, reason: String },
    /// Текст после правки не выполняет постусловий или устройство файла не даёт его собрать.
    Failed(String),
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(refusal) => f.write_str(&refusal.message()),
            Self::Conflict(effects) | Self::Stale(effects) => write!(
                f,
                "сочетание занято: {} привязок снимет замена",
                effects.conflicts.len()
            ),
            Self::Unreadable {
                line: Some(line),
                reason,
            } => write!(f, "keymap.toml, строка {line}: {reason}"),
            Self::Unreadable { line: None, reason } => write!(f, "keymap.toml: {reason}"),
            Self::Failed(reason) => f.write_str(reason),
        }
    }
}

impl std::error::Error for EditError {}

/// Правка, прошедшая постусловия.
#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    pub effects: Effects,
    /// Новый текст файла.
    pub text: String,
    /// Текст отличается от прежнего. Без изменений файл не пишется и не создаётся.
    pub changed: bool,
    /// Таблица по новому тексту.
    pub keymap: Keymap,
}

/// Чем становится строка контекста с такой последовательностью.
#[derive(Clone, Debug, PartialEq)]
enum Row {
    /// Удалить все строки с этой последовательностью.
    Remove,
    /// Удалить строки цели; чужие строки с той же последовательностью остаются.
    Drop,
    False,
    Bind,
}

type Plan = BTreeMap<(Context, Sequence), Row>;

/// Правка текста `file`, прочитанного прямо перед записью (`None` — файла нет). Действующая
/// таблица строится из тех же байтов: `base` даёт только версию. `panels`, `check` и `editable` —
/// те же, что у службы keymap.
pub fn edit(
    base: &Keymap,
    file: Option<&str>,
    change: &Change,
    panels: &[PanelKeys],
    check: &dyn ActionCheck,
    editable: Editable<'_>,
) -> Result<Edit, EditError> {
    let text = file.unwrap_or("");
    text.parse::<DocumentMut>()
        .map_err(|error| EditError::Unreadable {
            line: error.span().map(|span| line_at(text, span.start)),
            reason: error.message().to_owned(),
        })?;
    let current = base
        .apply(file, panels, check)
        .map_err(|error| EditError::Failed(error.to_string()))?;
    if let Some(diagnostic) = unreadable(&current) {
        return Err(EditError::Unreadable {
            line: None,
            reason: diagnostic.to_owned(),
        });
    }
    let values: ::toml::Table = ::toml::from_str(text).map_err(|error| EditError::Unreadable {
        line: None,
        reason: error.message().to_owned(),
    })?;
    let editor =
        Editor::new(&current, editable).map_err(|error| EditError::Failed(error.to_string()))?;
    let effects = effects(&editor, change)?;
    let mut plan = plan(&editor, &values, &effects);

    for _ in 0..ROUNDS {
        let next_text = if plan.is_empty() {
            text.to_owned()
        } else {
            render(text, current.leader(), &values, &effects.target, &plan)?
        };
        let next = current
            .apply(Some(&next_text), panels, check)
            .map_err(|error| EditError::Failed(error.to_string()))?;
        if let Some(reason) = unreadable(&next) {
            return Err(EditError::Failed(format!(
                "правка дала нечитаемый файл: {reason}"
            )));
        }
        if !hold_returned(&current, &next, &effects, &mut plan) {
            postconditions(&current, &next, &effects).map_err(EditError::Failed)?;
            let changed = next_text != text;
            return Ok(Edit {
                effects,
                text: next_text,
                changed,
                keymap: next,
            });
        }
    }
    Err(EditError::Failed(
        "правка не сошлась: умолчания возвращаются после каждого прохода".to_owned(),
    ))
}

fn unreadable(keymap: &Keymap) -> Option<&str> {
    keymap
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.kind == DiagnosticKind::Unreadable)
        .map(|diagnostic| diagnostic.reason.as_str())
}

/// Набор эффектов по действующей таблице и решение о замене.
fn effects(editor: &Editor<'_>, change: &Change) -> Result<Effects, EditError> {
    let bindings = editor.keymap().bindings();
    match change {
        Change::Bind {
            target,
            chords,
            replace,
        } => {
            let recording = editor.record(target, chords).map_err(EditError::Refused)?;
            let mut replaced: Vec<Binding> = bindings
                .iter()
                .filter(|binding| {
                    binding.context == recording.context
                        && target.matches(binding)
                        && binding.sequence != recording.sequence
                })
                .cloned()
                .collect();
            sort(&mut replaced);
            let effects = Effects {
                target: target.clone(),
                write: Some(Write {
                    context: recording.context,
                    sequence: recording.sequence,
                }),
                replaced,
                conflicts: recording.conflicts,
            };
            match replace {
                Replace::No if !effects.conflicts.is_empty() => {
                    Err(EditError::Conflict(Box::new(effects)))
                }
                Replace::Base(base) if *base != effects.fingerprint() => {
                    Err(EditError::Stale(Box::new(effects)))
                }
                _ => Ok(effects),
            }
        }
        Change::Unbind { target } => {
            editor.unbind(target).map_err(EditError::Refused)?;
            let mut replaced: Vec<Binding> = bindings
                .iter()
                .filter(|binding| SLOTS.contains(&binding.context) && target.matches(binding))
                .cloned()
                .collect();
            sort(&mut replaced);
            Ok(Effects {
                target: target.clone(),
                write: None,
                replaced,
                conflicts: Vec::new(),
            })
        }
    }
}

fn sort(bindings: &mut [Binding]) {
    bindings.sort_by(|a, b| (&a.context, &a.sequence).cmp(&(&b.context, &b.sequence)));
}

/// Строки контекста редактора: последовательность ключа и значение. Ключ, который не
/// разбирается последовательностью, в план не попадает и остаётся как есть.
fn rows<'v>(
    values: &'v ::toml::Table,
    context: &Context,
    leader: Chord,
) -> impl Iterator<Item = (Sequence, Option<Op>)> + 'v {
    values
        .get(&context.to_string())
        .and_then(::toml::Value::as_table)
        .into_iter()
        .flatten()
        .filter_map(move |(key, value)| {
            let sequence = Sequence::parse(key, leader).ok()?;
            Some((sequence, op(value)))
        })
}

fn binds(op: Option<&Op>, target: &Target) -> bool {
    matches!(op, Some(Op::Bind { action, args }) if *action == target.action && *args == target.args)
}

/// План по правилу «Правка файла»: строки цели удаляются, конфликты снимаются в своём
/// контексте, новая привязка пишется строкой или возвращается к умолчанию. Строки `false` для
/// умолчаний, которые иначе действовали бы, добавляет [`hold_returned`].
fn plan(editor: &Editor<'_>, values: &::toml::Table, effects: &Effects) -> Plan {
    let leader = editor.keymap().leader();
    let target = &effects.target;
    let mut plan = Plan::new();
    let contexts: Vec<Context> = match &effects.write {
        Some(write) => vec![write.context.clone()],
        None => SLOTS.to_vec(),
    };
    for context in &contexts {
        for (sequence, op) in rows(values, context, leader) {
            let keep = effects
                .write
                .as_ref()
                .is_some_and(|write| write.sequence == sequence);
            if binds(op.as_ref(), target) && !keep {
                plan.insert((context.clone(), sequence), Row::Drop);
            }
        }
    }
    for conflict in &effects.conflicts {
        let binding = &conflict.binding;
        let row = match binding.source {
            Source::File => Row::Remove,
            Source::Default => Row::False,
        };
        plan.insert((binding.context.clone(), binding.sequence.clone()), row);
    }
    if let Some(write) = &effects.write {
        let default = editor
            .defaults_of(target, &write.context)
            .any(|binding| binding.sequence == write.sequence);
        let row = if default { Row::Remove } else { Row::Bind };
        plan.insert((write.context.clone(), write.sequence.clone()), row);
    }
    plan
}

fn same(a: &Binding, b: &Binding) -> bool {
    a.context == b.context && a.sequence == b.sequence && a.action == b.action && a.args == b.args
}

fn is_write(effects: &Effects, binding: &Binding) -> bool {
    effects.write.as_ref().is_some_and(|write| {
        binding.context == write.context
            && binding.sequence == write.sequence
            && effects.target.matches(binding)
    })
}

/// Умолчание, которое после правки действует, но не должно — вернулось из-под удалённой строки
/// или осталось из снимаемых, — получает строку `false`. Есть ли новые строки плана.
fn hold_returned(current: &Keymap, next: &Keymap, effects: &Effects, plan: &mut Plan) -> bool {
    let mut more = false;
    for binding in next.bindings() {
        if !SLOTS.contains(&binding.context) || is_write(effects, binding) {
            continue;
        }
        let kept = current.bindings().iter().any(|old| same(old, binding))
            && !effects.removed().any(|removed| same(removed, binding));
        if kept || binding.source != Source::Default {
            continue;
        }
        let key = (binding.context.clone(), binding.sequence.clone());
        if plan.get(&key) != Some(&Row::False) {
            plan.insert(key, Row::False);
            more = true;
        }
    }
    more
}

/// Постусловия по правилу «Постусловия правки»: новая привязка действует с нужными `args`, каждая
/// снятая не действует, остальные привязки всех контекстов и лидер прежние.
fn postconditions(current: &Keymap, next: &Keymap, effects: &Effects) -> Result<(), String> {
    if next.leader() != current.leader() {
        return Err(format!(
            "после правки лидер «{}», а не «{}»",
            next.leader(),
            current.leader()
        ));
    }
    if let Some(write) = &effects.write
        && !next
            .bindings()
            .iter()
            .any(|binding| is_write(effects, binding))
    {
        return Err(format!(
            "после правки «{}» в {} не исполняет {}",
            write.sequence,
            write.context,
            target_text(&effects.target)
        ));
    }
    if let Some(removed) = effects
        .removed()
        .find(|removed| next.bindings().iter().any(|binding| same(binding, removed)))
    {
        return Err(format!(
            "после правки снятая привязка «{}» действует",
            binding_text(removed)
        ));
    }
    let lost = current.bindings().iter().find(|old| {
        !effects.removed().any(|removed| same(removed, old))
            && !is_write(effects, old)
            && !next.bindings().iter().any(|binding| same(binding, old))
    });
    if let Some(lost) = lost {
        return Err(format!(
            "после правки привязка «{}» не действует",
            binding_text(lost)
        ));
    }
    let extra = next.bindings().iter().find(|binding| {
        !is_write(effects, binding) && !current.bindings().iter().any(|old| same(old, binding))
    });
    if let Some(extra) = extra {
        return Err(format!(
            "после правки действует новая привязка «{}»",
            binding_text(extra)
        ));
    }
    Ok(())
}

/// Текст файла с применённым планом. Строка меняется на месте, если в контексте уже есть ключ с
/// той же последовательностью; лишние такие ключи удаляются; новые строки дописываются в конец
/// таблицы контекста, недостающая таблица — в конец файла.
fn render(
    text: &str,
    leader: Chord,
    values: &::toml::Table,
    target: &Target,
    plan: &Plan,
) -> Result<String, EditError> {
    let mut document: DocumentMut =
        text.parse()
            .map_err(|error: toml_edit::TomlError| EditError::Unreadable {
                line: error.span().map(|span| line_at(text, span.start)),
                reason: error.message().to_owned(),
            })?;
    for context in &SLOTS {
        let rows: BTreeMap<&Sequence, &Row> = plan
            .iter()
            .filter(|((row_context, _), _)| row_context == context)
            .map(|((_, sequence), row)| (sequence, row))
            .collect();
        if rows.is_empty() {
            continue;
        }
        let name = context.to_string();
        if !document.contains_key(&name) {
            if rows
                .values()
                .all(|row| matches!(row, Row::Remove | Row::Drop))
            {
                continue;
            }
            add_table(&mut document, &name);
        }
        let old = values.get(&name).and_then(::toml::Value::as_table);
        let (carry, position) = edit_table(&mut document, &name, &rows, old, leader, target)?;
        if !carry.is_empty() {
            keep_comment(&mut document, position, &carry);
        }
    }
    Ok(keep_line_endings(text, document.to_string()))
}

/// Новая таблица контекста в конце файла. Хвост документа — пробелы и комментарии после
/// последней строки — печатается после всех таблиц: он переходит в начало новой таблицы, чтобы
/// прежний текст остался её началом.
fn add_table(document: &mut DocumentMut, name: &str) {
    let mut prefix = document.trailing().as_str().unwrap_or_default().to_owned();
    if !document.to_string().trim().is_empty() {
        prefix.push('\n');
    }
    document.set_trailing("");
    let mut table = Table::new();
    table.decor_mut().set_prefix(prefix);
    document.insert(name, Item::Table(table));
}

/// Правка одной таблицы контекста. Возвращает комментарии удалённых строк, которым не нашлось
/// следующей строки таблицы, и место таблицы в документе.
fn edit_table(
    document: &mut DocumentMut,
    name: &str,
    rows: &BTreeMap<&Sequence, &Row>,
    old: Option<&::toml::Table>,
    leader: Chord,
    target: &Target,
) -> Result<(String, Option<isize>), EditError> {
    let not_table = || EditError::Failed(format!("«{name}» в keymap.toml должна быть таблицей"));
    let item = document.get_mut(name).ok_or_else(not_table)?;
    let mut position = None;
    if let Some(table) = item.as_table_mut() {
        if table.is_implicit() {
            table.set_implicit(false);
        }
        position = table.position();
    }
    let table = item.as_table_like_mut().ok_or_else(not_table)?;

    let keys: Vec<String> = table.iter().map(|(key, _)| key.to_owned()).collect();
    let mut placed: BTreeSet<&Sequence> = BTreeSet::new();
    let mut carry = String::new();
    for key in keys {
        let found = Sequence::parse(&key, leader)
            .ok()
            .and_then(|sequence| rows.get_key_value(&sequence));
        let Some((&sequence, &row)) = found else {
            prepend(table, &key, &mut carry);
            continue;
        };
        let old_op = old.and_then(|old| old.get(&key)).and_then(op);
        if *row == Row::Drop && !binds(old_op.as_ref(), target) {
            prepend(table, &key, &mut carry);
            continue;
        }
        if matches!(row, Row::Remove | Row::Drop) || placed.contains(sequence) {
            remove(table, &key, &mut carry);
            continue;
        }
        placed.insert(sequence);
        let unchanged = match old_op {
            Some(Op::Remove) => *row == Row::False,
            existing @ Some(Op::Bind { .. }) => {
                *row == Row::Bind && binds(existing.as_ref(), target)
            }
            None => false,
        };
        if !unchanged {
            let value = value(row, target)?;
            if let Some(item) = table.get_mut(&key) {
                replace(item, value);
            }
        }
        prepend(table, &key, &mut carry);
    }

    for (&sequence, &row) in rows {
        if matches!(row, Row::Remove | Row::Drop) || placed.contains(sequence) {
            continue;
        }
        let key = key(sequence)?;
        table
            .entry_format(&key)
            .or_insert(Item::Value(value(row, target)?));
        prepend(table, key.get(), &mut carry);
    }
    Ok((carry, position))
}

fn decor_prefix(table: &dyn TableLike, key: &str) -> String {
    table
        .key(key)
        .and_then(|key| key.leaf_decor().prefix())
        .and_then(|prefix| prefix.as_str())
        .unwrap_or_default()
        .to_owned()
}

/// Комментарии удалённых строк переходят в начало следующей строки.
fn prepend(table: &mut dyn TableLike, key: &str, carry: &mut String) {
    if carry.is_empty() {
        return;
    }
    let own = decor_prefix(table, key);
    if let Some(mut key) = table.key_mut(key) {
        key.leaf_decor_mut().set_prefix(format!("{carry}{own}"));
        carry.clear();
    }
}

/// Удаляет строку. Комментарий над ней остаётся: он переходит к следующей строке.
fn remove(table: &mut dyn TableLike, key: &str, carry: &mut String) {
    let prefix = decor_prefix(table, key);
    if prefix.contains('#') {
        carry.push_str(&prefix);
    }
    table.remove(key);
}

/// Комментарии удалённых последних строк таблицы — в начало следующей таблицы или в хвост
/// документа.
fn keep_comment(document: &mut DocumentMut, after: Option<isize>, carry: &str) {
    let mut tables: Vec<(isize, Vec<String>)> = Vec::new();
    collect_tables(document.as_table(), &mut Vec::new(), &mut tables);
    let next = after.and_then(|after| {
        tables
            .into_iter()
            .filter(|(position, _)| *position > after)
            .min_by_key(|(position, _)| *position)
    });
    let target = next.and_then(|(_, path)| {
        let mut table = document.as_table_mut();
        for name in &path {
            table = table.get_mut(name)?.as_table_mut()?;
        }
        Some(table)
    });
    match target {
        Some(table) => {
            let own = table
                .decor()
                .prefix()
                .and_then(|prefix| prefix.as_str())
                .unwrap_or_default()
                .to_owned();
            table.decor_mut().set_prefix(format!("{carry}{own}"));
        }
        None => {
            let trailing = document.trailing().as_str().unwrap_or_default().to_owned();
            document.set_trailing(format!("{carry}{trailing}"));
        }
    }
}

fn collect_tables(table: &Table, path: &mut Vec<String>, found: &mut Vec<(isize, Vec<String>)>) {
    for (name, item) in table.iter() {
        if let Some(inner) = item.as_table() {
            path.push(name.to_owned());
            if let Some(position) = inner.position()
                && !inner.is_implicit()
            {
                found.push((position, path.clone()));
            }
            collect_tables(inner, path, found);
            path.pop();
        }
    }
}

/// Ключ строки — нормализованная последовательность в кавычках.
fn key(sequence: &Sequence) -> Result<toml_edit::Key, EditError> {
    let text = sequence.to_string();
    let repr = format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""));
    repr.parse::<toml_edit::Key>()
        .map_err(|error| EditError::Failed(format!("ключ «{text}»: {}", error.message())))
}

fn value(row: &Row, target: &Target) -> Result<toml_edit::Value, EditError> {
    match row {
        Row::False | Row::Remove | Row::Drop => Ok(false.into()),
        Row::Bind => match &target.args {
            None => Ok(target.action.as_str().into()),
            Some(args) => {
                let mut table = InlineTable::new();
                table.insert("action", target.action.as_str().into());
                table.insert("args", to_toml(args)?);
                table.fmt();
                Ok(toml_edit::Value::InlineTable(table))
            }
        },
    }
}

fn to_toml(value: &Value) -> Result<toml_edit::Value, EditError> {
    Ok(match value {
        Value::Null => {
            return Err(EditError::Failed(
                "null в args не записывается в TOML".to_owned(),
            ));
        }
        Value::Bool(on) => (*on).into(),
        Value::Number(number) => match (number.as_i64(), number.as_f64()) {
            (Some(int), _) => int.into(),
            (None, Some(float)) => float.into(),
            (None, None) => {
                return Err(EditError::Failed(format!(
                    "число {number} в args не записывается в TOML"
                )));
            }
        },
        Value::String(text) => text.as_str().into(),
        Value::Array(items) => {
            let mut array = toml_edit::Array::new();
            for item in items {
                array.push(to_toml(item)?);
            }
            array.fmt();
            toml_edit::Value::Array(array)
        }
        Value::Object(map) => {
            let mut table = InlineTable::new();
            for (key, item) in map {
                table.insert(key, to_toml(item)?);
            }
            table.fmt();
            toml_edit::Value::InlineTable(table)
        }
    })
}

/// Новое значение на месте прежнего: пробелы вокруг и комментарий в конце строки остаются.
fn replace(item: &mut Item, value: toml_edit::Value) {
    match item.as_value_mut() {
        Some(old) => {
            let decor = old.decor().clone();
            *old = value;
            *old.decor_mut() = decor;
        }
        None => *item = Item::Value(value),
    }
}

/// Концы строк файла остаются: `toml_edit` печатает `\n`, файл с `\r\n` получает `\r\n` во всех
/// строках. Файл без перевода строки в конце остаётся без него, дописанная к нему таблица
/// начинается с новой строки.
fn keep_line_endings(text: &str, result: String) -> String {
    let mut result = result.replace("\r\n", "\n");
    let original = text.replace("\r\n", "\n");
    if !original.is_empty() && !original.ends_with('\n') {
        if let Some(tail) = result.strip_prefix(&original)
            && !tail.is_empty()
            && !tail.starts_with('\n')
        {
            result = format!("{original}\n{tail}");
        }
        while result.ends_with('\n') {
            result.pop();
        }
    }
    if text.contains("\r\n") {
        result = result.replace('\n', "\r\n");
    }
    result
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::defaults::KeyDefault;
    use crate::toml::ActionError;

    fn panels() -> Vec<PanelKeys> {
        vec![PanelKeys {
            plugin: "demo-list".to_owned(),
            list_keys: true,
            defaults: vec![KeyDefault {
                sequence: "o".to_owned(),
                action: "demo-list.details".to_owned(),
            }],
        }]
    }

    fn accept(_: &Context, action: &str, _: Option<&Value>) -> Result<(), ActionError> {
        if action == "unknown.action" {
            Err(ActionError::Unknown)
        } else {
            Ok(())
        }
    }

    fn editable(action: &str, args: Option<&Value>) -> bool {
        match action {
            "tab.select" | "workspace.focus.index" => false,
            "layout.split" => {
                args == Some(&json!({"axis": "row"})) || args == Some(&json!({"axis": "stack"}))
            }
            _ => !action.starts_with("demo-list.") && args.is_none(),
        }
    }

    fn base() -> Keymap {
        Keymap::defaults(&panels()).unwrap()
    }

    fn table(file: Option<&str>) -> Keymap {
        base().apply(file, &panels(), &accept).unwrap()
    }

    fn chords(text: &str, leader: &str) -> Vec<Chord> {
        Sequence::parse(text, Chord::parse(leader).unwrap())
            .unwrap()
            .chords()
            .to_vec()
    }

    fn target(action: &str) -> Target {
        Target::new(action, None)
    }

    fn bind(target: Target, text: &str, replace: Replace) -> Change {
        Change::Bind {
            target,
            chords: chords(text, "Space"),
            replace,
        }
    }

    fn run(file: Option<&str>, change: &Change) -> Result<Edit, EditError> {
        edit(&base(), file, change, &panels(), &accept, &editable)
    }

    fn text(file: Option<&str>, change: &Change) -> String {
        let edit = run(file, change).unwrap();
        assert!(edit.changed);
        edit.text
    }

    /// Привязки действия в таблице строками «контекст последовательность».
    fn keys(keymap: &Keymap, action: &str) -> Vec<String> {
        keymap
            .bindings()
            .iter()
            .filter(|binding| binding.action == action)
            .map(|binding| format!("{} {}", binding.context, binding.sequence))
            .collect()
    }

    fn lookup<'a>(keymap: &'a Keymap, context: Context, text: &str) -> Option<&'a str> {
        keymap
            .bindings()
            .iter()
            .find(|binding| {
                binding.context == context
                    && binding.sequence.chords() == chords(text, "Space").as_slice()
            })
            .map(|binding| binding.action.as_str())
    }

    #[test]
    fn bind_writes_the_line_and_removes_the_defaults_of_the_slot() {
        let change = bind(target("palette.open"), "Cmd-e", Replace::No);
        let edit = run(None, &change).unwrap();
        assert_eq!(
            edit.text,
            "[global]\n\"Cmd-e\" = \"palette.open\"\n\"Cmd-k\" = false\n"
        );
        assert_eq!(
            keys(&edit.keymap, "palette.open"),
            ["navigation Space Space", "global Cmd-e"]
        );
        let effects = &edit.effects;
        assert_eq!(effects.write.as_ref().unwrap().context, Context::Global);
        assert_eq!(effects.replaced.len(), 1);
        assert!(effects.conflicts.is_empty());
        assert_eq!(text(Some(""), &change), edit.text);
    }

    #[test]
    fn replace_removes_every_listed_binding_in_its_context() {
        let zoom = target("layout.zoom");
        let refused = run(None, &bind(zoom.clone(), "Ctrl-w h", Replace::No)).unwrap_err();
        let EditError::Conflict(effects) = refused else {
            panic!("{refused:?}");
        };
        assert_eq!(effects.conflicts.len(), 1);
        assert_eq!(effects.conflicts[0].binding.action, "panel.focus.left");

        let edit = run(None, &bind(zoom, "Ctrl-w h", Replace::Current)).unwrap();
        assert_eq!(
            edit.text,
            "[navigation]\n\"Ctrl-w h\" = \"layout.zoom\"\n\"Ctrl-w z\" = false\n"
        );
        assert_eq!(keys(&edit.keymap, "layout.zoom"), ["navigation Ctrl-w h"]);
        assert_eq!(keys(&edit.keymap, "panel.focus.left"), ["navigation h"]);
    }

    #[test]
    fn replace_in_a_neighbour_context_removes_a_file_line_and_holds_a_default() {
        let file = "[global]\n\"Cmd-g\" = \"layout.only\"\n";
        let change = bind(target("layout.zoom"), "Cmd-g x", Replace::Current);
        let edit = run(Some(file), &change).unwrap();
        assert_eq!(edit.text, "[global]\n\"Cmd-g x\" = \"layout.zoom\"\n");
        assert!(keys(&edit.keymap, "layout.only").contains(&"navigation Ctrl-w o".to_owned()));
        assert_eq!(
            keys(&edit.keymap, "layout.zoom"),
            ["navigation Ctrl-w z", "global Cmd-g x"]
        );

        // Своя привязка-препятствие в `navigation` снимается вместе с чужими.
        let file = "[navigation]\n\"Cmd-g\" = \"palette.open\"\n";
        let change = bind(target("palette.open"), "Cmd-g x", Replace::No);
        let EditError::Conflict(effects) = run(Some(file), &change).unwrap_err() else {
            panic!("ожидался конфликт");
        };
        assert!(effects.conflicts.iter().all(|conflict| conflict.own));
        let change = bind(target("palette.open"), "Cmd-g x", Replace::Current);
        let edit = run(Some(file), &change).unwrap();
        assert_eq!(
            edit.text,
            "[navigation]\n\n[global]\n\"Cmd-g x\" = \"palette.open\"\n\"Cmd-k\" = false\n"
        );
    }

    #[test]
    fn unbind_removes_lines_and_holds_defaults_in_every_slot() {
        let file = "[global]\n\"Cmd-e\" = \"palette.open\"\n";
        let edit = run(
            Some(file),
            &Change::Unbind {
                target: target("palette.open"),
            },
        )
        .unwrap();
        assert_eq!(
            edit.text,
            "[global]\n\"Cmd-k\" = false\n\n[navigation]\n\"Space Space\" = false\n"
        );
        assert!(keys(&edit.keymap, "palette.open").is_empty());
        assert_eq!(edit.effects.replaced.len(), 3);
        assert_eq!(edit.effects.write, None);
    }

    #[test]
    fn unbind_leaves_a_default_hidden_under_a_foreign_line() {
        let file = "[global]\n\"Cmd-k\" = \"history.forward\"\n";
        let edit = run(
            Some(file),
            &Change::Unbind {
                target: target("palette.open"),
            },
        )
        .unwrap();
        assert_eq!(
            edit.text,
            "[global]\n\"Cmd-k\" = \"history.forward\"\n\n[navigation]\n\"Space Space\" = false\n"
        );
        assert_eq!(
            lookup(&edit.keymap, Context::Global, "Cmd-k"),
            Some("history.forward")
        );
        assert_eq!(
            lookup(&edit.keymap, Context::Navigation, "Space Space"),
            None
        );
    }

    #[test]
    fn exit_chord_cannot_be_unbound() {
        let change = Change::Unbind {
            target: target(crate::editor::EXIT_ACTION),
        };
        assert_eq!(
            run(None, &change),
            Err(EditError::Refused(Refusal::ExitUnbind))
        );
        let change = bind(target("palette.open"), "Cmd-Tab", Replace::Current);
        assert!(matches!(
            run(None, &change),
            Err(EditError::Refused(Refusal::System(_)))
        ));
    }

    #[test]
    fn writing_the_default_back_removes_the_lines_and_the_false() {
        let file = "# мои клавиши\n[global]\n\"Cmd-k\" = false\n\"Cmd-e\" = \"palette.open\"\n";
        let edit = run(
            Some(file),
            &bind(target("palette.open"), "Cmd-k", Replace::No),
        )
        .unwrap();
        assert_eq!(edit.text, "# мои клавиши\n[global]\n");
        assert_eq!(edit.keymap.bindings(), table(None).bindings());
        assert!(
            edit.effects
                .replaced
                .iter()
                .all(|binding| binding.sequence.to_string() == "Cmd-e")
        );
    }

    #[test]
    fn writing_the_binding_that_already_acts_changes_nothing() {
        let exit = bind(target(crate::editor::EXIT_ACTION), "Ctrl-\\", Replace::No);
        let edit = run(None, &exit).unwrap();
        assert!(!edit.changed);
        assert_eq!(edit.text, "");
        assert!(edit.effects.conflicts.is_empty());

        let file = "[navigation]\n# зум\n\"<leader>zj\" = \"layout.zoom\"\n\"Ctrl-w z\" = false\n";
        let edit = run(
            Some(file),
            &bind(target("layout.zoom"), "Space z j", Replace::No),
        )
        .unwrap();
        assert!(!edit.changed);
        assert_eq!(edit.text, file);
    }

    #[test]
    fn leader_lines_are_matched_by_chords() {
        let file = "leader = \"Ctrl-a\"\n\n[navigation]\n# зум\n\"<leader>q\" = \"layout.zoom\"\n";
        let before = table(Some(file));
        assert_eq!(before.leader(), Chord::parse("Ctrl-a").unwrap());
        assert!(
            before.diagnostics().is_empty(),
            "{:?}",
            before.diagnostics()
        );
        assert_eq!(
            keys(&before, "layout.zoom"),
            ["navigation Ctrl-w z", "navigation Ctrl-a q"]
        );
        let change = Change::Bind {
            target: target("layout.zoom"),
            chords: chords("<leader>y", "Ctrl-a"),
            replace: Replace::No,
        };
        let edit = run(Some(file), &change).unwrap();
        assert_eq!(
            edit.text,
            "leader = \"Ctrl-a\"\n\n[navigation]\n# зум\n\"Ctrl-a y\" = \"layout.zoom\"\n\"Ctrl-w z\" = false\n"
        );
        assert_eq!(keys(&edit.keymap, "layout.zoom"), ["navigation Ctrl-a y"]);
        assert!(edit.keymap.diagnostics().is_empty());
    }

    #[test]
    fn binding_with_args_is_an_inline_table() {
        let row = Target::new("layout.split", Some(json!({"axis": "row"})));
        let edit = run(None, &bind(row.clone(), "Cmd-e", Replace::No)).unwrap();
        assert_eq!(
            edit.text,
            "[global]\n\"Cmd-e\" = { action = \"layout.split\", args = { axis = \"row\" } }\n"
        );
        let found = edit
            .keymap
            .bindings()
            .iter()
            .filter(|binding| row.matches(binding))
            .map(|binding| format!("{} {}", binding.context, binding.sequence))
            .collect::<Vec<_>>();
        assert_eq!(found, ["navigation Ctrl-w v", "global Cmd-e"]);
        // Вторая ось осталась на своей клавише.
        assert_eq!(
            lookup(&edit.keymap, Context::Navigation, "Ctrl-w s"),
            Some("layout.split")
        );
        // Повторная запись той же цели в другой контекст заменяет строку `{ action, args }`.
        let edit = run(Some(&edit.text), &bind(row, "Space x", Replace::No)).unwrap();
        assert_eq!(
            edit.text,
            "[global]\n\"Cmd-e\" = { action = \"layout.split\", args = { axis = \"row\" } }\n\n\
             [navigation]\n\"Ctrl-w v\" = false\n\"Space x\" = { action = \"layout.split\", args = { axis = \"row\" } }\n"
        );
    }

    #[test]
    fn comments_order_foreign_and_bad_lines_stay() {
        let file = "\
# keymap shellio
leader = \"Space\"

[global]
# палитра
\"Cmd-e\" = \"palette.open\" # своя
\"Cmd-y\" = \"history.forward\"

# навигация
[navigation]
\"Ctrl-w hh\" = \"layout.zoom\"
\"g q\" = 5
\"x\" = \"unknown.action\"
\"<leader>zj\" = \"layout.only\"

[panel.demo-list]
\"p\" = \"demo-list.details\"
# конец
";
        let before = table(Some(file));
        let bad: Vec<_> = before
            .diagnostics()
            .iter()
            .map(|d| (d.line, d.kind))
            .collect();
        assert_eq!(bad.len(), 3, "{:?}", before.diagnostics());

        let edit = run(
            Some(file),
            &bind(target("palette.open"), "Cmd-u", Replace::No),
        )
        .unwrap();
        assert_eq!(
            edit.text,
            "\
# keymap shellio
leader = \"Space\"

[global]
# палитра
\"Cmd-y\" = \"history.forward\"
\"Cmd-u\" = \"palette.open\"
\"Cmd-k\" = false

# навигация
[navigation]
\"Ctrl-w hh\" = \"layout.zoom\"
\"g q\" = 5
\"x\" = \"unknown.action\"
\"<leader>zj\" = \"layout.only\"

[panel.demo-list]
\"p\" = \"demo-list.details\"
# конец
"
        );
        let after: Vec<_> = edit
            .keymap
            .diagnostics()
            .iter()
            .map(|d| (d.line, d.kind))
            .collect();
        assert_eq!(after.len(), 3);
        assert_eq!(
            edit.keymap
                .diagnostics()
                .iter()
                .map(|d| &d.reason)
                .collect::<Vec<_>>(),
            before
                .diagnostics()
                .iter()
                .map(|d| &d.reason)
                .collect::<Vec<_>>()
        );

        // Снятие той же цели: последняя строка таблицы уходит, её комментарий — к дописанной
        // строке.
        let file = "[global]\n\"Cmd-y\" = \"history.forward\"\n# своя\n\"Cmd-e\" = \"palette.open\"\n\n# навигация\n[navigation]\n\"Space Space\" = false\n";
        let edit = run(
            Some(file),
            &Change::Unbind {
                target: target("palette.open"),
            },
        )
        .unwrap();
        assert_eq!(
            edit.text,
            "[global]\n\"Cmd-y\" = \"history.forward\"\n# своя\n\"Cmd-k\" = false\n\n# навигация\n[navigation]\n\"Space Space\" = false\n"
        );
    }

    #[test]
    fn a_comment_of_the_last_removed_line_moves_to_the_next_table_or_the_end() {
        let file = "[navigation]\n\"Ctrl-w z\" = false\n# своя\n\"Ctrl-w x\" = \"layout.zoom\"\n\n[panel.demo-list]\n\"p\" = \"demo-list.details\"\n";
        let edit = run(
            Some(file),
            &bind(target("layout.zoom"), "Ctrl-w z", Replace::No),
        )
        .unwrap();
        assert_eq!(
            edit.text,
            "[navigation]\n# своя\n\n[panel.demo-list]\n\"p\" = \"demo-list.details\"\n"
        );
        let file = "[navigation]\n\"Ctrl-w z\" = false\n# своя\n\"Ctrl-w x\" = \"layout.zoom\"\n";
        let edit = run(
            Some(file),
            &bind(target("layout.zoom"), "Ctrl-w z", Replace::No),
        )
        .unwrap();
        assert_eq!(edit.text, "[navigation]\n# своя\n");
    }

    #[test]
    fn hidden_default_does_not_come_back_after_its_line_is_replaced() {
        let file = "[navigation]\n\"Ctrl-w h\" = \"layout.only\" # моё\n";
        let change = bind(target("hints.open"), "Ctrl-w", Replace::Current);
        let edit = run(Some(file), &change).unwrap();
        let lines: Vec<&str> = edit.text.lines().collect();
        assert_eq!(lines[0], "[navigation]");
        assert_eq!(lines[1], "\"Ctrl-w h\" = false # моё");
        assert!(lines.contains(&"\"Ctrl-w\" = \"hints.open\""));
        assert!(lines.contains(&"\"f\" = false"));
        assert!(lines.contains(&"\"Ctrl-w v\" = false"));
        assert_eq!(keys(&edit.keymap, "hints.open"), ["navigation Ctrl-w"]);
        assert_eq!(keys(&edit.keymap, "panel.focus.left"), ["navigation h"]);
        assert!(keys(&edit.keymap, "layout.only").is_empty());
        assert!(
            !edit
                .keymap
                .bindings()
                .iter()
                .any(|b| b.context == Context::Navigation
                    && b.sequence.chords().len() == 2
                    && b.sequence.chords()[0] == Chord::parse("Ctrl-w").unwrap())
        );
    }

    /// ⚠️ Строка цели скрывала умолчание другой цели: после её удаления умолчание получает
    /// `false`, иначе остальные привязки не остались бы прежними.
    #[test]
    fn default_under_the_target_line_is_held_when_the_line_goes() {
        let file = "[navigation]\n\"f\" = \"palette.open\"\n";
        let edit = run(
            Some(file),
            &bind(target("palette.open"), "Ctrl-e", Replace::No),
        )
        .unwrap();
        assert_eq!(
            edit.text,
            "[navigation]\n\"f\" = false\n\"Ctrl-e\" = \"palette.open\"\n\"Space Space\" = false\n"
        );
        assert!(keys(&edit.keymap, "hints.open").is_empty());
        assert_eq!(
            keys(&edit.keymap, "palette.open"),
            ["global Cmd-k", "navigation Ctrl-e"]
        );
    }

    /// ⚠️ Неверная строка с той же последовательностью, что и новая привязка, не действует и
    /// отключила бы новую строку: запись встаёт на её место.
    #[test]
    fn a_bad_line_on_the_written_sequence_gives_way() {
        let file = "[navigation]\n\"Space q\" = \"unknown.action\" # старое\n\"<leader>q\" = 5\n";
        let edit = run(
            Some(file),
            &bind(target("layout.zoom"), "Space q", Replace::No),
        )
        .unwrap();
        assert_eq!(
            edit.text,
            "[navigation]\n\"Space q\" = \"layout.zoom\" # старое\n\"Ctrl-w z\" = false\n"
        );
        assert!(edit.keymap.diagnostics().is_empty());
    }

    #[test]
    fn exit_chord_is_written_to_input_and_the_shared_chord_stays_in_navigation() {
        let edit = run(
            None,
            &bind(target(crate::editor::EXIT_ACTION), "Ctrl-y", Replace::No),
        )
        .unwrap();
        assert_eq!(
            edit.text,
            "[input]\n\"Ctrl-y\" = \"mode.navigation\"\n\"Ctrl-\\\\\" = false\n"
        );
        assert_eq!(keys(&edit.keymap, "mode.navigation"), ["input Ctrl-y"]);
        assert_eq!(keys(&edit.keymap, "mode.toggle"), ["navigation Ctrl-\\"]);
        assert_eq!(table(Some(&edit.text)).bindings(), edit.keymap.bindings());
    }

    #[test]
    fn writing_one_of_two_defaults_of_a_slot_holds_the_other() {
        let edit = run(None, &bind(target("mode.input"), "i", Replace::No)).unwrap();
        assert_eq!(edit.text, "[navigation]\n\"Enter\" = false\n");
        assert_eq!(keys(&edit.keymap, "mode.input"), ["navigation i"]);
    }

    #[test]
    fn unreadable_text_is_refused() {
        let change = bind(target("palette.open"), "Cmd-e", Replace::No);
        let refused = run(Some("[global\n\"Cmd-e\" = 1\n"), &change).unwrap_err();
        assert!(
            matches!(refused, EditError::Unreadable { line: Some(1), .. }),
            "{refused:?}"
        );
        let refused = run(Some("[global]\n\"Cmd-e\" = 1\n\"Cmd-e\" = 2\n"), &change).unwrap_err();
        assert!(
            matches!(refused, EditError::Unreadable { .. }),
            "{refused:?}"
        );
        let refused = run(Some("global = 5\n"), &change).unwrap_err();
        assert!(matches!(refused, EditError::Failed(_)), "{refused:?}");
    }

    #[test]
    fn postconditions_refuse_a_text_that_wakes_a_disabled_line() {
        // Две строки одной последовательности отключают друг друга: удаление строки цели
        // включило бы чужую.
        let file = "[navigation]\n\"<leader>q\" = \"layout.zoom\"\n\"Space q\" = \"layout.only\"\n";
        let refused = run(
            Some(file),
            &Change::Unbind {
                target: target("layout.zoom"),
            },
        )
        .unwrap_err();
        let EditError::Failed(reason) = refused else {
            panic!("{refused:?}");
        };
        assert!(reason.contains("Space q"), "{reason}");
    }

    #[test]
    fn line_endings_and_a_missing_final_newline_stay() {
        let file = "[global]\r\n\"Cmd-y\" = \"history.forward\"";
        let edit = run(
            Some(file),
            &bind(target("palette.open"), "Cmd-e", Replace::No),
        )
        .unwrap();
        assert_eq!(
            edit.text,
            "[global]\r\n\"Cmd-y\" = \"history.forward\"\r\n\"Cmd-e\" = \"palette.open\"\r\n\"Cmd-k\" = false"
        );
    }

    /// Отпечаток набора по файлу, каждая строка которого действует.
    fn fingerprint(file: &str, change: &Change) -> String {
        let keymap = table(Some(file));
        assert!(
            keymap.diagnostics().is_empty(),
            "{:?}",
            keymap.diagnostics()
        );
        match run(Some(file), change) {
            Ok(edit) => edit.effects.fingerprint(),
            Err(EditError::Conflict(effects) | EditError::Stale(effects)) => effects.fingerprint(),
            Err(error) => panic!("{error:?}"),
        }
    }

    #[test]
    fn fingerprint_follows_the_effects_only() {
        let zoom = target("layout.zoom");
        let explicit = bind(zoom.clone(), "Ctrl-w h", Replace::No);
        let base = "[navigation]\n\"Ctrl-w x\" = \"layout.zoom\"\n";
        let first = fingerprint(base, &explicit);
        assert_eq!(first.len(), 16);

        // Комментарий, привязка цели в другом слоте, смена лидера при явной последовательности.
        let comment = "# зум\n[navigation]\n\"Ctrl-w x\" = \"layout.zoom\" # мой\n";
        assert_eq!(fingerprint(comment, &explicit), first);
        let other_slot =
            "[global]\n\"Cmd-u\" = \"layout.zoom\"\n[navigation]\n\"Ctrl-w x\" = \"layout.zoom\"\n";
        assert_eq!(fingerprint(other_slot, &explicit), first);
        let leader = "leader = \"Ctrl-a\"\n[navigation]\n\"Ctrl-w x\" = \"layout.zoom\"\n";
        assert_eq!(
            table(Some(leader)).leader(),
            Chord::parse("Ctrl-a").unwrap()
        );
        assert_eq!(fingerprint(leader, &explicit), first);

        // Привязка цели в заменяемом слоте, новая чужая привязка в конфликте, смена лидера при
        // последовательности через `<leader>`.
        let same_slot =
            "[navigation]\n\"Ctrl-w x\" = \"layout.zoom\"\n\"Ctrl-w y\" = \"layout.zoom\"\n";
        assert_ne!(fingerprint(same_slot, &explicit), first);
        let foreign = "[global]\n\"Ctrl-w\" = \"layout.only\"\n[navigation]\n\"Ctrl-w x\" = \"layout.zoom\"\n";
        assert_ne!(fingerprint(foreign, &explicit), first);
        let by_leader = |leader: &str| Change::Bind {
            target: zoom.clone(),
            chords: chords("<leader>zz", leader),
            replace: Replace::No,
        };
        assert_ne!(
            fingerprint(base, &by_leader("Space")),
            fingerprint(leader, &by_leader("Ctrl-a"))
        );

        // Порядок ключей `args` отпечаток не меняет.
        let a = Effects {
            target: Target::new("x", Some(json!({"a": 1, "b": [true, "c"]}))),
            write: None,
            replaced: Vec::new(),
            conflicts: Vec::new(),
        };
        let b = Effects {
            target: Target::new("x", Some(json!({"b": [true, "c"], "a": 1}))),
            ..a.clone()
        };
        assert_eq!(a.fingerprint(), b.fingerprint());
    }

    #[test]
    fn confirmation_writes_only_with_the_same_fingerprint() {
        let zoom = target("layout.zoom");
        let file = "[navigation]\n\"Ctrl-w x\" = \"layout.zoom\"\n";
        let base = fingerprint(file, &bind(zoom.clone(), "Ctrl-w h", Replace::No));
        let confirm = bind(zoom.clone(), "Ctrl-w h", Replace::Base(base.clone()));

        let commented = format!("# правка руками\n{file}");
        assert!(run(Some(&commented), &confirm).is_ok());

        let moved = format!("{file}\"Ctrl-w l\" = \"layout.zoom\"\n");
        let EditError::Stale(effects) = run(Some(&moved), &confirm).unwrap_err() else {
            panic!("ожидался новый набор");
        };
        assert_ne!(effects.fingerprint(), base);
        let again = bind(zoom, "Ctrl-w h", Replace::Base(effects.fingerprint()));
        assert!(run(Some(&moved), &again).is_ok());
    }
}
