//! Запросы тела к хосту: команда своей панели, открытие панели любого плагина, намерение из
//! закрытого списка и sheet окна.

use std::fmt;
use std::rc::Rc;

use serde_json::Value;
use shellio_appkit::SheetContent;
use shellio_plugin_api::{Composition, Intent, Refusal};

/// Запрос тела. Хост превращает его в `panel.command` панели тела или в `panel.open` с её рабочей
/// областью.
#[derive(Clone, Debug, PartialEq)]
pub enum PanelRequest {
    /// Действие манифеста своего плагина: полное имя и `args` объектом JSON.
    Command { name: String, args: Value },
    /// Открыть панель плагина `plugin` с контекстом `args`.
    Open { plugin: String, args: Option<Value> },
    /// Намерение закрытого списка: `args` — поля его команды объектом JSON. Хост привязывает его к
    /// воркспейсу панели в момент вызова и сам выбирает область.
    Intent { intent: Intent, args: Value },
}

/// Ответ вида на действие манифеста, вызванное клавишей ([`crate::PluginView::key`]).
#[derive(Clone, Debug, PartialEq)]
pub enum KeyAnswer {
    /// Запрос хосту вместо `panel.command`: область и цель проверяет хост, квитанция клавиши
    /// пишется под именем действия.
    Request(PanelRequest),
    /// Вид исполнил действие сам, запроса нет.
    Local,
    /// Вид сам отправил запрос через [`PanelSink`]: исход получает его обратный вызов, квитанцию
    /// клавиши хост пишет по исходу этого запроса под именем действия.
    Sent,
    /// К строке под курсором действие не относится.
    NotApplicable,
}

/// Значение успешного запроса.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Запрос исполнен, значения для вида нет.
    Done,
    /// Состав намерения с `preview`.
    Composition(Composition),
}

/// Исход запроса на главном потоке: значение или отказ, ранний `busy` — тоже отказ. Хост вызывает
/// его, только если тело живо и запрос у тела последний.
pub type Done = Box<dyn FnOnce(Result<Answer, Refusal>)>;

/// Исход sheet окна, который открыло тело ([`PanelSink::open_sheet`]). Хост отдаёт его методом
/// [`crate::PluginView::sheet`], а не исходом запроса: последний запрос тела его не вытесняет.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetEvent {
    /// Нажата кнопка подвала номер `n` с нуля: sheet уже закрыт.
    Action(usize),
    /// Sheet закрыт без действия: `Esc`, закрытие окна, другой sheet, уход панели из вида.
    Dismissed,
}

/// Отправитель запросов тела. Отправка не ждёт актора.
#[derive(Clone)]
pub struct PanelSink {
    send: Rc<dyn Fn(PanelRequest, Done)>,
    sheet: Option<Rc<dyn Fn(SheetContent)>>,
}

impl PanelSink {
    /// Отправитель хоста: `send` получает запрос и исход на главном потоке. Sheet окна такой
    /// отправитель не открывает ([`PanelSink::with_sheet`]).
    pub fn new(send: impl Fn(PanelRequest, Done) + 'static) -> Self {
        Self {
            send: Rc::new(send),
            sheet: None,
        }
    }

    /// Тот же отправитель, который открывает sheet окна от имени тела: `open` получает состав на
    /// главном потоке, исход sheet хост отдаёт телу [`SheetEvent`].
    #[must_use]
    pub fn with_sheet(self, open: impl Fn(SheetContent) + 'static) -> Self {
        Self {
            sheet: Some(Rc::new(open)),
            ..self
        }
    }

    pub fn send(&self, request: PanelRequest, done: Done) {
        (self.send)(request, done);
    }

    /// Открывает sheet окна с составом `content` вместо открытого sheet этого тела. `false` —
    /// хост sheet от тела не принимает: исхода не будет.
    pub fn open_sheet(&self, content: SheetContent) -> bool {
        let Some(open) = &self.sheet else {
            return false;
        };
        open(content);
        true
    }
}

impl fmt::Debug for PanelSink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PanelSink").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use serde_json::json;

    use super::*;

    #[test]
    fn sink_hands_the_request_and_its_outcome_to_the_host() {
        let inbox = Rc::new(RefCell::new(Vec::<(PanelRequest, Done)>::new()));
        let sink = PanelSink::new({
            let inbox = Rc::clone(&inbox);
            move |request, done| inbox.borrow_mut().push((request, done))
        });
        let outcomes = Rc::new(RefCell::new(Vec::new()));
        let record = |outcomes: &Rc<RefCell<Vec<Result<Answer, String>>>>| -> Done {
            let outcomes = Rc::clone(outcomes);
            Box::new(move |outcome| {
                outcomes
                    .borrow_mut()
                    .push(outcome.map_err(|refusal| refusal.reason));
            })
        };

        let command = PanelRequest::Command {
            name: "demo.set".into(),
            args: json!({"value": "a"}),
        };
        let open = PanelRequest::Open {
            plugin: "terminal".into(),
            args: None,
        };
        sink.send(command.clone(), record(&outcomes));
        sink.clone().send(open.clone(), record(&outcomes));
        assert!(outcomes.borrow().is_empty(), "отправка не ждёт исхода");

        let mut sent = inbox.borrow_mut().drain(..).collect::<Vec<_>>();
        assert_eq!(sent.len(), 2);
        let (second, refuse) = sent.remove(1);
        let (first, accept) = sent.remove(0);
        assert_eq!((first, second), (command, open));
        let composition = Composition::Set {
            ready: vec!["a".to_owned()],
            refused: Vec::new(),
        };
        accept(Ok(Answer::Composition(composition.clone())));
        refuse(Err(Refusal::new("plugin", "busy", "ядро занято")));
        assert_eq!(
            *outcomes.borrow(),
            [Ok(Answer::Composition(composition)), Err("busy".to_owned())]
        );
    }

    #[test]
    fn sheet_goes_to_the_host_only_when_it_accepts_sheets() {
        let content = SheetContent {
            ck: "projects.remove".into(),
            icon: None,
            title: "Убрать".into(),
            sub: None,
            note: None,
            width: None,
            body: shellio_appkit::SheetBodyContent::Blank(0.0),
            buttons: Vec::new(),
        };
        let plain = PanelSink::new(|_, _| {});
        assert!(
            !plain.open_sheet(content.clone()),
            "без хоста sheet не открыт"
        );

        let opened = Rc::new(RefCell::new(Vec::new()));
        let sink = plain.with_sheet({
            let opened = Rc::clone(&opened);
            move |content| opened.borrow_mut().push(content)
        });
        assert!(sink.clone().open_sheet(content.clone()));
        assert_eq!(*opened.borrow(), [content]);
    }
}
