//! Sheet переноса (`S.projMove` прототипа, `prototype/js/core/projects.js`; ADR-0025, «Уточнено в
//! P1.7 (планирование): навигатор», «Sheet переноса»). Модель без интерфейса: цель, состав,
//! препятствия из `project.move {preview: true}` и шаги, которые исполняет окно.
//!
//! Замок в акторе держит весь набор, пока sheet открыт: открытие и «Перенести вместе» ставят его
//! на набор ([`Effect::Lock`] заменяет прежний замок новым маркером), каждый исход снимает
//! ([`Effect::Close`]). Подтверждение идёт с маркером sheet и входом интерфейса: ядро пересчитывает
//! препятствия, а окно уходит за текущим проектом. Новые препятствия и занятое имя возвращают sheet
//! с новым списком.

use std::collections::BTreeSet;

use shellio_core::{
    Cause, CauseKind, Command, CommandValue, CoreError, CoreHandle, ErrorCode, ProjectId,
    SheetMarker, State, WorkspaceId,
};

use crate::notifications::projects_word;

/// Подзаголовок sheet.
pub const SUB: &str = "Запущенные процессы продолжат работу и не перезапустятся.";
/// Примечание, пока список препятствий не пуст.
pub const NOTE: &str = "Перенос станет доступен, когда список будет пуст";
/// Ширина плашки (`width: 520`).
pub const WIDTH: f64 = 520.0;
/// Начало id строки цели: `target.<воркспейс>`.
pub const TARGET_ROW: &str = "target.";
/// Начало id строки «Вместе с ним»: `peer.<проект>`.
pub const PEER_ROW: &str = "peer.";

/// Отказ открыть sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Набор пуст, проекта нет или его воркспейс удалён.
    Gone,
    /// Проекты набора из разных воркспейсов.
    Mixed,
    /// Других живых воркспейсов нет (`Перенести некуда`).
    Nowhere,
}

impl Refused {
    /// Сообщение строки статуса.
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Refused::Gone => "Проекта больше нет",
            Refused::Mixed => "Проекты из разных воркспейсов переносятся по отдельности",
            Refused::Nowhere => "Перенести некуда: создайте второй воркспейс",
        }
    }
}

/// Шаг, который исполняет окно, по порядку.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// Поставить замок на набор вместо прежнего ([`MoveLock::lock`]).
    Lock(Vec<ProjectId>),
    /// Подать `preview` набора с маркером sheet.
    Preview(Command),
    /// Подать перенос с маркером sheet: вход интерфейса.
    Execute(Command),
    /// Закрыть sheet и снять замок ([`MoveLock::release`]).
    Close,
    /// Сообщение строки статуса.
    Say(String),
}

/// Препятствие переноса из `preview` и связанный проект, который снимает его, если перенести их
/// вместе.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Obstacle {
    pub cause: Cause,
    /// «Вместе с …»: проект того же воркспейса вне набора на другом конце поручения.
    pub peer: Option<ProjectId>,
}

/// Последний состав `preview`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    pub obstacles: Vec<Obstacle>,
    /// Участники, чьё имя занято в цели.
    pub conflicts: Vec<ProjectId>,
}

impl Preview {
    /// Подтверждать можно: ни препятствий, ни занятых имён.
    #[must_use]
    pub fn clear(&self) -> bool {
        self.obstacles.is_empty() && self.conflicts.is_empty()
    }
}

/// Шаг sheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Ждёт состав `preview`.
    Preview,
    /// Показан состав.
    Shown(Preview),
    /// Ждёт исхода переноса.
    Confirm,
}

/// Состав не того шага или не тот ответ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unexpected;

/// Строка цели «В воркспейс».
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetRow {
    pub workspace: WorkspaceId,
    pub title: String,
    /// Число неубранных проектов: «4 проекта».
    pub count: String,
    pub on: bool,
}

/// Строка проекта или препятствия.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub sub: Option<String>,
    /// «Вместе с …» препятствия.
    pub peer: Option<(ProjectId, String)>,
}

/// Что показывает sheet: тексты и строки без вида.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Face {
    pub title: String,
    pub sub: &'static str,
    /// «В воркспейс».
    pub targets: Vec<TargetRow>,
    /// «Вместе с ним»: проекты, добавленные «Перенести вместе».
    pub peers: Vec<Row>,
    /// «Сначала разберите» со счётчиком: препятствия, затем занятые имена.
    pub obstacles: Vec<Row>,
    pub note: Option<&'static str>,
    /// «Перенести» доступно.
    pub ready: bool,
}

