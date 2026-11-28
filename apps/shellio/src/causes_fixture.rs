//! Поставщик причин из фикстуры профиля (ADR-0025, «Уточнено в P1.7 (планирование)», «Фикстура
//! причин»): файл `<каталог состояния>/fixtures/causes.json` читается при старте владельца вне
//! главного потока и только при явном каталоге состояния. Служебные `causes set|clear` того же
//! поставщика принимает сервер управления.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use shellio_core::{Cause, CausesFile};

/// Путь фикстуры относительно каталога состояния.
pub const FIXTURE: &str = "fixtures/causes.json";

/// Итог чтения фикстуры: причины и строка диагностики владельца для неверного файла.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Loaded {
    pub causes: Vec<Cause>,
    pub diagnostic: Option<String>,
}

/// Путь фикстуры профиля.
pub fn path(state_dir: &Path) -> PathBuf {
    state_dir.join(FIXTURE)
}

/// Прочитать фикстуру каталога `state_dir`. При неявном профиле файл не читается, даже
/// корректный. Нет файла — пустой источник; неверный или нечитаемый — пустой источник и
/// диагностика, а не отказ запуска.
pub fn load(state_dir: &Path, explicit: bool) -> Loaded {
    if !explicit {
        return Loaded::default();
    }
    let path = path(state_dir);
    let refused = |reason: String| Loaded {
        causes: Vec::new(),
        diagnostic: Some(format!(
            "shellio: фикстура причин {} не принята: {reason}",
            path.display()
        )),
    };
    match std::fs::read_to_string(&path) {
        Ok(text) => match CausesFile::parse(&text) {
            Ok(causes) => Loaded {
                causes,
                diagnostic: None,
            },
            Err(reason) => refused(reason),
        },
        Err(error) if error.kind() == ErrorKind::NotFound => Loaded::default(),
        Err(error) => refused(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use shellio_core::{CauseKind, ProjectId};

    use super::*;

    const PROJECT: &str = "00000000-0000-0000-0000-000000000007";

    fn state() -> tempfile::TempDir {
        tempfile::Builder::new()
            .prefix("shellio-")
            .tempdir_in("/tmp")
            .unwrap()
    }

    fn write(dir: &Path, text: &str) {
        fs::create_dir_all(dir.join("fixtures")).unwrap();
        fs::write(path(dir), text).unwrap();
    }

    fn good() -> String {
        format!(
            r#"{{"causes":[{{"id":"w","kind":"agent_waiting","project":"{PROJECT}","title":"ждёт"}}]}}"#
        )
    }

    #[test]
    fn explicit_profile_reads_the_fixture() {
        let dir = state();
        write(dir.path(), &good());
        let loaded = load(dir.path(), true);
        assert_eq!(loaded.diagnostic, None);
        assert_eq!(
            loaded.causes,
            vec![Cause {
                id: "w".into(),
                kind: CauseKind::AgentWaiting,
                project: PROJECT.parse::<ProjectId>().unwrap(),
                title: "ждёт".into(),
                related: Vec::new(),
            }]
        );
    }

    #[test]
    fn implicit_profile_ignores_even_a_valid_fixture() {
        let dir = state();
        write(dir.path(), &good());
        assert_eq!(load(dir.path(), false), Loaded::default());
        write(dir.path(), "не JSON");
        assert_eq!(load(dir.path(), false), Loaded::default());
    }

    #[test]
    fn missing_fixture_is_an_empty_source() {
        let dir = state();
        assert_eq!(load(dir.path(), true), Loaded::default());
    }

    #[test]
    fn invalid_fixture_gives_diagnostic_and_empty_source() {
        let dir = state();
        write(dir.path(), r#"{"causes":[{"id":"x"}]}"#);
        let loaded = load(dir.path(), true);
        assert!(loaded.causes.is_empty());
        let diagnostic = loaded.diagnostic.unwrap();
        assert!(
            diagnostic.starts_with("shellio: фикстура причин ")
                && diagnostic.contains("fixtures/causes.json не принята"),
            "{diagnostic}"
        );
        fs::remove_file(path(dir.path())).unwrap();
        fs::create_dir(path(dir.path())).unwrap();
        assert!(
            load(dir.path(), true).diagnostic.is_some(),
            "каталог вместо файла"
        );
    }
}
