//! Модель причин: препятствия переноса, «забыть» и удаления воркспейса и причины внимания
//! (ADR-0025, «Уточнено в P1.7 (планирование)», «Модель причин»).
//!
//! Причины не хранятся в базе: их держит актор, а приносят поставщики из списка
//! [`CauseProvider`]. В P1.7 поставщик один — фикстура профиля.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Entity};
use crate::ids::{ProjectId, WorkspaceId};
use crate::model::State;
use crate::tree::TreeScope;

/// Вид причины. Значения стабильны.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CauseKind {
    /// Поручение между проектами (P2.6).
    Assignment,
    /// Идущая внешняя запись (P4.x).
    ExternalWrite,
    /// Агент ждёт ответа (P2.5).
    AgentWaiting,
    /// Последний запуск упал (P4.2).
    RunFailed,
    /// Живая сессия (P2.1).
    LiveSession,
}

impl CauseKind {
    /// Причина внимания, а не препятствие.
    pub const fn is_attention(self) -> bool {
        match self {
            Self::AgentWaiting | Self::RunFailed => true,
            Self::Assignment | Self::ExternalWrite | Self::LiveSession => false,
        }
    }

    /// Препятствие «забыть» проекта и удаления воркспейса.
    pub const fn blocks_forget(self) -> bool {
        match self {
            Self::Assignment | Self::ExternalWrite | Self::LiveSession => true,
            Self::AgentWaiting | Self::RunFailed => false,
        }
    }
}

/// Поставщик причин. Закрытый список: новый источник добавляется сюда.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CauseProvider {
    /// Фикстура изолированного профиля `fixtures/causes.json`.
    Fixture,
}

/// Причина: стабильный `id` поставщика, вид, проект, текст и связанные проекты по id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cause {
    pub id: String,
    pub kind: CauseKind,
    pub project: ProjectId,
    pub title: String,
    #[serde(default)]
    pub related: Vec<ProjectId>,
}

/// Файл фикстуры причин: `{"causes": [...]}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CausesFile {
    pub causes: Vec<Cause>,
}

impl CausesFile {
    /// Разобрать и проверить текст файла фикстуры.
    pub fn parse(text: &str) -> Result<Vec<Cause>, String> {
        let file: Self = serde_json::from_str(text).map_err(|error| error.to_string())?;
        validate(&file.causes).map_err(|error| error.message().to_owned())?;
        Ok(file.causes)
    }
}

/// `id` причин непусты и не повторяются.
fn validate(causes: &[Cause]) -> Result<(), CoreError> {
    let mut seen = BTreeSet::new();
    for cause in causes {
        if cause.id.trim().is_empty() {
            return Err(CoreError::refused(
                "causes",
                "cause_id_empty",
                "у причины пустой id".to_owned(),
                [],
            ));
        }
        if !seen.insert(cause.id.as_str()) {
            return Err(CoreError::refused(
                "causes",
                "cause_id_duplicate",
                format!("id причины «{}» повторяется", cause.id),
                [("id", cause.id.clone().into())],
            ));
        }
    }
    Ok(())
}

/// Причины всех поставщиков. Несохраняемое состояние актора.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Causes {
    by_provider: BTreeMap<CauseProvider, Vec<Cause>>,
}

impl Causes {
    /// Без причин.
    pub const EMPTY: Self = Self {
        by_provider: BTreeMap::new(),
    };

    /// Набор поставщика `provider` после замены на `causes`. `None` — набор не изменился.
    pub fn replaced(
        &self,
        provider: CauseProvider,
        causes: Vec<Cause>,
    ) -> Result<Option<Self>, CoreError> {
        validate(&causes)?;
        let current = self
            .by_provider
            .get(&provider)
            .map_or(&[][..], Vec::as_slice);
        if current == causes.as_slice() {
            return Ok(None);
        }
        let mut next = self.clone();
        if causes.is_empty() {
            next.by_provider.remove(&provider);
        } else {
            next.by_provider.insert(provider, causes);
        }
        Ok(Some(next))
    }

