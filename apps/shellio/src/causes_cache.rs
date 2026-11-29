//! Причины для окна: последний ответ `query.causes` области всех воркспейсов (ADR-0008,
//! «Уточнено в P1.7 (планирование): навигатор», «Проекции `ViewCtx`»). Причины в состояние зеркала
//! не входят, поэтому окно перечитывает их при подключении ядра, на дельту `causes_changed` и после
//! нового снимка. Чтение идёт вне главного потока и может вернуться позже следующего: ответ
//! старее кэша отбрасывается.

use shellio_core::{CausesView, Change, Delivery, Revision};

/// Доставка, после которой окно читает `query.causes` заново.
pub fn rereads(delivery: &Delivery) -> bool {
    match delivery {
        Delivery::Event(event) => event
            .changes
            .iter()
            .any(|change| matches!(change, Change::CausesChanged {})),
        Delivery::Snapshot(_) => true,
        Delivery::Reset => false,
    }
}

/// Последний принятый ответ `query.causes`. До первого ответа причин нет.
#[derive(Debug)]
pub struct CausesCache {
    revision: Option<Revision>,
    view: CausesView,
}

impl Default for CausesCache {
    fn default() -> Self {
        Self {
            revision: None,
            view: CausesView {
                causes: Vec::new(),
                attention: Vec::new(),
            },
        }
    }
}

impl CausesCache {
    pub fn view(&self) -> &CausesView {
        &self.view
    }

    /// Ответ `query.causes` ревизии `revision`. `true` — причины окна изменились и раскладку надо
    /// показать заново. Ответ старее принятого отбрасывается.
    pub fn accept(&mut self, revision: Revision, view: CausesView) -> bool {
        if self.revision.is_some_and(|held| revision < held) {
            return false;
        }
        self.revision = Some(revision);
        if self.view == view {
            return false;
        }
        self.view = view;
        true
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use shellio_core::{Cause, CauseKind, Event, ProjectId, Snapshot, State};

    use super::*;

    fn view(id: &str) -> CausesView {
        CausesView {
            causes: vec![Cause {
                id: id.to_owned(),
                kind: CauseKind::AgentWaiting,
                project: ProjectId::from_bytes([1; 16]),
                title: "ждёт ответа".to_owned(),
                related: Vec::new(),
            }],
            attention: Vec::new(),
        }
    }

    #[test]
    fn only_a_causes_delta_and_a_snapshot_ask_for_a_new_read() {
        let event = |changes| {
            Delivery::Event(Event {
                revision: Revision(2),
                changes,
                origin: None,
            })
        };
        assert!(rereads(&event(vec![Change::CausesChanged {}])));
        assert!(!rereads(&event(Vec::new())));
        assert!(!rereads(&Delivery::Reset));
        assert!(rereads(&Delivery::Snapshot(Snapshot {
            revision: Revision(1),
            state: Arc::new(State::default()),
        })));
    }

    #[test]
    fn reply_older_than_the_cache_is_dropped() {
        let mut cache = CausesCache::default();
        assert!(cache.view().causes.is_empty());

        assert!(cache.accept(Revision(5), view("a")));
        assert_eq!(cache.view(), &view("a"));
        // Чтение, начатое раньше, вернулось позже: кэш остаётся на новом ответе.
        assert!(!cache.accept(Revision(4), view("old")));
        assert_eq!(cache.view(), &view("a"));
        // Тот же ответ на новой ревизии окно не будит, но ревизию кэша двигает.
        assert!(!cache.accept(Revision(7), view("a")));
        assert!(!cache.accept(Revision(6), view("late")));
        // Причины сняты: пустой ответ новее кэша принимается.
        assert!(cache.accept(Revision(7), view("b")));
        assert!(cache.accept(
            Revision(8),
            CausesView {
                causes: Vec::new(),
                attention: Vec::new(),
            }
        ));
        assert!(cache.view().causes.is_empty());
    }
}
