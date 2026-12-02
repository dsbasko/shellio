//! Аргументы запуска: режим процесса, исходящий `launch` второго запуска, разбор аргументов
//! владельцем, открытие папок и тексты квитанции (ADR-0006).
//!
//! С P1.3 `--gallery` выбирает режим окна процесса, который станет владельцем. С P1.7 путь
//! открывается действием `folder.open`, как папка, перетащенная в окно (ADR-0006, «Уточнено в P1.7
//! (планирование)»).

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::json;
use shellio_control::{Activation, Launch, LaunchReceipt, OpenedArg, RefuseReason, RefusedArg};
use shellio_core::{
    Command, CommandValue, CoreError, CoreHandle, ProjectOpenOutcome, Query, Reply, ReplyValue,
    TreeScope, WorkspaceId,
};
use shellio_store::{Profile, ProfileError};

/// Флаг самопроверки бандла P0.1.
pub const SELF_CHECK: &str = "--self-check";

/// Флаг режима галереи компонентов (P1.3).
pub const GALLERY: &str = "--gallery";

/// Режим окна владельца. Его задают аргументы процесса, взявшего блокировку, и до выхода
/// процесса он не меняется.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WindowMode {
    /// Обычное содержимое окна.
    #[default]
    Normal,
    /// Галерея компонентов.
    Gallery,
}

impl WindowMode {
    /// Имя режима в строке готовности и в `ui.window`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Gallery => "gallery",
        }
    }
}

/// Аргументы владельца или второго запуска: флаг режима отдельно от остальных.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Run {
    /// Аргументы без флага режима.
    pub args: Vec<OsString>,
    /// Режим окна, если процесс станет владельцем.
    pub window: WindowMode,
}

impl Run {
    /// Кадр `launch`, который второй запуск пересылает владельцу: флаг режима снова среди
    /// аргументов, чтобы владелец ответил на него отказом. Собственный `launch` владельца идёт без
    /// флага.
    pub fn forwarded(&self, own: &Launch) -> Launch {
        match self.window {
            WindowMode::Normal => own.clone(),
            WindowMode::Gallery => Launch {
                args: std::iter::once(GALLERY.to_owned())
                    .chain(own.args.iter().cloned())
                    .collect(),
                cwd: own.cwd.clone(),
            },
        }
    }
}

/// Что делает процесс по своим аргументам.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Самопроверка: до профиля, блокировки и хранилища.
    SelfCheck,
    /// Владелец или второй запуск.
    Run(Run),
    /// Ошибка использования, код 2.
    Usage(String),
}

/// Режим по аргументам без имени программы. `--self-check` допустим только один,
/// `--gallery` в любом месте и любое число раз выбирает галерею.
pub fn mode(args: Vec<OsString>) -> Mode {
    if args.iter().any(|arg| arg == SELF_CHECK) {
        return if args.len() == 1 {
            Mode::SelfCheck
        } else {
            Mode::Usage(format!("{SELF_CHECK} не сочетается с другими аргументами"))
        };
    }
    let (flags, args): (Vec<_>, Vec<_>) = args.into_iter().partition(|arg| arg == GALLERY);
    let window = if flags.is_empty() {
        WindowMode::Normal
    } else {
        WindowMode::Gallery
    };
    Mode::Run(Run { args, window })
}

/// Отказ галерее на профиле по умолчанию: текст ошибки использования, код 2. Проверка идёт после
/// вычисления профиля и до каталога состояния, блокировки и AppKit. Невычисленный профиль здесь
/// не отказ: его отвергает старт владельца прежним отказом.
pub fn gallery_refusal(
    window: WindowMode,
    profile: &Result<Profile, ProfileError>,
) -> Option<String> {
    match (window, profile) {
        (WindowMode::Gallery, Ok(profile)) if !profile.is_explicit() => Some(format!(
            "{GALLERY}: галерея запускается только на отдельном профиле, задайте SHELLIO_STATE_DIR"
        )),
        _ => None,
    }
}

