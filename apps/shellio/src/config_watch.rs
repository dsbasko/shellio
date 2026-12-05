//! Общее наблюдение файла конфигурации профиля (ADR-0018, «Уточнено в P1.8 (планирование):
//! настройки», «Файл-ссылка» и «Служба и общее наблюдение»).
//!
//! Служба передаёт каталог конфигурации, имя своего файла и сигнал своей очереди. Поток наблюдения
//! следит за ближайшим существующим каталогом пути к файлу, а если файл — символическая ссылка, то и
//! за каталогом каждой её цели. Событие, касающееся этих имён, после объединения будит очередь.
//! После каждой постановки наблюдения очередь будится сразу: файл мог измениться, пока наблюдения
//! не было.

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use notify::{RecommendedWatcher, RecursiveMode, Watcher};

/// Объединение событий наблюдения: правка редактора даёт несколько событий подряд.
pub const WATCH_DEBOUNCE: Duration = Duration::from_millis(100);

/// Предел цепочки ссылок: дальше цепочка считается петлёй.
const MAX_HOPS: usize = 40;

/// Сигнал потоку наблюдения.
enum Signal {
    Event(notify::Result<notify::Event>),
    Stop,
}

/// Наблюдение файла конфигурации. Брошенное наблюдение останавливает свой поток.
#[derive(Debug)]
pub struct ConfigWatch {
    signals: mpsc::Sender<Signal>,
}

impl ConfigWatch {
    /// Наблюдать файл `file_name` каталога `config_dir`. `wake` будит очередь службы и отвечает,
    /// жива ли она: `false` останавливает наблюдение. Старт ввода-вывода не делает: постановка
    /// наблюдения идёт в потоке, регистрация FSEvents под нагрузкой длится десятки секунд.
    pub fn start(
        config_dir: PathBuf,
        file_name: &str,
        wake: impl FnMut() -> bool + Send + 'static,
    ) -> Self {
        Self::spawn(config_dir, file_name, wake, |events| {
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                let _ = events.send(Signal::Event(event));
            })
            .ok()
        })
    }

    fn spawn<B: Backend>(
        config_dir: PathBuf,
        file_name: &str,
        mut wake: impl FnMut() -> bool + Send + 'static,
        backend: impl FnOnce(mpsc::Sender<Signal>) -> Option<B> + Send + 'static,
    ) -> Self {
        let (signals, received) = mpsc::channel();
        let events = signals.clone();
        let stem = Path::new(file_name)
            .file_stem()
            .unwrap_or(OsStr::new(file_name))
            .to_string_lossy()
            .into_owned();
        let file = config_dir.join(file_name);
        let spawned = thread::Builder::new()
            .name(format!("shellio-{stem}-watch"))
            .spawn(move || {
                // Без наблюдения файл применяется командой перечитывания службы.
                let Some(mut backend) = backend(events) else {
                    return;
                };
                observe(&mut backend, &received, &file, &mut wake);
            });
        drop(spawned);
        Self { signals }
    }
}

impl Drop for ConfigWatch {
    fn drop(&mut self) {
        let _ = self.signals.send(Signal::Stop);
    }
}

/// Постановка наблюдения за каталогом без рекурсии.
trait Backend: Send + 'static {
    fn add(&mut self, dir: &Path) -> bool;
    fn remove(&mut self, dir: &Path);
}

impl Backend for RecommendedWatcher {
    fn add(&mut self, dir: &Path) -> bool {
        self.watch(dir, RecursiveMode::NonRecursive).is_ok()
    }

    fn remove(&mut self, dir: &Path) {
        let _ = self.unwatch(dir);
    }
}