/// Открытый sheet переноса.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveSheet {
    source: WorkspaceId,
    projects: Vec<ProjectId>,
    peers: Vec<ProjectId>,
    target: WorkspaceId,
    stage: Stage,
}

impl MoveSheet {
    /// Sheet переноса `projects` по зеркалу `state` в воркспейс `target` или в первый другой
    /// живой воркспейс по порядку. Шаги: замок на набор, затем `preview`.
    pub fn start(
        state: &State,
        projects: &[ProjectId],
        target: Option<WorkspaceId>,
    ) -> Result<(Self, Vec<Effect>), Refused> {
        let mut seen = BTreeSet::new();
        let projects: Vec<ProjectId> = projects
            .iter()
            .copied()
            .filter(|project| seen.insert(*project))
            .collect();
        let mut source = None;
        for project in &projects {
            let workspace = state
                .projects
                .get(project)
                .map(|record| record.workspace)
                .filter(|workspace| state.live_workspace(*workspace).is_some())
                .ok_or(Refused::Gone)?;
            if *source.get_or_insert(workspace) != workspace {
                return Err(Refused::Mixed);
            }
        }
        let source = source.ok_or(Refused::Gone)?;
        let targets = targets(state, source);
        let target = match target {
            Some(target) if targets.contains(&target) => target,
            Some(_) => return Err(Refused::Gone),
            None => *targets.first().ok_or(Refused::Nowhere)?,
        };
        let sheet = Self {
            source,
            projects,
            peers: Vec::new(),
            target,
            stage: Stage::Preview,
        };
        let effects = vec![Effect::Lock(sheet.group()), sheet.preview()];
        Ok((sheet, effects))
    }

    /// Набор: начальные проекты, затем добавленные «Перенести вместе».
    #[must_use]
    pub fn group(&self) -> Vec<ProjectId> {
        self.projects.iter().chain(&self.peers).copied().collect()
    }

    #[must_use]
    pub const fn source(&self) -> WorkspaceId {
        self.source
    }

    #[must_use]
    pub const fn target(&self) -> WorkspaceId {
        self.target
    }

    #[must_use]
    pub const fn stage(&self) -> &Stage {
        &self.stage
    }

    fn command(&self, preview: bool) -> Command {
        Command::ProjectMove {
            projects: self.group(),
            workspace: self.target,
            preview,
        }
    }

    fn preview(&self) -> Effect {
        Effect::Preview(self.command(true))
    }

    /// Выбрана другая цель: занятые имена зависят от неё, состав спрашивается заново. Только при
    /// показанном составе: пока команда sheet ждёт ответа, вторая не подаётся.
    pub fn choose(&mut self, state: &State, target: WorkspaceId) -> Vec<Effect> {
        if !matches!(self.stage, Stage::Shown(_))
            || target == self.target
            || !targets(state, self.source).contains(&target)
        {
            return Vec::new();
        }
        self.target = target;
        self.stage = Stage::Preview;
        vec![self.preview()]
    }

    /// «Перенести вместе» с `peer`: он есть у показанного препятствия. Замок расширяется на новый
    /// набор, состав спрашивается заново.
    pub fn together(&mut self, peer: ProjectId) -> Vec<Effect> {
        let Stage::Shown(preview) = &self.stage else {
            return Vec::new();
        };
        if !preview
            .obstacles
            .iter()
            .any(|obstacle| obstacle.peer == Some(peer))
        {
            return Vec::new();
        }
        self.peers.push(peer);
        self.stage = Stage::Preview;
        vec![Effect::Lock(self.group()), self.preview()]
    }

    /// Ответ `preview` по зеркалу `state`: sheet показывает состав.
    pub fn previewed(&mut self, state: &State, value: &CommandValue) -> Result<(), Unexpected> {
        let CommandValue::MovePreview {
            obstacles,
            conflicts,
            ..
        } = value
        else {
            return Err(Unexpected);
        };
        if self.stage != Stage::Preview {
            return Err(Unexpected);
        }
        let group: BTreeSet<ProjectId> = self.group().into_iter().collect();
        let obstacles = obstacles
            .iter()
            .map(|cause| Obstacle {
                peer: peer(state, self.source, &group, cause),
                cause: cause.clone(),
            })
            .collect();
        self.stage = Stage::Shown(Preview {
            obstacles,
            conflicts: conflicts.clone(),
        });
        Ok(())
    }

