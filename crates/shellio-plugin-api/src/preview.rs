//! Состав массовой команды с `preview` (ADR-0025): хост переводит в эти типы ответ ядра на
//! намерение вида, как страницу каталога. Id идут строкой проводной формы.

use crate::CauseView;

/// Почему участник набора не проходит.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MemberState {
    /// Проекта нет: забыт, не существовал или его воркспейс удалён.
    Missing,
    /// Уже в целевом состоянии.
    Unchanged,
    /// Имя возвращаемого проекта занято.
    NameTaken,
    /// Забыть можно только убранный проект.
    NotRemoved,
}

/// Участник набора, который не проходит.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    pub project: String,
    pub state: MemberState,
}

/// Проект с препятствиями «Забыть».
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blocked {
    pub project: String,
    pub causes: Vec<CauseView>,
}

/// Состав `preview`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Composition {
    /// «Убрать» и «Вернуть»: пройдут `ready`, не пройдут `refused`.
    Set {
        ready: Vec<String>,
        refused: Vec<Refused>,
    },
    /// «Забыть»: свободные, занятые с препятствиями и не проходящие.
    Forget {
        free: Vec<String>,
        blocked: Vec<Blocked>,
        refused: Vec<Refused>,
    },
    /// «Перенести»: проекты набора, препятствия и проекты с именем, занятым в цели.
    Move {
        moving: Vec<String>,
        obstacles: Vec<CauseView>,
        conflicts: Vec<String>,
    },
}