/// Цикл потока наблюдения: постановка, первое пробуждение, затем события до остановки.
fn observe(
    backend: &mut impl Backend,
    signals: &mpsc::Receiver<Signal>,
    file: &Path,
    wake: &mut impl FnMut() -> bool,
) {
    let mut place = settle(backend, Place::default(), file);
    if !wake() {
        return;
    }
    loop {
        match signals.recv() {
            Ok(Signal::Event(event)) if place.concerns(&event) => {}
            Ok(Signal::Event(_)) => continue,
            Ok(Signal::Stop) | Err(mpsc::RecvError) => return,
        }
        // Чужие события срок не продлевают: соседний `state.db-wal` не откладывает перечитывание.
        let mut deadline = Instant::now() + WATCH_DEBOUNCE;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match signals.recv_timeout(left) {
                Ok(Signal::Event(event)) => {
                    if place.concerns(&event) {
                        deadline = Instant::now() + WATCH_DEBOUNCE;
                    }
                }
                Ok(Signal::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(mpsc::RecvTimeoutError::Timeout) => break,
            }
        }
        // Ссылка могла смениться, каталог — появиться: наблюдение переносится до перечитывания.
        place = settle(backend, place, file);
        if !wake() {
            return;
        }
    }
}

/// Цепочка пути файла конфигурации: сам путь, затем цель каждой символической ссылки по порядку.
/// Относительная цель отсчитывается от каталога ссылки. Последний элемент — путь, который читается
/// и пишется; его может не быть (ссылка в никуда). Цепочка длиннее предела обрывается.
pub fn link_chain(file: &Path) -> Vec<PathBuf> {
    let mut chain = vec![file.to_owned()];
    while chain.len() <= MAX_HOPS {
        let Some(last) = chain.last() else { break };
        let Ok(target) = fs::read_link(last) else {
            break;
        };
        let next = match last.parent() {
            Some(dir) => dir.join(target),
            None => target,
        };
        chain.push(next);
    }
    chain
}

/// Что наблюдается: каталоги и имена, событие о которых касается файла.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Place {
    dirs: BTreeSet<PathBuf>,
    names: BTreeSet<OsString>,
}

impl Place {
    /// Нужное наблюдение по текущему состоянию файловой системы. Для каждого звена цепочки ссылок —
    /// ближайший существующий каталог его пути и имена этого пути: изменение звена, появление его
    /// каталога и замена ссылки касаются файла. Пока каталога звена нет, наблюдается его предок, и
    /// соседние записи предка (например `state.db` изолированного профиля) службу не будят.
    ///
    /// Каталог входит одним путём: FSEvents сводит пути к каноническому, и снятие одного из двух
    /// путей к одному каталогу (`config` и `config/../config`) сняло бы наблюдение с обоих.
    fn wanted(file: &Path) -> Self {
        let mut place = Self::default();
        let mut canonical = BTreeSet::new();
        for link in link_chain(file) {
            place.names.extend(link.iter().map(OsStr::to_owned));
            if let Some(dir) = link.parent().and_then(existing)
                && canonical.insert(fs::canonicalize(dir).unwrap_or_else(|_| dir.to_owned()))
            {
                place.dirs.insert(dir.to_owned());
            }
        }
        place
    }

    /// Событие наблюдения касается файла. Отказ наблюдения и событие без путей — тоже: после них
    /// состояние каталога неизвестно, файл перечитывается. Сравнение идёт по имени, а не по пути:
    /// FSEvents называет путь без ссылок (`/private/tmp/…` вместо `/tmp/…`).
    fn concerns(&self, event: &notify::Result<notify::Event>) -> bool {
        match event {
            Ok(event) if !event.paths.is_empty() => event.paths.iter().any(|path| {
                path.file_name()
                    .is_some_and(|name| self.names.contains(name))
            }),
            Ok(_) | Err(_) => true,
        }
    }
}

/// Ближайший существующий каталог от `dir` вверх: каталога конфигурации может ещё не быть.
fn existing(dir: &Path) -> Option<&Path> {
    dir.ancestors().find(|path| path.is_dir())
}

