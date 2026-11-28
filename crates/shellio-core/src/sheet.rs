//! Вход команды и замок открытого sheet окна (ADR-0025, «Уточнено в P1.7 (планирование)»,
//! «Замок sheet и признак открытого sheet»).
//!
//! Sheet живёт на главном потоке, а его признак и замок на набор проектов — в акторе ядра: так
//! проверка замка и принятие переноса идут в одном акторе. Замок не хранится и ревизии не даёт.

use std::collections::BTreeSet;

use crate::ids::ProjectId;
use crate::wire::Origin;

/// Маркер открытого sheet: его несёт подтверждение самого sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SheetMarker(pub(crate) u64);

/// Открытый sheet окна: маркер и проекты под замком. Пустой набор — sheet без проектов (форма).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Sheet {
    pub(crate) marker: SheetMarker,
    pub(crate) projects: BTreeSet<ProjectId>,
}

/// Вход команды: происхождение и маркер sheet, от имени которого она подана.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) origin: Origin,
    pub(crate) sheet: Option<SheetMarker>,
}

impl Entry {
    /// Управляющий сокет.
    pub(crate) const SOCKET: Self = Self {
        origin: Origin::Socket,
        sheet: None,
    };

    /// Интерфейс окна вне sheet.
    pub(crate) const INTERFACE: Self = Self {
        origin: Origin::Interface,
        sheet: None,
    };

    /// Подтверждение sheet с маркером `marker`.
    pub(crate) const fn sheet(marker: SheetMarker) -> Self {
        Self {
            origin: Origin::Interface,
            sheet: Some(marker),
        }
    }
}
