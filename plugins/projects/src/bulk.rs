//! Массовые «Убрать», «Вернуть», «Забыть» и «Перенести» (план `navigator-panel`, «Каталог
//! `projects`»): сначала `preview` с составом и препятствиями, затем подтверждение sheet. Показ и
//! скрытие идут без sheet ([`crate::browse::Catalog::toggle_list`]).
//!
//! Состав `preview` хост переводит из ответа ядра в типы этого модуля, как страницу каталога:
//! плагин от ядра не зависит, id идут строкой проводной формы.

use serde_json::{Value, json};
use shellio_plugin_api::{CauseView, Intent, PageSection};
use shellio_plugin_view::PanelRequest;

/// Намерение для хоста: имя из закрытого списка и поля его команды объектом JSON.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub intent: Intent,
    pub args: Value,
}

impl From<Ask> for PanelRequest {
    fn from(ask: Ask) -> Self {
        PanelRequest::Intent {
            intent: ask.intent,
            args: ask.args,
        }
    }
}

/// Массовое действие каталога.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    Remove,
    Restore,
    Forget,
    /// Перенос в воркспейс `workspace`.
    Move {
        workspace: String,
    },
}

impl Action {
    #[must_use]
    pub const fn intent(&self) -> Intent {
        match self {
            Self::Remove => Intent::ProjectRemove,
            Self::Restore => Intent::ProjectRestore,
            Self::Forget => Intent::ProjectForget,
            Self::Move { .. } => Intent::ProjectMove,
        }
    }

    /// Действие есть в панели массовых действий раздела: у убранных — «Вернуть» и «Забыть», в
    /// остальных разделах — «Перенести» и «Убрать» (прототип `bulkBar`).
    #[must_use]
    pub const fn offered_in(&self, section: PageSection) -> bool {
        let removed = matches!(section, PageSection::Removed);
        match self {
            Self::Restore | Self::Forget => removed,
            Self::Remove | Self::Move { .. } => !removed,
        }
    }

    fn ask(&self, projects: &[String], preview: bool) -> Ask {
        let mut args = json!({ "projects": projects });
        if let Self::Move { workspace } = self {
            args["workspace"] = json!(workspace);
        }
        if preview {
            args["preview"] = json!(true);
        }
        Ask {
            intent: self.intent(),
            args,
        }
    }
}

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

impl Composition {
    const fn fits(&self, action: &Action) -> bool {
        match self {
            Self::Set { .. } => matches!(action, Action::Remove | Action::Restore),
            Self::Forget { .. } => matches!(action, Action::Forget),
            Self::Move { .. } => matches!(action, Action::Move { .. }),
        }
    }

    /// Проекты, которые несёт подтверждение. Пусто — подтверждать нечего.
    #[must_use]
    pub fn confirmed(&self) -> &[String] {
        match self {
            Self::Set { ready, .. } => ready,
            Self::Forget { free, .. } => free,
            Self::Move {
                moving,
                obstacles,
                conflicts,
            } => {
                if obstacles.is_empty() && conflicts.is_empty() {
                    moving
                } else {
                    &[]
                }
            }
        }
    }
}

/// Отказы исполнения, после которых sheet показывает новый состав: набор изменился или перенос
/// нашёл новые препятствия.
pub const REPREVIEW: [&str; 2] = ["set_changed", "move_blocked"];

/// Шаг массового действия.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Ждёт состав `preview`.
    Preview,
    /// Sheet с составом.
    Sheet(Composition),
    /// Ждёт исхода подтверждения.
    Confirm,
}

/// Состав не того действия или не на том шаге.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unexpected;

/// Одно массовое действие над набором от выбора до исхода.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Flow {
    action: Action,
    projects: Vec<String>,
    stage: Stage,
}

impl Flow {
    /// Начало: `preview` набора. Пустой набор действия не даёт.
    #[must_use]
    pub fn start(action: Action, projects: Vec<String>) -> Option<(Self, Ask)> {
        if projects.is_empty() {
            return None;
        }
        let ask = action.ask(&projects, true);
        Some((
            Self {
                action,
                projects,
                stage: Stage::Preview,
            },
            ask,
        ))
    }