/// Перенести наблюдение на нужные каталоги и повторять, пока нужное не перестанет меняться:
/// каталог мог появиться, пока ставилось наблюдение за его предком, и события о нём не будет.
fn settle(backend: &mut impl Backend, mut place: Place, file: &Path) -> Place {
    loop {
        let next = retarget(backend, &place, file);
        if next == place {
            return place;
        }
        place = next;
    }
}

/// Один перенос: снять наблюдение с ненужных каталогов, поставить на новые. Каталог, постановка
/// на который не удалась, в наблюдаемые не входит, и следующий перенос пробует его снова.
fn retarget(backend: &mut impl Backend, watched: &Place, file: &Path) -> Place {
    let wanted = Place::wanted(file);
    for old in watched.dirs.difference(&wanted.dirs) {
        backend.remove(old);
    }
    let dirs = wanted
        .dirs
        .iter()
        .filter(|dir| watched.dirs.contains(*dir) || backend.add(dir))
        .cloned()
        .collect();
    Place {
        dirs,
        names: wanted.names,
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;
    use std::sync::{Arc, Mutex};

    use super::*;

    /// Крайний срок ожидания потока: ограничивает зависание, а не синхронизирует.
    const GUARD: Duration = Duration::from_secs(30);

    /// Наблюдение без FSEvents: каталоги записываются, события подаёт тест.
    #[derive(Clone, Default)]
    struct Fake(Arc<Mutex<BTreeSet<PathBuf>>>);

    impl Backend for Fake {
        fn add(&mut self, dir: &Path) -> bool {
            self.0.lock().unwrap().insert(dir.to_owned())
        }

        fn remove(&mut self, dir: &Path) {
            self.0.lock().unwrap().remove(dir);
        }
    }

    /// Наблюдение на подставном бэкенде: каждое пробуждение приносит наблюдаемые каталоги.
    struct Harness {
        watch: Option<ConfigWatch>,
        wakes: mpsc::Receiver<BTreeSet<PathBuf>>,
    }

    impl Harness {
        fn start(config_dir: &Path, file_name: &str) -> Self {
            let fake = Fake::default();
            let seen = fake.clone();
            let (woke, wakes) = mpsc::channel();
            let watch = ConfigWatch::spawn(
                config_dir.to_owned(),
                file_name,
                move || woke.send(seen.0.lock().unwrap().clone()).is_ok(),
                move |_| Some(fake),
            );
            Self {
                watch: Some(watch),
                wakes,
            }
        }

        /// Каталоги при следующем пробуждении.
        fn woke(&self) -> BTreeSet<PathBuf> {
            self.wakes
                .recv_timeout(GUARD)
                .expect("наблюдение не разбудило очередь до крайнего срока")
        }

        fn event(&self, path: &Path) {
            let event = notify::Event::new(notify::EventKind::Any).add_path(path.to_owned());
            self.send(Signal::Event(Ok(event)));
        }

        fn send(&self, signal: Signal) {
            self.watch.as_ref().unwrap().signals.send(signal).unwrap();
        }
    }

    fn dirs<const N: usize>(paths: [&Path; N]) -> BTreeSet<PathBuf> {
        paths.into_iter().map(Path::to_owned).collect()
    }

    fn root() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    #[test]
    fn watch_events_concern_only_the_file_and_the_way_to_it() {
        let place = Place::wanted(Path::new("/tmp/shellio-x/state/config/keymap.toml"));
        let event = |path: &str| -> notify::Result<notify::Event> {
            Ok(notify::Event::new(notify::EventKind::Any).add_path(PathBuf::from(path)))
        };
        for path in [
            "/private/tmp/shellio-x/state/config/keymap.toml",
            "/private/tmp/shellio-x/state/config",
            "/private/tmp/shellio-x/state",
        ] {
            assert!(place.concerns(&event(path)), "{path}");
        }
        for path in [
            "/private/tmp/shellio-x/state/state.db",
            "/private/tmp/shellio-x/state/state.db-wal",
            "/private/tmp/shellio-x/state/config/settings.toml",
            "/private/tmp/shellio-x/state/config/keymap.toml.swp",
        ] {
            assert!(!place.concerns(&event(path)), "{path}");
        }
        assert!(place.concerns(&Ok(notify::Event::new(notify::EventKind::Any))));
        assert!(place.concerns(&Err(notify::Error::generic("сбой"))));
    }

    /// Каталога конфигурации нет: наблюдается предок, появление каталога переносит наблюдение на
    /// него, чужие события предка очередь не будят.
    #[test]
    fn late_directory_moves_the_watch_and_foreign_names_are_ignored() {
        let root = root();
        let state = root.path().join("state");
        let config = state.join("config");
        fs::create_dir(&state).unwrap();
        let harness = Harness::start(&config, "settings.toml");
        assert_eq!(harness.woke(), dirs([state.as_path()]));

        harness.event(&state.join("state.db-wal"));
        harness.event(&config.join("keymap.toml"));
        fs::create_dir(&config).unwrap();
        harness.event(&config);
        // Первое пробуждение после чужих событий — уже по появлению каталога.
        assert_eq!(harness.woke(), dirs([config.as_path()]));

        fs::write(config.join("settings.toml"), "").unwrap();
        harness.event(&config.join("settings.toml"));
        assert_eq!(harness.woke(), dirs([config.as_path()]));
    }

    /// Файл-ссылка: наблюдаются и каталог ссылки, и каталог цели; правка цели будит очередь,
    /// замена ссылки переносит наблюдение на каталог новой цели.
    #[test]
    fn symlinked_file_watches_the_target_and_follows_a_replaced_link() {
        let root = root();
        let config = root.path().join("config");
        let first = root.path().join("dotfiles");
        let second = root.path().join("other");
        for dir in [&config, &first, &second] {
            fs::create_dir(dir).unwrap();
        }
        fs::write(first.join("real.toml"), "").unwrap();
        fs::write(second.join("next.toml"), "").unwrap();
        let link = config.join("settings.toml");
        symlink(first.join("real.toml"), &link).unwrap();

        let harness = Harness::start(&config, "settings.toml");
        assert_eq!(harness.woke(), dirs([config.as_path(), first.as_path()]));

        // Правка цели: событие приходит из каталога цели под её именем.
        harness.event(&first.join("real.toml"));
        assert_eq!(harness.woke(), dirs([config.as_path(), first.as_path()]));

        // Чужое имя каталога цели очередь не будит: следующее пробуждение — от замены ссылки.
        harness.event(&first.join("notes.md"));
        fs::remove_file(&link).unwrap();
        symlink(second.join("next.toml"), &link).unwrap();
        harness.event(&link);
        assert_eq!(harness.woke(), dirs([config.as_path(), second.as_path()]));

        harness.event(&second.join("next.toml"));
        assert_eq!(harness.woke(), dirs([config.as_path(), second.as_path()]));
        // Старая цель больше не касается файла.
        harness.event(&first.join("real.toml"));
        harness.event(&link);
        assert_eq!(harness.woke(), dirs([config.as_path(), second.as_path()]));
    }

    /// Относительная цель отсчитывается от каталога ссылки, цепочка ссылок наблюдается целиком.
    #[test]
    fn relative_link_chain_is_followed_hop_by_hop() {
        let root = root();
        let config = root.path().join("config");
        let middle = root.path().join("middle");
        let real = root.path().join("real");
        for dir in [&config, &middle, &real] {
            fs::create_dir(dir).unwrap();
        }
        fs::write(real.join("keymap.toml"), "").unwrap();
        symlink("../real/keymap.toml", middle.join("hop.toml")).unwrap();
        symlink("../middle/hop.toml", config.join("keymap.toml")).unwrap();

        let chain = link_chain(&config.join("keymap.toml"));
        assert_eq!(chain.len(), 3);
        assert_eq!(
            chain[2].canonicalize().unwrap(),
            real.join("keymap.toml").canonicalize().unwrap()
        );
        let place = Place::wanted(&config.join("keymap.toml"));
        assert_eq!(place.dirs.len(), 3);
        assert!(place.names.contains(OsStr::new("hop.toml")));
    }

    /// Цель ссылки в том же каталоге другим путём: каталог наблюдается одним путём, и замена ссылки
    /// файлом наблюдение с него не снимает.
    #[test]
    fn link_to_the_same_directory_by_another_path_is_watched_once() {
        let root = root();
        let config = root.path().join("config");
        fs::create_dir(&config).unwrap();
        fs::write(config.join("real.toml"), "").unwrap();
        symlink("../config/real.toml", config.join("keymap.toml")).unwrap();

        let watched = Place::wanted(&config.join("keymap.toml"));
        assert_eq!(watched.dirs, BTreeSet::from([config.clone()]));

        let fake = Fake::default();
        let mut backend = fake.clone();
        let watched = settle(&mut backend, Place::default(), &config.join("keymap.toml"));
        fs::remove_file(config.join("keymap.toml")).unwrap();
        fs::write(config.join("keymap.toml"), "").unwrap();
        let replaced = settle(&mut backend, watched, &config.join("keymap.toml"));
        assert_eq!(replaced.dirs, BTreeSet::from([config.clone()]));
        assert_eq!(*fake.0.lock().unwrap(), BTreeSet::from([config]));
    }

    /// Ссылка в никуда: наблюдается ближайший существующий каталог пути цели, появление цели будит
    /// очередь, а появление каталога цели переносит наблюдение на него.
    #[test]
    fn dangling_link_waits_for_its_target() {
        let root = root();
        let config = root.path().join("config");
        let away = root.path().join("away");
        fs::create_dir(&config).unwrap();
        let target = away.join("settings.toml");
        symlink(&target, config.join("settings.toml")).unwrap();
        assert_eq!(
            link_chain(&config.join("settings.toml")).last(),
            Some(&target)
        );

        let harness = Harness::start(&config, "settings.toml");
        assert_eq!(harness.woke(), dirs([config.as_path(), root.path()]));

        fs::create_dir(&away).unwrap();
        harness.event(&away);
        assert_eq!(harness.woke(), dirs([config.as_path(), away.as_path()]));

        fs::write(&target, "").unwrap();
        harness.event(&target);
        assert_eq!(harness.woke(), dirs([config.as_path(), away.as_path()]));
    }

    /// Петля ссылок не вешает поток: цепочка обрывается пределом.
    #[test]
    fn link_loop_is_cut() {
        let root = root();
        let a = root.path().join("a.toml");
        let b = root.path().join("b.toml");
        symlink(&b, &a).unwrap();
        symlink(&a, &b).unwrap();
        assert_eq!(link_chain(&a).len(), MAX_HOPS + 1);
    }

    /// Брошенное наблюдение останавливает поток; уснувшая очередь — тоже.
    #[test]
    fn dropping_the_watch_or_the_queue_stops_the_thread() {
        let root = root();
        let mut harness = Harness::start(root.path(), "settings.toml");
        harness.woke();
        drop(harness.watch.take());
        // Поток вышел и уронил сигнал очереди вместе с отправителем пробуждений.
        assert_eq!(
            harness.wakes.recv_timeout(GUARD),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );

        let (woke, wakes) = mpsc::channel::<()>();
        let mut alive = true;
        let watch = ConfigWatch::spawn(
            root.path().to_owned(),
            "settings.toml",
            move || {
                let _ = woke.send(());
                std::mem::take(&mut alive)
            },
            |_| Some(Fake::default()),
        );
        wakes.recv_timeout(GUARD).unwrap();
        watch
            .signals
            .send(Signal::Event(Err(notify::Error::generic("сбой"))))
            .unwrap();
        wakes.recv_timeout(GUARD).unwrap();
        assert_eq!(
            wakes.recv_timeout(GUARD),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
    }
}