/// Аргументы для владельца и отказы, поставленные локально.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outgoing {
    /// Кадр `launch`: флаги как есть, пути абсолютные.
    pub launch: Launch,
    /// Аргументы, которые владельцу не отправляются: `arg_not_utf8`.
    pub local: Vec<RefusedArg>,
}

/// Флаг или пустой аргумент: путём не считается.
fn is_flag(arg: &str) -> bool {
    arg.is_empty() || arg.starts_with('-')
}

/// Собрать `launch` из аргументов процесса и его рабочего каталога `cwd`.
///
/// Флаг уходит как есть, путь — абсолютным от `cwd` без разрешения ссылок и `..`. Аргумент
/// не в UTF-8 и путь, который становится не UTF-8 вместе с `cwd`, получают локальный отказ
/// `arg_not_utf8`. Рабочий каталог не в UTF-8 уходит с заменой символов: путей от него
/// владелец не получает.
pub fn outgoing(args: Vec<OsString>, cwd: &Path) -> Outgoing {
    let mut sent = Vec::new();
    let mut local = Vec::new();
    for arg in args {
        let refused = match arg.into_string() {
            Ok(arg) if is_flag(&arg) => {
                sent.push(arg);
                continue;
            }
            Ok(arg) => match absolute(cwd, &arg).into_os_string().into_string() {
                Ok(path) => {
                    sent.push(path);
                    continue;
                }
                Err(_) => arg,
            },
            Err(raw) => raw.to_string_lossy().into_owned(),
        };
        local.push(RefusedArg {
            arg: refused,
            reason: RefuseReason::ArgNotUtf8,
        });
    }
    Outgoing {
        launch: Launch {
            args: sent,
            cwd: PathBuf::from(cwd.to_string_lossy().into_owned()),
        },
        local,
    }
}

/// Собрать `launch` по результату чтения рабочего каталога. Каталог нужен только
/// относительным путям: если он не прочитан, запуск без них уходит с `cwd` `/`, а с ними —
/// отказ старта с причиной.
pub fn outgoing_from(args: Vec<OsString>, cwd: io::Result<PathBuf>) -> Result<Outgoing, String> {
    let error = match cwd {
        Ok(cwd) => return Ok(outgoing(args, &cwd)),
        Err(error) => error,
    };
    let relative = args.iter().any(|arg| {
        arg.to_str()
            .is_some_and(|arg| !is_flag(arg) && Path::new(arg).is_relative())
    });
    if relative {
        return Err(format!(
            "рабочий каталог не прочитан, относительный путь не передать: {error}"
        ));
    }
    Ok(outgoing(args, Path::new("/")))
}

/// Путь `arg` от `cwd`: `.` и повторные разделители убраны, `..` и ссылки остаются.
fn absolute(cwd: &Path, arg: &str) -> PathBuf {
    let joined = cwd.join(arg);
    // От абсолютного пути `absolute` текущий каталог не читает и не отказывает.
    std::path::absolute(&joined).unwrap_or(joined)
}

/// Аргумент `launch` в разборе владельца.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Arg {
    /// Отказ без обращения к ядру: флаг или `--gallery`.
    Refused(RefusedArg),
    /// Путь для `folder.open`: абсолютный от `cwd` второго запуска.
    Folder(String),
}

/// Разбор каждого аргумента `launch` без ввода-вывода: флаги получают отказ, пути идут в
/// `folder.open`, который сам разрешает корень вне главного потока.
pub fn classify(launch: &Launch) -> Vec<Arg> {
    launch
        .args
        .iter()
        .map(|arg| {
            // Режим окна выбирают только аргументы процесса, взявшего блокировку.
            let reason = if arg == GALLERY {
                RefuseReason::GalleryNotAtStart
            } else if is_flag(arg) {
                RefuseReason::UnknownArgument
            } else {
                return Arg::Folder(absolute(&launch.cwd, arg).display().to_string());
            };
            Arg::Refused(RefusedArg {
                arg: arg.clone(),
                reason,
            })
        })
        .collect()
}