    #[must_use]
    pub fn action(&self) -> &Action {
        &self.action
    }

    /// Набор, с которым действие начато.
    #[must_use]
    pub fn projects(&self) -> &[String] {
        &self.projects
    }

    #[must_use]
    pub fn stage(&self) -> &Stage {
        &self.stage
    }

    /// Состав `preview`: sheet показывает его.
    pub fn composition(&mut self, composition: Composition) -> Result<(), Unexpected> {
        if self.stage != Stage::Preview || !composition.fits(&self.action) {
            return Err(Unexpected);
        }
        self.stage = Stage::Sheet(composition);
        Ok(())
    }

    /// Подтверждение sheet: команда с проектами, которые проходят по показанному составу.
    pub fn confirm(&mut self) -> Option<Ask> {
        let Stage::Sheet(composition) = &self.stage else {
            return None;
        };
        let projects = composition.confirmed().to_vec();
        if projects.is_empty() {
            return None;
        }
        self.stage = Stage::Confirm;
        Some(self.action.ask(&projects, false))
    }

    /// Отказ подтверждения с причиной `reason`. Изменившийся набор и новые препятствия возвращают
    /// sheet: `preview` того же набора. Другой отказ действие заканчивает.
    pub fn refused(&mut self, reason: &str) -> Option<Ask> {
        if self.stage != Stage::Confirm || !REPREVIEW.contains(&reason) {
            return None;
        }
        self.stage = Stage::Preview;
        Some(self.action.ask(&self.projects, true))
    }
}

#[cfg(test)]
mod tests {
    use shellio_plugin_api::CauseKindView;

    use super::*;