    /// Причины в ядре сменились: показанный состав спрашивается заново (препятствия считаются при
    /// каждом показе). На других шагах ответ ещё впереди.
    pub fn refresh(&mut self) -> Vec<Effect> {
        if !matches!(self.stage, Stage::Shown(_)) {
            return Vec::new();
        }
        self.stage = Stage::Preview;
        vec![self.preview()]
    }

    /// Нажатие строки `row` тела: строка цели выбирает воркспейс, «Вместе с …» строки
    /// препятствия — «Перенести вместе» с его связанным проектом. Остальное ничего не делает.
    pub fn press(&mut self, state: &State, row: &str) -> Vec<Effect> {
        if let Some(target) = row.strip_prefix(TARGET_ROW) {
            return match target.parse() {
                Ok(target) => self.choose(state, target),
                Err(_) => Vec::new(),
            };
        }
        let Stage::Shown(preview) = &self.stage else {
            return Vec::new();
        };
        let peer = preview
            .obstacles
            .iter()
            .find(|obstacle| obstacle.cause.id == row)
            .and_then(|obstacle| obstacle.peer);
        match peer {
            Some(peer) => self.together(peer),
            None => Vec::new(),
        }
    }

    /// «Перенести»: только при пустом списке препятствий.
    pub fn confirm(&mut self) -> Vec<Effect> {
        match &self.stage {
            Stage::Shown(preview) if preview.clear() => {
                self.stage = Stage::Confirm;
                vec![Effect::Execute(self.command(false))]
            }
            _ => Vec::new(),
        }
    }

    /// «Отменить», `Esc` или закрытие окна.
    pub fn cancel(&mut self) -> Vec<Effect> {
        vec![Effect::Close]
    }

    /// Исход команды sheet: `preview` или переноса. Перенесено — sheet закрыт. Препятствия и
    /// занятое имя, появившиеся к исполнению, возвращают sheet с новым составом. Другой отказ
    /// закрывает sheet с сообщением.
    pub fn answered(
        &mut self,
        state: &State,
        answer: Result<&CommandValue, &CoreError>,
    ) -> Vec<Effect> {
        match (&self.stage, answer) {
            (Stage::Preview, Ok(value)) => match self.previewed(state, value) {
                Ok(()) => Vec::new(),
                Err(Unexpected) => vec![Effect::Close],
            },
            (Stage::Confirm, Ok(CommandValue::Moved { .. })) => vec![Effect::Close],
            (Stage::Confirm, Err(error)) if reshown(error) => {
                self.stage = Stage::Preview;
                vec![self.preview()]
            }
            (Stage::Preview | Stage::Confirm, Err(error)) => {
                vec![Effect::Close, Effect::Say(error.message().to_owned())]
            }
            // Ответа на показанном составе никто не ждёт: устаревший ответ его не меняет.
            (Stage::Shown(_), _) => Vec::new(),
            (Stage::Confirm, Ok(_)) => vec![Effect::Close],
        }
    }

    /// Что показывает sheet по зеркалу `state`. `None` — воркспейса источника больше нет.
    #[must_use]
    pub fn face(&self, state: &State) -> Option<Face> {
        state.live_workspace(self.source)?;
        let title = |project: &ProjectId| {
            state
                .projects
                .get(project)
                .map_or_else(String::new, |record| record.title.as_str().to_owned())
        };
        let head = match self.projects.as_slice() {
            [one] => format!("Перенести проект «{}»", title(one)),
            many => format!("Перенести {}", projects_word(many.len())),
        };
        let targets = targets(state, self.source)
            .into_iter()
            .filter_map(|workspace| {
                let record = state.live_workspace(workspace)?;
                let count = state
                    .projects
                    .values()
                    .filter(|project| project.workspace == workspace && !project.is_removed())
                    .count();
                Some(TargetRow {
                    workspace,
                    title: record.title.as_str().to_owned(),
                    count: projects_word(count),
                    on: workspace == self.target,
                })
            })
            .collect();
        let peers = self
            .peers
            .iter()
            .map(|project| Row {
                id: project.to_string(),
                title: title(project),
                sub: None,
                peer: None,
            })
            .collect();
        let (obstacles, ready) = match &self.stage {
            Stage::Shown(preview) => {
                let target = state
                    .live_workspace(self.target)
                    .map_or("", |workspace| workspace.title.as_str());
                let rows = preview
                    .obstacles
                    .iter()
                    .map(|obstacle| Row {
                        id: obstacle.cause.id.clone(),
                        title: obstacle.cause.title.clone(),
                        sub: Some(cause_sub(&obstacle.cause, &title)),
                        peer: obstacle.peer.map(|peer| (peer, title(&peer))),
                    })
                    .chain(preview.conflicts.iter().map(|project| Row {
                        id: project.to_string(),
                        title: title(project),
                        sub: Some(format!("Имя занято в «{target}»")),
                        peer: None,
                    }))
                    .collect();
                (rows, preview.clear())
            }
            Stage::Preview | Stage::Confirm => (Vec::new(), false),
        };
        let note = (!ready && matches!(self.stage, Stage::Shown(_))).then_some(NOTE);
        Some(Face {
            title: head,
            sub: SUB,
            targets,
            peers,
            obstacles,
            note,
            ready,
        })
    }
}