    /// Набор поставщика `provider` без причины `id`. Причины нет — `invalid_argument` с причиной
    /// `cause_not_found`.
    pub fn without(&self, provider: CauseProvider, id: &str) -> Result<Self, CoreError> {
        let causes = self
            .by_provider
            .get(&provider)
            .map_or(&[][..], Vec::as_slice);
        if !causes.iter().any(|cause| cause.id == id) {
            return Err(CoreError::refused(
                "id",
                "cause_not_found",
                format!("причины «{id}» нет"),
                [("id", id.into())],
            ));
        }
        let kept = causes
            .iter()
            .filter(|cause| cause.id != id)
            .cloned()
            .collect();
        Ok(self
            .replaced(provider, kept)?
            .unwrap_or_else(|| self.clone()))
    }

    /// Все причины по порядку поставщиков и их наборов.
    pub fn iter(&self) -> impl Iterator<Item = &Cause> {
        self.by_provider.values().flatten()
    }

    /// Препятствия «забыть» проекта `project`: его причины-препятствия и поручения, в которых он
    /// связанный проект. Поручение связывает два проекта, стирание любого из них его обрывает.
    pub fn forget_obstacles(&self, project: ProjectId) -> Vec<Cause> {
        self.iter()
            .filter(|cause| {
                cause.kind.blocks_forget()
                    && (cause.project == project
                        || (cause.kind == CauseKind::Assignment
                            && cause.related.contains(&project)))
            })
            .cloned()
            .collect()
    }

    /// Препятствия переноса набора `set`: поручение, которое связывает проект набора с проектом
    /// вне его в любом направлении, и внешняя запись проекта набора. Поручение внутри набора
    /// переезжает вместе с ним и перенос не держит.
    pub fn move_obstacles(&self, set: &BTreeSet<ProjectId>) -> Vec<Cause> {
        self.iter()
            .filter(|cause| match cause.kind {
                CauseKind::Assignment => {
                    let inside = set.contains(&cause.project);
                    cause
                        .related
                        .iter()
                        .any(|related| set.contains(related) != inside)
                }
                CauseKind::ExternalWrite => set.contains(&cause.project),
                CauseKind::AgentWaiting | CauseKind::RunFailed | CauseKind::LiveSession => false,
            })
            .cloned()
            .collect()
    }
}

/// Число причин внимания воркспейса, без имён.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttentionCount {
    pub workspace: WorkspaceId,
    pub count: u32,
}

/// Ответ `query.causes`: причины проектов области и агрегат внимания по воркспейсам.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CausesView {
    /// Причины существующих проектов области по порядку поставщиков. Связанные проекты —
    /// только id.
    pub causes: Vec<Cause>,
    /// Воркспейсы с причинами внимания по `(position, id)`: число без имён.
    pub attention: Vec<AttentionCount>,
}

