//! Сообщения транспортной границы, которые не являются командами и чтениями: ответ и событие.

use serde::{Deserialize, Serialize};

use crate::catalog::CatalogView;
use crate::causes::CausesView;
use crate::change::Change;
use crate::command::CommandValue;
use crate::model::Revision;
use crate::query::{LayoutView, PanelView, PluginsView, StatusView};
use crate::tree::TreeView;

/// Успешный ответ команды или чтения.
///
/// У команды `revision` — ревизия после её записи, у пустого изменения и чтения — текущая.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reply {
    pub revision: Revision,
    pub value: ReplyValue,
}

/// Значение ответа. Без тега: варианты различаются набором полей, лишние поля
/// отвергаются, поэтому разбор однозначен.
///
/// Кадры `query.layout` — числа с плавающей точкой, поэтому ответ сравнивается только `PartialEq`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ReplyValue {
    /// `query.tree`.
    Tree(TreeView),
    /// `query.status`.
    Status(StatusView),
    /// `query.layout`.
    Layout(Box<LayoutView>),
    /// `query.panel`.
    Panel(Box<PanelView>),
    /// `query.plugins`.
    Plugins(PluginsView),
    /// `query.catalog`.
    Catalog(Box<CatalogView>),
    /// `query.causes`.
    Causes(CausesView),
    /// Команда: идентификаторы созданных записей или `null`.
    Command(CommandValue),
}

impl From<CommandValue> for ReplyValue {
    fn from(value: CommandValue) -> Self {
        Self::Command(value)
    }
}

/// Событие: дельты одной записанной команды с её ревизией.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub revision: Revision,
    pub changes: Vec<Change>,
    /// Происхождение команды события. Нет у записей без команды: запуска и пересчёта причин.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
}

/// Происхождение команды (ADR-0007, «Уточнено в P1.7 (планирование)», «События»). В запрос не
/// входит: признак входа интерфейса ядру передаёт владелец.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    /// Интерфейс окна: меню, клавиша, палитра, sheet.
    Interface,
    /// Управляющий сокет: `shellioctl` и другие клиенты.
    Socket,
}
