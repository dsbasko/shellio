//! Системный выбор папок — `NSOpenPanel` с выбором каталогов sheet главного окна. Показ сразу
//! возвращается; выбранные пути приходят обработчику на главном потоке после закрытия панели,
//! отмена — пустым списком. Решение о папках принимает вызывающий: панель путей не проверяет.

use std::cell::Cell;
use std::path::PathBuf;

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSModalResponse, NSModalResponseOK, NSOpenPanel};
use objc2_foundation::NSString;

use crate::window::MainWindow;

/// Как показать выбор папок.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderPanel {
    /// Можно выбрать несколько папок.
    pub multiple: bool,
    /// Подпись кнопки выбора.
    pub prompt: String,
}

impl FolderPanel {
    /// Показывает выбор sheet окна `window`. `done` получает выбранные пути по порядку панели
    /// ровно один раз; отмена и сбой показа — пустой список.
    pub fn show(&self, window: &MainWindow, done: impl FnOnce(Vec<PathBuf>) + 'static) {
        let ns_window = window.ns_window();
        let mtm = MainThreadMarker::from(ns_window);
        let panel = NSOpenPanel::openPanel(mtm);
        panel.setCanChooseDirectories(true);
        panel.setCanChooseFiles(false);
        panel.setAllowsMultipleSelection(self.multiple);
        panel.setCanCreateDirectories(false);
        panel.setPrompt(Some(&NSString::from_str(&self.prompt)));
        let slot = Cell::new(Some(done));
        let chosen = panel.clone();
        let handler = RcBlock::new(move |response: NSModalResponse| {
            let Some(done) = slot.take() else {
                return;
            };
            let paths = if response == NSModalResponseOK {
                chosen
                    .URLs()
                    .iter()
                    .filter_map(|url| url.path())
                    .map(|path| PathBuf::from(path.to_string()))
                    .collect()
            } else {
                Vec::new()
            };
            done(paths);
        });
        panel.beginSheetModalForWindow_completionHandler(ns_window, &handler);
    }
}