/// Ответы папок одной группы: воркспейс, активный на приёме группы, и ответ ядра каждой папки по
/// порядку аргументов.
#[derive(Debug)]
pub struct FolderReplies {
    /// Целевой воркспейс группы. `None` — активного воркспейса не было.
    pub workspace: Option<WorkspaceId>,
    pub replies: Vec<(String, Result<Reply, CoreError>)>,
}

/// Открыть папки `paths` по одной действием `folder.open` в области всех воркспейсов. Целевой
/// воркспейс — активный на приёме всей группы: папка, открытая в другом воркспейсе, цель следующих
/// не меняет. Окно остаётся на последней открытой папке.
pub async fn open_folder_replies(core: &CoreHandle, paths: Vec<String>) -> FolderReplies {
    if paths.is_empty() {
        return FolderReplies {
            workspace: None,
            replies: Vec::new(),
        };
    }
    let workspace = match core
        .query(Query::Tree {
            scope: TreeScope::All,
        })
        .await
    {
        Ok(reply) => match reply.value {
            ReplyValue::Tree(tree) => tree.active_workspace,
            _ => None,
        },
        Err(_) => None,
    };
    let mut replies = Vec::with_capacity(paths.len());
    for arg in paths {
        let command = Command::FolderOpen {
            path: PathBuf::from(&arg),
            workspace,
        };
        let reply = core.request(command).await;
        replies.push((arg, reply));
    }
    FolderReplies { workspace, replies }
}

/// Папки группы, которые открытие не довело до рабочей области и которые разбирает окно: убранный
/// проект другого воркспейса (`choice_required`), проект удалённого воркспейса
/// (`workspace_deleted`) и папка, которой нет (`folder_missing`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unresolved {
    /// Целевой воркспейс группы: форма предложений строится для него.
    pub workspace: WorkspaceId,
    /// Путь аргумента и ответ `folder.open` по порядку аргументов.
    pub folders: Vec<(PathBuf, CommandValue)>,
}

/// Неразрешённые папки группы. `None` — таких нет или у группы нет целевого воркспейса.
pub fn unresolved(replies: &FolderReplies) -> Option<Unresolved> {
    let workspace = replies.workspace?;
    let folders: Vec<_> = replies
        .replies
        .iter()
        .filter_map(|(arg, reply)| match &reply.as_ref().ok()?.value {
            ReplyValue::Command(
                value @ CommandValue::ProjectOpened {
                    outcome:
                        ProjectOpenOutcome::ChoiceRequired
                        | ProjectOpenOutcome::WorkspaceDeleted
                        | ProjectOpenOutcome::FolderMissing,
                    ..
                },
            ) => Some((PathBuf::from(arg), value.clone())),
            _ => None,
        })
        .collect();
    (!folders.is_empty()).then_some(Unresolved { workspace, folders })
}

/// Исход каждой папки группы для квитанции запуска по порядку аргументов.
pub fn folder_outcomes(
    replies: Vec<(String, Result<Reply, CoreError>)>,
) -> Vec<Result<OpenedArg, RefusedArg>> {
    replies
        .into_iter()
        .map(|(arg, reply)| match reply {
            Ok(reply) => Ok(opened(arg, reply.value)),
            Err(error) => Err(RefusedArg {
                arg,
                reason: RefuseReason::of_core(&error),
            }),
        })
        .collect()
}

fn opened(arg: String, value: ReplyValue) -> OpenedArg {
    match value {
        ReplyValue::Command(CommandValue::ProjectOpened {
            project,
            workbench,
            outcome,
        }) => OpenedArg {
            arg,
            project,
            workbench,
            outcome,
        },
        // Ответ `folder.open` другой формы ядро не даёт.
        other => unreachable!("ответ folder.open другой формы: {other:?}"),
    }
}