/// Живые воркспейсы, кроме `source`, по `(position, id)`.
fn targets(state: &State, source: WorkspaceId) -> Vec<WorkspaceId> {
    let mut live: Vec<_> = state
        .workspaces
        .values()
        .filter(|workspace| !workspace.is_deleted() && workspace.id != source)
        .map(|workspace| (workspace.position, workspace.id))
        .collect();
    live.sort();
    live.into_iter().map(|(_, id)| id).collect()
}

/// Другой конец поручения, пересекающего набор: проект того же воркспейса вне набора. Публикация
/// и поручение с проектом другого воркспейса связанного проекта не дают.
fn peer(
    state: &State,
    source: WorkspaceId,
    group: &BTreeSet<ProjectId>,
    cause: &Cause,
) -> Option<ProjectId> {
    if cause.kind != CauseKind::Assignment {
        return None;
    }
    std::iter::once(&cause.project)
        .chain(&cause.related)
        .copied()
        .filter(|project| !group.contains(project))
        .find(|project| {
            state
                .projects
                .get(project)
                .is_some_and(|record| record.workspace == source)
        })
}

/// Подпись строки препятствия «вид. пояснение» прототипа (`${kind}. ${sub}` у `S.projMove`):
/// поручение связывает свой проект и первый связанный, внешняя запись ещё идёт. У остальных видов
/// и у поручения, проекта которого в зеркале нет (пустое имя), пояснения нет: подпись — только вид.
fn cause_sub(cause: &Cause, title: &impl Fn(&ProjectId) -> String) -> String {
    let kind = kind(cause.kind);
    let names = cause
        .related
        .first()
        .map(|other| (title(&cause.project), title(other)))
        .filter(|(one, other)| !one.is_empty() && !other.is_empty());
    match (cause.kind, names) {
        (CauseKind::Assignment, Some((one, other))) => {
            format!("{kind}. Связывает {one} и {other}")
        }
        (CauseKind::ExternalWrite, _) => format!("{kind}. Запрос выполняется"),
        _ => kind.to_owned(),
    }
}

/// Вид препятствия словом прототипа (`kind` у `S.moveBlockers`).
const fn kind(kind: CauseKind) -> &'static str {
    match kind {
        CauseKind::Assignment => "Поручение",
        CauseKind::ExternalWrite => "Публикация",
        CauseKind::LiveSession => "Сессия",
        CauseKind::AgentWaiting => "Агент ждёт ответа",
        CauseKind::RunFailed => "Запуск упал",
    }
}

/// Отказ исполнения, после которого sheet показывает новый состав.
fn reshown(error: &CoreError) -> bool {
    error.code() == ErrorCode::NameTaken || error.detail_str("reason") == Some("move_blocked")
}

/// Замок sheet переноса в акторе: маркер последнего замка. Новый замок заменяет прежний в акторе,
/// поэтому маркер хранится только последний: закрытие прежним маркером замок бы не сняло.
#[derive(Debug, Default)]
pub struct MoveLock {
    marker: Option<SheetMarker>,
}

impl MoveLock {
    /// Ставит замок на `projects` вместо прежнего. Очередь ядра занята — отказ, прежний маркер
    /// остаётся.
    pub fn lock(&mut self, core: &CoreHandle, projects: Vec<ProjectId>) -> Result<(), CoreError> {
        self.marker = Some(core.try_sheet_open(projects)?);
        Ok(())
    }