    fn set(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    fn cause(project: &str) -> CauseView {
        CauseView {
            id: "c".to_owned(),
            kind: CauseKindView::Assignment,
            project: project.to_owned(),
            title: "поручение".to_owned(),
            related: Vec::new(),
        }
    }

    fn moving() -> Action {
        Action::Move {
            workspace: "w2".to_owned(),
        }
    }

    #[test]
    fn ask_goes_to_the_host_as_an_intent_of_the_closed_list() {
        let (_, ask) = Flow::start(Action::Restore, set(&["a"])).unwrap();
        assert_eq!(
            PanelRequest::from(ask),
            PanelRequest::Intent {
                intent: Intent::ProjectRestore,
                args: json!({"projects": ["a"], "preview": true}),
            }
        );
    }

    #[test]
    fn removed_section_offers_restore_and_forget_and_others_move_and_remove() {
        for section in [PageSection::All, PageSection::Listed, PageSection::Removed] {
            let removed = section == PageSection::Removed;
            for (action, offered) in [
                (Action::Remove, !removed),
                (moving(), !removed),
                (Action::Restore, removed),
                (Action::Forget, removed),
            ] {
                assert_eq!(
                    action.offered_in(section),
                    offered,
                    "{action:?} {section:?}"
                );
            }
        }
    }

    #[test]
    fn every_action_starts_with_a_preview_of_its_set() {
        assert_eq!(Flow::start(Action::Remove, Vec::new()), None);
        for (action, intent) in [
            (Action::Remove, Intent::ProjectRemove),
            (Action::Restore, Intent::ProjectRestore),
            (Action::Forget, Intent::ProjectForget),
        ] {
            let (flow, ask) = Flow::start(action, set(&["a", "b"])).unwrap();
            assert_eq!(
                ask,
                Ask {
                    intent,
                    args: json!({"projects": ["a", "b"], "preview": true}),
                }
            );
            assert_eq!(flow.stage(), &Stage::Preview);
        }
        let (_, ask) = Flow::start(moving(), set(&["a"])).unwrap();
        assert_eq!(
            ask.args,
            json!({"projects": ["a"], "workspace": "w2", "preview": true})
        );
    }

    #[test]
    fn sheet_confirms_the_ready_and_a_changed_set_shows_a_new_composition() {
        let (mut flow, _) = Flow::start(Action::Remove, set(&["a", "b"])).unwrap();
        assert_eq!(flow.confirm(), None, "состава ещё нет");
        let wrong = Composition::Forget {
            free: set(&["a"]),
            blocked: Vec::new(),
            refused: Vec::new(),
        };
        assert_eq!(flow.composition(wrong), Err(Unexpected));
        let shown = Composition::Set {
            ready: set(&["a"]),
            refused: vec![Refused {
                project: "b".to_owned(),
                state: MemberState::Unchanged,
            }],
        };
        flow.composition(shown.clone()).unwrap();
        assert_eq!(flow.stage(), &Stage::Sheet(shown.clone()));
        assert_eq!(
            flow.composition(shown),
            Err(Unexpected),
            "состав уже показан"
        );
        assert_eq!(
            flow.confirm(),
            Some(Ask {
                intent: Intent::ProjectRemove,
                args: json!({"projects": ["a"]}),
            })
        );
        assert_eq!(flow.confirm(), None, "подтверждение уже ушло");
        // Набор изменился до подтверждения: снова `preview` всего набора.
        assert_eq!(
            flow.refused("set_changed"),
            Some(Ask {
                intent: Intent::ProjectRemove,
                args: json!({"projects": ["a", "b"], "preview": true}),
            })
        );
        assert_eq!(flow.stage(), &Stage::Preview);
        assert_eq!(flow.refused("set_changed"), None, "подтверждения не было");
        flow.composition(Composition::Set {
            ready: Vec::new(),
            refused: Vec::new(),
        })
        .unwrap();
        assert_eq!(flow.confirm(), None, "проходить нечему");
        assert_eq!(flow.projects(), ["a", "b"]);
    }

    #[test]
    fn forget_confirms_the_free_shown_in_the_sheet() {
        let (mut flow, _) = Flow::start(Action::Forget, set(&["a", "b", "c"])).unwrap();
        flow.composition(Composition::Forget {
            free: set(&["a", "b"]),
            blocked: vec![Blocked {
                project: "c".to_owned(),
                causes: vec![cause("c")],
            }],
            refused: Vec::new(),
        })
        .unwrap();
        assert_eq!(
            flow.confirm().unwrap().args,
            json!({"projects": ["a", "b"]})
        );
        assert_eq!(
            flow.refused("forget_blocked"),
            None,
            "другой отказ заканчивает действие"
        );

        let (mut flow, _) = Flow::start(Action::Forget, set(&["c"])).unwrap();
        flow.composition(Composition::Forget {
            free: Vec::new(),
            blocked: vec![Blocked {
                project: "c".to_owned(),
                causes: vec![cause("c")],
            }],
            refused: Vec::new(),
        })
        .unwrap();
        assert_eq!(flow.confirm(), None, "все заняты");
    }

    #[test]
    fn move_with_obstacles_or_conflicts_is_not_confirmed_and_new_obstacles_show_again() {
        let (mut flow, _) = Flow::start(moving(), set(&["a"])).unwrap();
        flow.composition(Composition::Move {
            moving: set(&["a"]),
            obstacles: vec![cause("a")],
            conflicts: Vec::new(),
        })
        .unwrap();
        assert_eq!(flow.confirm(), None);

        let (mut flow, _) = Flow::start(moving(), set(&["a"])).unwrap();
        flow.composition(Composition::Move {
            moving: set(&["a"]),
            obstacles: Vec::new(),
            conflicts: set(&["a"]),
        })
        .unwrap();
        assert_eq!(flow.confirm(), None);

        let (mut flow, _) = Flow::start(moving(), set(&["a"])).unwrap();
        flow.composition(Composition::Move {
            moving: set(&["a"]),
            obstacles: Vec::new(),
            conflicts: Vec::new(),
        })
        .unwrap();
        assert_eq!(
            flow.confirm(),
            Some(Ask {
                intent: Intent::ProjectMove,
                args: json!({"projects": ["a"], "workspace": "w2"}),
            })
        );
        assert_eq!(
            flow.refused("move_blocked").unwrap().args,
            json!({"projects": ["a"], "workspace": "w2", "preview": true})
        );
        assert_eq!(flow.action(), &moving());
    }
}