/// Квитанция владельца: отказы разбора и исходы папок в порядке аргументов.
pub fn receipt(
    activation: Activation,
    args: Vec<Arg>,
    folders: Vec<Result<OpenedArg, RefusedArg>>,
) -> LaunchReceipt {
    let mut folders = folders.into_iter();
    let (mut refused, mut opened) = (Vec::new(), Vec::new());
    for arg in args {
        match arg {
            Arg::Refused(arg) => refused.push(arg),
            Arg::Folder(_) => match folders.next() {
                Some(Ok(arg)) => opened.push(arg),
                Some(Err(arg)) => refused.push(arg),
                None => {}
            },
        }
    }
    LaunchReceipt {
        activation,
        refused,
        opened,
    }
}

/// Строка отказанного аргумента: код причины и текст для человека.
pub fn refusal_line(refused: &RefusedArg) -> String {
    format!(
        "shellio: {}: {} — {}",
        refused.arg,
        refused.reason,
        refused.reason.message()
    )
}

/// Строка открытой папки: исход `folder.open`, проект и рабочая область.
pub fn opened_line(opened: &OpenedArg) -> String {
    let what = match opened.outcome {
        ProjectOpenOutcome::Created => "открыта новым проектом",
        ProjectOpenOutcome::Found | ProjectOpenOutcome::Opened => "проект открыт",
        ProjectOpenOutcome::NewWorkbench => "проект открыт в новой рабочей области",
        ProjectOpenOutcome::Restored => "проект возвращён в каталог и открыт",
        ProjectOpenOutcome::OtherWorkspace => "проект открыт в своём воркспейсе",
        ProjectOpenOutcome::ChoiceRequired => {
            "не открыта: проект убран в другом воркспейсе, выберите «вернуть там» или «перенести сюда»"
        }
        ProjectOpenOutcome::WorkspaceDeleted => "не открыта: проект в удалённом воркспейсе",
        ProjectOpenOutcome::FolderMissing => "не открыта: папки больше нет",
    };
    let outcome = serde_json::to_value(opened.outcome)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default();
    let mut line = format!(
        "shellio: {}: {outcome} — {what}, проект {}",
        opened.arg, opened.project
    );
    if let Some(workbench) = opened.workbench {
        line.push_str(&format!(", рабочая область {workbench}"));
    }
    line
}

/// Квитанция второго запуска: владелец, исход активации, каждая открытая папка и каждый
/// отказанный аргумент, сначала отказы владельца, затем локальные.
pub fn receipt_text(pid: u32, receipt: &LaunchReceipt, local: &[RefusedArg]) -> String {
    let activation = match receipt.activation {
        Activation::Requested => "активация запрошена",
        Activation::NoUi => "активации нет: владелец без UI",
    };
    let mut text = format!("shellio: запуск передан владельцу (pid {pid}), {activation}");
    for opened in &receipt.opened {
        text.push('\n');
        text.push_str(&opened_line(opened));
    }
    for refused in receipt.refused.iter().chain(local) {
        text.push('\n');
        text.push_str(&refusal_line(refused));
    }
    text
}

/// Строка журнала владельца об обработанном запуске: кадр `launch` и квитанция в JSON.
pub fn handled_line(launch: &Launch, receipt: &LaunchReceipt) -> String {
    format!(
        "shellio: запуск обработан {}",
        json!({ "launch": launch, "receipt": receipt })
    )
}

#[cfg(test)]
mod tests {
    use std::os::unix::ffi::OsStringExt;

    use super::*;