    /// Снимает замок. Повторный вызов ничего не делает.
    pub fn release(&mut self, core: &CoreHandle) -> Result<(), CoreError> {
        match self.marker.take() {
            Some(marker) => core.try_sheet_close(marker),
            None => Ok(()),
        }
    }

    /// Маркер подтверждений sheet.
    #[must_use]
    pub const fn marker(&self) -> Option<SheetMarker> {
        self.marker
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::json;
    use shellio_core::{Project, Title, UnixMillis, Workspace};

    use super::*;

    fn ws(n: u8) -> WorkspaceId {
        serde_json::from_value(json!(format!("00000000-0000-0000-0000-0000000000a{n}"))).unwrap()
    }

    fn pr(n: u8) -> ProjectId {
        serde_json::from_value(json!(format!("00000000-0000-0000-0000-0000000000b{n}"))).unwrap()
    }

    fn workspace(n: u8, title: &str, position: u32) -> (WorkspaceId, Workspace) {
        (
            ws(n),
            Workspace {
                id: ws(n),
                title: Title::new(title).unwrap(),
                position,
                last_workbench: None,
                deleted_at: None,
            },
        )
    }

    fn project(n: u8, title: &str, workspace: u8) -> (ProjectId, Project) {
        let record = Project {
            id: pr(n),
            workspace: ws(workspace),
            title: Title::new(title).unwrap(),
            list_position: None,
            removed_at: None,
            last_opened_at: None,
            last_workbench: None,
        };
        (pr(n), record)
    }

    /// «Работа» (`a`, `b`, `c`, убранный `d`), «Личное» (`e`), удалённый «Старое».
    fn state() -> State {
        let mut state = State {
            workspaces: BTreeMap::from([
                workspace(1, "Работа", 0),
                workspace(2, "Личное", 1),
                workspace(3, "Старое", 2),
            ]),
            projects: BTreeMap::from([
                project(1, "a", 1),
                project(2, "b", 1),
                project(3, "c", 1),
                project(4, "d", 1),
                project(5, "e", 2),
            ]),
            ..State::default()
        };
        state.workspaces.get_mut(&ws(3)).unwrap().deleted_at = Some(UnixMillis(5));
        state.projects.get_mut(&pr(4)).unwrap().removed_at = Some(UnixMillis(3));
        state
    }

    fn cause(id: &str, kind: CauseKind, project: ProjectId, related: &[ProjectId]) -> Cause {
        Cause {
            id: id.to_owned(),
            kind,
            project,
            title: id.to_owned(),
            related: related.to_vec(),
        }
    }

    fn preview(obstacles: Vec<Cause>, conflicts: Vec<ProjectId>) -> CommandValue {
        CommandValue::MovePreview {
            moving: Vec::new(),
            obstacles,
            conflicts,
        }
    }

    fn mv(projects: &[ProjectId], workspace: WorkspaceId, preview: bool) -> Command {
        Command::ProjectMove {
            projects: projects.to_vec(),
            workspace,
            preview,
        }
    }

    #[test]
    fn start_locks_the_set_then_asks_preview_of_the_first_other_workspace() {
        let state = state();
        let (sheet, effects) = MoveSheet::start(&state, &[pr(1), pr(1)], None).unwrap();
        assert_eq!(
            effects,
            [
                Effect::Lock(vec![pr(1)]),
                Effect::Preview(mv(&[pr(1)], ws(2), true))
            ]
        );
        assert_eq!((sheet.source(), sheet.target()), (ws(1), ws(2)));
        assert_eq!(sheet.stage(), &Stage::Preview);
        // Убранный проект переносится: ядро вернёт его в цель.
        assert!(MoveSheet::start(&state, &[pr(4)], Some(ws(2))).is_ok());
    }

    #[test]
    fn start_refuses_a_gone_mixed_or_homeless_set() {
        let mut state = state();
        assert_eq!(
            MoveSheet::start(&state, &[], None).unwrap_err(),
            Refused::Gone
        );
        assert_eq!(
            MoveSheet::start(&state, &[pr(1), pr(5)], None).unwrap_err(),
            Refused::Mixed
        );
        assert_eq!(
            MoveSheet::start(&state, &[pr(1)], Some(ws(1))).unwrap_err(),
            Refused::Gone,
            "свой воркспейс целью не бывает"
        );
        assert_eq!(
            MoveSheet::start(&state, &[pr(1)], Some(ws(3))).unwrap_err(),
            Refused::Gone,
            "удалённый воркспейс целью не бывает"
        );
        state.workspaces.remove(&ws(2));
        assert_eq!(
            MoveSheet::start(&state, &[pr(1)], None).unwrap_err(),
            Refused::Nowhere
        );
        assert_eq!(
            Refused::Nowhere.message(),
            "Перенести некуда: создайте второй воркспейс"
        );
    }

    #[test]
    fn together_grows_the_lock_and_asks_preview_again() {
        let state = state();
        let (mut sheet, _) = MoveSheet::start(&state, &[pr(1)], None).unwrap();
        // Поручение `a` → `b` пересекает набор, поручение с проектом другого воркспейса и
        // публикация связанного проекта не дают.
        let value = preview(
            vec![
                cause("task", CauseKind::Assignment, pr(1), &[pr(2)]),
                cause("far", CauseKind::Assignment, pr(5), &[pr(1)]),
                cause("mr", CauseKind::ExternalWrite, pr(1), &[]),
            ],
            Vec::new(),
        );
        assert_eq!(sheet.answered(&state, Ok(&value)), []);
        let Stage::Shown(shown) = sheet.stage() else {
            panic!("состав не показан");
        };
        assert_eq!(
            shown
                .obstacles
                .iter()
                .map(|obstacle| obstacle.peer)
                .collect::<Vec<_>>(),
            [Some(pr(2)), None, None]
        );
        assert_eq!(
            sheet.confirm(),
            [],
            "с препятствиями «Перенести» недоступно"
        );
        assert_eq!(sheet.together(pr(3)), [], "проекта нет среди «Вместе с …»");
        assert_eq!(
            sheet.together(pr(2)),
            [
                Effect::Lock(vec![pr(1), pr(2)]),
                Effect::Preview(mv(&[pr(1), pr(2)], ws(2), true))
            ]
        );
        assert_eq!(sheet.together(pr(2)), [], "ждёт новый состав");
    }

    /// Нажатие строки тела: «Вместе с …» препятствия — «Перенести вместе», строка цели — выбор
    /// воркспейса; строка без связанного проекта и неизвестный id ничего не делают.
    #[test]
    fn a_pressed_row_grows_the_set_or_chooses_the_target() {
        let mut state = state();
        state.workspaces.extend([workspace(6, "Песочница", 3)]);
        let (mut sheet, _) = MoveSheet::start(&state, &[pr(1)], None).unwrap();
        let value = preview(
            vec![
                cause("task", CauseKind::Assignment, pr(1), &[pr(2)]),
                cause("mr", CauseKind::ExternalWrite, pr(1), &[]),
            ],
            Vec::new(),
        );
        sheet.answered(&state, Ok(&value));
        assert_eq!(sheet.press(&state, "mr"), []);
        assert_eq!(sheet.press(&state, "нет"), []);
        assert_eq!(sheet.press(&state, &format!("{TARGET_ROW}x")), []);
        let face = sheet.face(&state).unwrap();
        assert_eq!(face.obstacles[0].id, "task");
        assert_eq!(
            sheet.press(&state, "task"),
            [
                Effect::Lock(vec![pr(1), pr(2)]),
                Effect::Preview(mv(&[pr(1), pr(2)], ws(2), true))
            ]
        );
        sheet.answered(&state, Ok(&preview(Vec::new(), Vec::new())));
        assert_eq!(
            sheet.press(&state, &format!("{TARGET_ROW}{}", ws(6))),
            [Effect::Preview(mv(&[pr(1), pr(2)], ws(6), true))]
        );
        assert_eq!(sheet.target(), ws(6));
    }

    #[test]
    fn execution_rechecks_and_new_obstacles_bring_the_sheet_back() {
        let state = state();
        let (mut sheet, _) = MoveSheet::start(&state, &[pr(1)], None).unwrap();
        sheet.answered(&state, Ok(&preview(Vec::new(), Vec::new())));
        assert_eq!(
            sheet.confirm(),
            [Effect::Execute(mv(&[pr(1)], ws(2), false))]
        );
        assert_eq!(sheet.stage(), &Stage::Confirm);
        let blocked = CoreError::move_blocked(&[cause("mr", CauseKind::ExternalWrite, pr(1), &[])]);
        assert_eq!(
            sheet.answered(&state, Err(&blocked)),
            [Effect::Preview(mv(&[pr(1)], ws(2), true))],
            "замок не снят: sheet ждёт новый список"
        );
        let taken = CoreError::name_taken(
            shellio_core::Entity::Project,
            &Title::new("a").unwrap(),
            pr(5),
        );
        sheet.answered(&state, Ok(&preview(Vec::new(), Vec::new())));
        sheet.confirm();
        assert_eq!(
            sheet.answered(&state, Err(&taken)),
            [Effect::Preview(mv(&[pr(1)], ws(2), true))]
        );
        sheet.answered(&state, Ok(&preview(Vec::new(), Vec::new())));
        sheet.confirm();
        let moved = CommandValue::Moved {
            moved: vec![pr(1)],
            from: ws(1),
            to: ws(2),
        };
        assert_eq!(sheet.answered(&state, Ok(&moved)), [Effect::Close]);
    }

    #[test]
    fn every_other_outcome_closes_the_sheet() {
        let state = state();
        let (mut sheet, _) = MoveSheet::start(&state, &[pr(1)], None).unwrap();
        assert_eq!(sheet.cancel(), [Effect::Close]);
        let gone = CoreError::busy();
        assert_eq!(
            sheet.answered(&state, Err(&gone)),
            [Effect::Close, Effect::Say(gone.message().to_owned())],
            "отказ `preview`"
        );
        let (mut sheet, _) = MoveSheet::start(&state, &[pr(1)], None).unwrap();
        sheet.answered(&state, Ok(&preview(Vec::new(), Vec::new())));
        sheet.confirm();
        let locked = CoreError::move_sheet_open(&[pr(1)]);
        assert_eq!(
            sheet.answered(&state, Err(&locked)),
            [Effect::Close, Effect::Say(locked.message().to_owned())]
        );
        let (mut sheet, _) = MoveSheet::start(&state, &[pr(1)], None).unwrap();
        assert_eq!(
            sheet.answered(
                &state,
                Ok(&CommandValue::Moved {
                    moved: Vec::new(),
                    from: ws(1),
                    to: ws(2),
                })
            ),
            [Effect::Close],
            "не тот ответ `preview`"
        );
    }

    #[test]
    fn changed_causes_refresh_only_a_shown_preview() {
        let state = state();
        let (mut sheet, _) = MoveSheet::start(&state, &[pr(1)], None).unwrap();
        assert_eq!(sheet.refresh(), [], "состав ещё не пришёл");
        sheet.answered(&state, Ok(&preview(Vec::new(), Vec::new())));
        assert_eq!(
            sheet.refresh(),
            [Effect::Preview(mv(&[pr(1)], ws(2), true))]
        );
        assert_eq!(sheet.stage(), &Stage::Preview);
    }

    /// Пока команда sheet ждёт ответа, цель не меняется, а ответ, пришедший к показанному
    /// составу, его не трогает и sheet не закрывает.
    #[test]
    fn a_waiting_sheet_sends_one_command_and_ignores_stale_replies() {
        let mut state = state();
        state.workspaces.extend([workspace(4, "Песочница", 3)]);
        let (mut sheet, _) = MoveSheet::start(&state, &[pr(1)], None).unwrap();
        assert_eq!(sheet.choose(&state, ws(4)), [], "`preview` ещё в пути");
        let shown = preview(Vec::new(), Vec::new());
        assert_eq!(sheet.answered(&state, Ok(&shown)), []);
        let late = preview(
            vec![cause("mr", CauseKind::ExternalWrite, pr(1), &[])],
            Vec::new(),
        );
        assert_eq!(sheet.answered(&state, Ok(&late)), [], "устаревший ответ");
        assert_eq!(
            sheet.answered(&state, Err(&CoreError::busy())),
            [],
            "устаревший отказ"
        );
        assert!(matches!(sheet.stage(), Stage::Shown(preview) if preview.clear()));
        sheet.confirm();
        assert_eq!(sheet.choose(&state, ws(4)), [], "перенос в пути");
        assert_eq!(sheet.target(), ws(2));
    }

    #[test]
    fn choosing_a_target_asks_preview_again() {
        let mut state = state();
        state.workspaces.extend([workspace(4, "Песочница", 3)]);
        let (mut sheet, _) = MoveSheet::start(&state, &[pr(1)], None).unwrap();
        sheet.answered(&state, Ok(&preview(Vec::new(), vec![pr(1)])));
        assert_eq!(sheet.choose(&state, ws(2)), [], "та же цель");
        assert_eq!(sheet.choose(&state, ws(3)), [], "удалённый воркспейс");
        assert_eq!(
            sheet.choose(&state, ws(4)),
            [Effect::Preview(mv(&[pr(1)], ws(4), true))]
        );
        assert_eq!(sheet.target(), ws(4));
    }

    #[test]
    fn obstacle_sub_explains_only_what_the_cause_names() {
        let title = |project: &ProjectId| format!("p{project}");
        let sub =
            |kind, related: &[ProjectId]| cause_sub(&cause("c", kind, pr(1), related), &title);
        let named = |project: ProjectId| format!("p{project}");
        assert_eq!(
            sub(CauseKind::Assignment, &[pr(2), pr(3)]),
            format!("Поручение. Связывает {} и {}", named(pr(1)), named(pr(2)))
        );
        assert_eq!(sub(CauseKind::Assignment, &[]), "Поручение");
        let gone = |project: &ProjectId| {
            if *project == pr(2) {
                String::new()
            } else {
                format!("p{project}")
            }
        };
        assert_eq!(
            cause_sub(&cause("c", CauseKind::Assignment, pr(1), &[pr(2)]), &gone),
            "Поручение",
            "проекта нет в зеркале — только вид"
        );
        assert_eq!(
            sub(CauseKind::ExternalWrite, &[]),
            "Публикация. Запрос выполняется"
        );
        assert_eq!(sub(CauseKind::LiveSession, &[pr(2)]), "Сессия");
    }

    #[test]
    fn face_follows_proj_move() {
        let mut state = state();
        state.workspaces.extend([workspace(4, "Песочница", 3)]);
        let (mut sheet, _) = MoveSheet::start(&state, &[pr(1)], None).unwrap();
        let waiting = sheet.face(&state).unwrap();
        assert_eq!(waiting.title, "Перенести проект «a»");
        assert_eq!(waiting.sub, SUB);
        assert_eq!(
            waiting
                .targets
                .iter()
                .map(|row| (row.title.as_str(), row.count.as_str(), row.on))
                .collect::<Vec<_>>(),
            [
                ("Личное", "1 проект", true),
                ("Песочница", "0 проектов", false)
            ]
        );
        assert!(!waiting.ready);
        assert_eq!(waiting.note, None, "до состава примечания нет");

        sheet.answered(
            &state,
            Ok(&preview(
                vec![
                    cause(
                        "Поручение проекту b",
                        CauseKind::Assignment,
                        pr(1),
                        &[pr(2)],
                    ),
                    cause(
                        "MR !318: отправка ревью",
                        CauseKind::ExternalWrite,
                        pr(1),
                        &[],
                    ),
                ],
                vec![pr(1)],
            )),
        );
        let blocked = sheet.face(&state).unwrap();
        assert_eq!(
            blocked
                .obstacles
                .iter()
                .map(|row| (
                    row.title.as_str(),
                    row.sub.as_deref().unwrap(),
                    row.peer.as_ref().map(|(_, title)| title.as_str())
                ))
                .collect::<Vec<_>>(),
            [
                (
                    "Поручение проекту b",
                    "Поручение. Связывает a и b",
                    Some("b")
                ),
                (
                    "MR !318: отправка ревью",
                    "Публикация. Запрос выполняется",
                    None
                ),
                ("a", "Имя занято в «Личное»", None),
            ]
        );
        assert_eq!(blocked.note, Some(NOTE));
        assert!(!blocked.ready);

        sheet.together(pr(2));
        sheet.answered(&state, Ok(&preview(Vec::new(), Vec::new())));
        let clear = sheet.face(&state).unwrap();
        assert_eq!(
            clear.title, "Перенести проект «a»",
            "заголовок — начальный набор"
        );
        assert_eq!(
            clear
                .peers
                .iter()
                .map(|row| row.title.as_str())
                .collect::<Vec<_>>(),
            ["b"]
        );
        assert!(clear.ready);
        assert_eq!(clear.note, None);

        let (many, _) = MoveSheet::start(&state, &[pr(1), pr(2)], Some(ws(4))).unwrap();
        assert_eq!(many.face(&state).unwrap().title, "Перенести 2 проекта");
        state.workspaces.get_mut(&ws(1)).unwrap().deleted_at = Some(UnixMillis(9));
        assert_eq!(many.face(&state), None);
    }
}