impl CausesView {
    /// Причины области `scope`. Удалённый или несуществующий воркспейс области — `not_found`.
    pub fn build(state: &State, causes: &Causes, scope: TreeScope) -> Result<Self, CoreError> {
        if let TreeScope::Workspace(id) = scope
            && state.live_workspace(id).is_none()
        {
            return Err(CoreError::not_found(Entity::Workspace, id));
        }
        let workspace_of = |cause: &Cause| state.projects.get(&cause.project).map(|p| p.workspace);
        let in_scope = |workspace: WorkspaceId| match scope {
            TreeScope::Workspace(id) => workspace == id,
            TreeScope::All => true,
        };
        let mut counts: BTreeMap<WorkspaceId, u32> = BTreeMap::new();
        for cause in causes.iter().filter(|cause| cause.kind.is_attention()) {
            if let Some(workspace) = workspace_of(cause) {
                *counts.entry(workspace).or_default() += 1;
            }
        }
        Ok(Self {
            causes: causes
                .iter()
                .filter(|cause| workspace_of(cause).is_some_and(in_scope))
                .cloned()
                .collect(),
            attention: state
                .workspaces_in_order()
                .into_iter()
                .filter_map(|workspace| {
                    let count = counts.get(&workspace.id).copied()?;
                    Some(AttentionCount {
                        workspace: workspace.id,
                        count,
                    })
                })
                .collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorCode;
    use crate::ids::SequentialIds;
    use crate::model::{Project, Workspace};
    use crate::title::Title;

    struct Fixture {
        state: State,
        home: WorkspaceId,
        work: WorkspaceId,
        a: ProjectId,
        b: ProjectId,
        c: ProjectId,
    }

    fn fixture() -> Fixture {
        let mut ids = SequentialIds::new();
        let mut state = State::default();
        let [home, work] = [0, 1].map(|position| {
            let id = WorkspaceId::generate(&mut ids);
            state.workspaces.insert(
                id,
                Workspace {
                    id,
                    title: Title::new(&format!("w{position}")).unwrap(),
                    position,
                    last_workbench: None,
                    deleted_at: None,
                },
            );
            id
        });
        let mut project = |workspace, name: &str| {
            let id = ProjectId::generate(&mut ids);
            state.projects.insert(
                id,
                Project {
                    id,
                    workspace,
                    title: Title::new(name).unwrap(),
                    list_position: None,
                    removed_at: None,
                    last_opened_at: None,
                    last_workbench: None,
                },
            );
            id
        };
        let a = project(home, "a");
        let b = project(home, "b");
        let c = project(work, "c");
        Fixture {
            state,
            home,
            work,
            a,
            b,
            c,
        }
    }

    fn cause(id: &str, kind: CauseKind, project: ProjectId, related: Vec<ProjectId>) -> Cause {
        Cause {
            id: id.into(),
            kind,
            project,
            title: format!("причина {id}"),
            related,
        }
    }

    #[test]
    fn workspace_scope_gives_own_causes_and_names_others_by_id_only() {
        let f = fixture();
        let mut ids = SequentialIds::new();
        let gone = ProjectId::generate(&mut ids);
        let set = vec![
            cause("1", CauseKind::Assignment, f.a, vec![f.c]),
            cause("2", CauseKind::AgentWaiting, f.c, vec![]),
            cause("3", CauseKind::RunFailed, f.b, vec![]),
            cause("4", CauseKind::RunFailed, f.c, vec![]),
            cause("5", CauseKind::LiveSession, gone, vec![]),
        ];
        let causes = Causes::default()
            .replaced(CauseProvider::Fixture, set.clone())
            .unwrap()
            .unwrap();
        let home = CausesView::build(&f.state, &causes, TreeScope::Workspace(f.home)).unwrap();
        assert_eq!(home.causes, vec![set[0].clone(), set[2].clone()]);
        assert_eq!(
            home.attention,
            vec![
                AttentionCount {
                    workspace: f.home,
                    count: 1
                },
                AttentionCount {
                    workspace: f.work,
                    count: 2
                },
            ]
        );
        let all = CausesView::build(&f.state, &causes, TreeScope::All).unwrap();
        assert_eq!(
            all.causes,
            set[..4].to_vec(),
            "причина ушедшего проекта не видна"
        );
        assert_eq!(all.attention, home.attention);
    }

    #[test]
    fn deleted_workspace_scope_is_not_found() {
        let mut f = fixture();
        f.state.workspaces.get_mut(&f.work).unwrap().deleted_at = Some(crate::clock::UnixMillis(1));
        let error = CausesView::build(&f.state, &Causes::default(), TreeScope::Workspace(f.work))
            .unwrap_err();
        assert_eq!(error.code(), ErrorCode::NotFound);
    }

    #[test]
    fn replace_reports_change_and_clear_drops_one_cause() {
        let f = fixture();
        let set = vec![
            cause("x", CauseKind::Assignment, f.a, vec![f.b]),
            cause("y", CauseKind::ExternalWrite, f.b, vec![]),
        ];
        let causes = Causes::default()
            .replaced(CauseProvider::Fixture, set.clone())
            .unwrap()
            .unwrap();
        assert_eq!(
            causes
                .replaced(CauseProvider::Fixture, set.clone())
                .unwrap(),
            None,
            "тот же набор ничего не меняет"
        );
        let cleared = causes.without(CauseProvider::Fixture, "x").unwrap();
        assert_eq!(
            cleared.iter().cloned().collect::<Vec<_>>(),
            vec![set[1].clone()]
        );
        let error = cleared.without(CauseProvider::Fixture, "x").unwrap_err();
        assert_eq!(error.detail_str("reason"), Some("cause_not_found"));
        let empty = cleared.without(CauseProvider::Fixture, "y").unwrap();
        assert_eq!(empty, Causes::default());
    }

    #[test]
    fn move_obstacles_are_links_crossing_the_set_and_external_writes() {
        let f = fixture();
        let set = vec![
            cause("out", CauseKind::Assignment, f.a, vec![f.c]),
            cause("in", CauseKind::Assignment, f.c, vec![f.b]),
            cause("inner", CauseKind::Assignment, f.a, vec![f.b]),
            cause("write", CauseKind::ExternalWrite, f.b, vec![]),
            cause("session", CauseKind::LiveSession, f.a, vec![]),
            cause("wait", CauseKind::AgentWaiting, f.a, vec![]),
        ];
        let causes = Causes::default()
            .replaced(CauseProvider::Fixture, set.clone())
            .unwrap()
            .unwrap();
        let ids = |causes: Vec<Cause>| causes.into_iter().map(|c| c.id).collect::<Vec<_>>();
        assert_eq!(
            ids(causes.move_obstacles(&BTreeSet::from([f.a, f.b]))),
            ["out", "in", "write"],
            "связь внутри набора и не-препятствия перенос не держат"
        );
        assert_eq!(
            ids(causes.move_obstacles(&BTreeSet::from([f.a]))),
            ["out", "inner"]
        );
        assert_eq!(
            ids(causes.move_obstacles(&BTreeSet::from([f.a, f.b, f.c]))),
            ["write"],
            "все концы поручений в наборе"
        );
    }

    #[test]
    fn fixture_file_is_strict() {
        let f = fixture();
        let good = format!(
            r#"{{"causes":[{{"id":"a1","kind":"assignment","project":"{}","title":"т","related":["{}"]}}]}}"#,
            f.a, f.c
        );
        assert_eq!(
            CausesFile::parse(&good).unwrap(),
            vec![Cause {
                id: "a1".into(),
                kind: CauseKind::Assignment,
                project: f.a,
                title: "т".into(),
                related: vec![f.c],
            }]
        );
        let duplicate = format!(
            r#"{{"causes":[{{"id":"a","kind":"run_failed","project":"{0}","title":"т"}},{{"id":"a","kind":"run_failed","project":"{0}","title":"т"}}]}}"#,
            f.a
        );
        assert!(
            CausesFile::parse(&duplicate)
                .unwrap_err()
                .contains("повторяется")
        );
        let extra = format!(
            r#"{{"causes":[{{"id":"a","kind":"run_failed","project":"{}","title":"т","x":1}}]}}"#,
            f.a
        );
        assert!(
            CausesFile::parse(&extra)
                .unwrap_err()
                .contains("unknown field")
        );
        assert!(CausesFile::parse(r#"{"causes":[{"id":"a","kind":"nope"}]}"#).is_err());
        assert!(CausesFile::parse("[]").is_err());
        let empty = format!(
            r#"{{"causes":[{{"id":" ","kind":"run_failed","project":"{}","title":"т"}}]}}"#,
            f.a
        );
        assert!(CausesFile::parse(&empty).unwrap_err().contains("пустой"));
    }
}