    fn os(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    fn run(args: &[&str], window: WindowMode) -> Mode {
        Mode::Run(Run {
            args: os(args),
            window,
        })
    }

    #[test]
    fn self_check_only_alone() {
        assert_eq!(mode(os(&["--self-check"])), Mode::SelfCheck);
        assert_eq!(mode(Vec::new()), run(&[], WindowMode::Normal));
        assert_eq!(
            mode(os(&["/a", "-x"])),
            run(&["/a", "-x"], WindowMode::Normal)
        );
        for args in [
            &["--self-check", "/a"][..],
            &["/a", "--self-check"],
            &["--self-check", "--gallery"],
            &["--gallery", "--self-check"],
        ] {
            assert!(matches!(mode(os(args)), Mode::Usage(text) if text.contains(SELF_CHECK)));
        }
    }

    #[test]
    fn gallery_flag_is_taken_apart_from_arguments() {
        assert_eq!(mode(os(&["--gallery"])), run(&[], WindowMode::Gallery));
        assert_eq!(
            mode(os(&["/a", "--gallery", "-x", "--gallery"])),
            run(&["/a", "-x"], WindowMode::Gallery)
        );
        assert_eq!(
            mode(os(&["--gallery=1", "--galleryx"])),
            run(&["--gallery=1", "--galleryx"], WindowMode::Normal),
            "только точное имя флага"
        );
        assert_eq!(WindowMode::Normal.as_str(), "normal");
        assert_eq!(WindowMode::Gallery.as_str(), "gallery");
    }

    #[test]
    fn second_launch_forwards_gallery_flag_and_owner_launch_goes_without_it() {
        let own = Launch {
            args: vec!["/w/a".to_owned(), "-x".to_owned()],
            cwd: PathBuf::from("/w"),
        };
        let gallery = Run {
            args: os(&["a", "-x"]),
            window: WindowMode::Gallery,
        };
        assert_eq!(
            gallery.forwarded(&own),
            Launch {
                args: vec!["--gallery".to_owned(), "/w/a".to_owned(), "-x".to_owned()],
                cwd: PathBuf::from("/w"),
            }
        );
        let normal = Run {
            args: os(&["a", "-x"]),
            window: WindowMode::Normal,
        };
        assert_eq!(normal.forwarded(&own), own);
        assert_eq!(
            outgoing(gallery.args.clone(), Path::new("/w")).launch,
            own,
            "собственный launch владельца без флага"
        );
    }

    #[test]
    fn gallery_needs_explicit_profile() {
        let explicit = Ok(Profile::isolated("/tmp/shellio-state"));
        let default =
            Profile::resolve(|name| (name == "HOME").then(|| OsString::from("/Users/test")));
        assert!(default.as_ref().is_ok_and(|profile| !profile.is_explicit()));
        assert_eq!(gallery_refusal(WindowMode::Gallery, &explicit), None);
        assert_eq!(gallery_refusal(WindowMode::Normal, &default), None);
        let refusal = gallery_refusal(WindowMode::Gallery, &default).unwrap();
        assert!(refusal.contains("отдельном профиле"), "{refusal}");
        assert!(refusal.contains("SHELLIO_STATE_DIR"), "{refusal}");
        let unresolved = Err(ProfileError::HomeMissing);
        assert_eq!(
            gallery_refusal(WindowMode::Gallery, &unresolved),
            None,
            "невычисленный профиль отвергает старт владельца"
        );
    }

    #[test]
    fn paths_become_absolute_flags_stay() {
        let out = outgoing(
            os(&["dir", "./a//b/", "/abs", "../up", "-x", "--flag=1", ""]),
            Path::new("/work"),
        );
        assert_eq!(
            out.launch,
            Launch {
                args: vec![
                    "/work/dir".to_owned(),
                    "/work/a/b/".to_owned(),
                    "/abs".to_owned(),
                    "/work/../up".to_owned(),
                    "-x".to_owned(),
                    "--flag=1".to_owned(),
                    String::new(),
                ],
                cwd: PathBuf::from("/work"),
            }
        );
        assert!(out.local.is_empty());
    }

    #[test]
    fn non_utf8_is_refused_locally_and_not_sent() {
        let bad = OsString::from_vec(b"x\xff".to_vec());
        let out = outgoing(vec![bad, OsString::from("ok")], Path::new("/w"));
        assert_eq!(out.launch.args, vec!["/w/ok".to_owned()]);
        assert_eq!(
            out.local,
            vec![RefusedArg {
                arg: "x\u{fffd}".to_owned(),
                reason: RefuseReason::ArgNotUtf8,
            }]
        );

        let cwd = PathBuf::from(OsString::from_vec(b"/w\xff".to_vec()));
        let out = outgoing(os(&["rel", "/abs", "-f"]), &cwd);
        assert_eq!(out.launch.args, vec!["/abs".to_owned(), "-f".to_owned()]);
        assert_eq!(out.launch.cwd, PathBuf::from("/w\u{fffd}"));
        assert_eq!(
            out.local,
            vec![RefusedArg {
                arg: "rel".to_owned(),
                reason: RefuseReason::ArgNotUtf8,
            }]
        );
    }

    #[test]
    fn unreadable_cwd_blocks_only_relative_paths() {
        let gone = || Err(io::Error::from(io::ErrorKind::NotFound));
        let bad = OsString::from_vec(b"x\xff".to_vec());
        let out = outgoing_from(
            vec![OsString::from("/abs"), OsString::from("-x"), bad],
            gone(),
        )
        .unwrap();
        assert_eq!(out.launch.args, vec!["/abs".to_owned(), "-x".to_owned()]);
        assert_eq!(out.launch.cwd, PathBuf::from("/"));
        assert_eq!(out.local.len(), 1);
        assert_eq!(
            outgoing_from(Vec::new(), gone()).unwrap().launch.cwd,
            PathBuf::from("/")
        );

        let refused = outgoing_from(os(&["/abs", "rel"]), gone()).unwrap_err();
        assert!(
            refused.starts_with("рабочий каталог не прочитан"),
            "{refused}"
        );

        let read = outgoing_from(os(&["rel"]), Ok(PathBuf::from("/w"))).unwrap();
        assert_eq!(read, outgoing(os(&["rel"]), Path::new("/w")));
    }

    #[test]
    fn owner_refuses_flags_and_sends_paths_to_folder_open() {
        let launch = Launch {
            args: vec![
                "/w/folder".to_owned(),
                "-x".to_owned(),
                String::new(),
                "link".to_owned(),
                "./a//b/".to_owned(),
            ],
            cwd: PathBuf::from("/w"),
        };
        assert_eq!(
            classify(&launch),
            [
                Arg::Folder("/w/folder".to_owned()),
                Arg::Refused(RefusedArg {
                    arg: "-x".to_owned(),
                    reason: RefuseReason::UnknownArgument,
                }),
                Arg::Refused(RefusedArg {
                    arg: String::new(),
                    reason: RefuseReason::UnknownArgument,
                }),
                Arg::Folder("/w/link".to_owned()),
                Arg::Folder("/w/a/b/".to_owned()),
            ]
        );
    }

    #[test]
    fn gallery_from_socket_is_refused_not_unknown() {
        let launch = Launch {
            args: vec!["--gallery".to_owned(), "--gallery=1".to_owned()],
            cwd: PathBuf::from("/"),
        };
        let refused: Vec<_> = classify(&launch)
            .into_iter()
            .map(|arg| match arg {
                Arg::Refused(refused) => refused,
                Arg::Folder(path) => panic!("флаг стал путём {path}"),
            })
            .collect();
        assert_eq!(refused[0].reason, RefuseReason::GalleryNotAtStart);
        assert_eq!(refused[1].reason, RefuseReason::UnknownArgument);
        assert_eq!(
            refusal_line(&refused[0]),
            "shellio: --gallery: gallery_not_at_start — галерея открывается только при запуске \
             владельца"
        );
    }

    fn opened_arg(arg: &str, outcome: ProjectOpenOutcome, workbench: bool) -> OpenedArg {
        OpenedArg {
            arg: arg.to_owned(),
            project: shellio_core::ProjectId::from_bytes([2; 16]),
            workbench: workbench.then(|| shellio_core::WorkbenchId::from_bytes([4; 16])),
            outcome,
        }
    }

    #[test]
    fn receipt_keeps_argument_order_of_refusals_and_opened_folders() {
        let refused = |arg: &str, reason| RefusedArg {
            arg: arg.to_owned(),
            reason,
        };
        let args = vec![
            Arg::Folder("/a".to_owned()),
            Arg::Refused(refused("-x", RefuseReason::UnknownArgument)),
            Arg::Folder("/missing".to_owned()),
            Arg::Folder("/b".to_owned()),
        ];
        let folders = vec![
            Ok(opened_arg("/a", ProjectOpenOutcome::Created, true)),
            Err(refused("/missing", RefuseReason::PathNotFound)),
            Ok(opened_arg("/b", ProjectOpenOutcome::Found, true)),
        ];
        assert_eq!(
            receipt(Activation::NoUi, args, folders),
            LaunchReceipt {
                activation: Activation::NoUi,
                refused: vec![
                    refused("-x", RefuseReason::UnknownArgument),
                    refused("/missing", RefuseReason::PathNotFound),
                ],
                opened: vec![
                    opened_arg("/a", ProjectOpenOutcome::Created, true),
                    opened_arg("/b", ProjectOpenOutcome::Found, true),
                ],
            }
        );
    }

    #[test]
    fn receipt_names_owner_every_opened_folder_and_every_refusal() {
        let receipt = LaunchReceipt {
            opened: vec![
                opened_arg("/p", ProjectOpenOutcome::Created, true),
                opened_arg("/q", ProjectOpenOutcome::ChoiceRequired, false),
            ],
            activation: Activation::Requested,
            refused: vec![RefusedArg {
                arg: "/f".to_owned(),
                reason: RefuseReason::NotADirectory,
            }],
        };
        let local = [RefusedArg {
            arg: "x\u{fffd}".to_owned(),
            reason: RefuseReason::ArgNotUtf8,
        }];
        assert_eq!(
            receipt_text(7, &receipt, &local),
            "shellio: запуск передан владельцу (pid 7), активация запрошена\n\
             shellio: /p: created — открыта новым проектом, проект \
             02020202-0202-0202-0202-020202020202, рабочая область \
             04040404-0404-0404-0404-040404040404\n\
             shellio: /q: choice_required — не открыта: проект убран в другом воркспейсе, выберите \
             «вернуть там» или «перенести сюда», проект 02020202-0202-0202-0202-020202020202\n\
             shellio: /f: not_a_directory — не открыт: это не папка\n\
             shellio: x\u{fffd}: arg_not_utf8 — не передан: аргумент не в UTF-8"
        );
        let bare = LaunchReceipt {
            opened: Vec::new(),
            activation: Activation::NoUi,
            refused: Vec::new(),
        };
        assert_eq!(
            receipt_text(8, &bare, &[]),
            "shellio: запуск передан владельцу (pid 8), активации нет: владелец без UI"
        );
    }

    #[test]
    fn handled_line_carries_launch_and_receipt_json() {
        let launch = Launch {
            args: vec!["/p".to_owned()],
            cwd: PathBuf::from("/w"),
        };
        let receipt = LaunchReceipt {
            opened: Vec::new(),
            activation: Activation::NoUi,
            refused: Vec::new(),
        };
        let line = handled_line(&launch, &receipt);
        let body = line.strip_prefix("shellio: запуск обработан ").unwrap();
        let value: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(
            value,
            json!({
                "launch": {"args": ["/p"], "cwd": "/w"},
                "receipt": {"activation": "no_ui", "refused": []}
            })
        );
    }
}
