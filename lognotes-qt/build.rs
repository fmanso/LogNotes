use cxx_qt_build::{CxxQtBuilder, QmlModule};

fn main() {
    let mut builder = CxxQtBuilder::new_qml_module(QmlModule::new("com.lognotes.app").qml_files([
        "qml/main.qml",
        "qml/Theme.qml",
        "qml/QuietButtonBase.qml",
        "qml/WindowControlBase.qml",
        "qml/ThemedDialogBase.qml",
        "qml/QuietFieldBase.qml",
        "qml/SlashMenu.qml",
        "qml/LinkMenu.qml",
        "qml/PageMenu.qml",
        "qml/SearchPanel.qml",
        "qml/DatePopup.qml",
        "qml/AiReviewDialog.qml",
        "qml/TreeLineBody.qml",
        "qml/FixtureBody.qml",
        "qml/AiSwitch.qml",
        "qml/AiSettingControl.qml",
        "qml/AiPendingStrip.qml",
        "qml/AiPendingChooser.qml",
        "qml/WeeklyWeekSelector.qml",
        "qml/WeeklyDraftPanel.qml",
        "qml/ProjectDigestMenu.qml",
        "qml/ProjectDigestPanel.qml",
        "qml/ProjectDigestConfirmExtra.qml",
        "qml/ProjectDigestBatchList.qml",
        "qml/DumpDialog.qml",
        "qml/SettingsPage.qml",
        "qml/FontDialog.qml",
        "qml/NewBoardDialog.qml",
        "qml/BlockPicker.qml",
        "qml/ImportModeChooser.qml",
        "qml/RenamePageDialog.qml",
        "qml/DeletePageDialog.qml",
        "qml/ConfirmRestore.qml",
        "qml/ConfirmReplace.qml",
        "qml/ShortcutsHelpDialog.qml",
        "qml/StatusOverlay.qml",
        "qml/TopBar.qml",
        "qml/Sidebar.qml",
        "qml/PageHeader.qml",
        "qml/RemoteStrip.qml",
        "qml/DayModeControl.qml",
        "qml/DayCloseControl.qml",
        "qml/RemoteStatsPage.qml",
        "qml/RemoteCalendar.qml",
        "qml/BoardView.qml",
        "qml/ThemePicker.qml",
        "qml/BlockRow.qml",
    ]))
    .qt_module("Quick")
    .cpp_file("window_shim.cpp")
    .cpp_file("clipboard_shim.cpp")
    .files(["src/journal.rs", "src/window.rs", "src/clipboard.rs"]);

    // The board's WebEngine surface is behind the default `board` feature: a development build
    // without it links no WebEngine and boards do not open (BoardView.qml still ships in the
    // module, it just cannot load its imports). The shipped app always builds with it.
    if std::env::var_os("CARGO_FEATURE_BOARD").is_some() {
        builder = builder
            .qt_module("WebEngineQuick")
            .qt_module("WebChannelQuick")
            .cpp_file("webengine_shim.cpp");
    }

    // The live-test driver is development-only: without this feature the app links no QtTest and
    // carries no test hooks.
    if std::env::var_os("CARGO_FEATURE_DRIVER").is_some() {
        builder = builder.files(["src/driver.rs"]).cpp_file("driver_shim.cpp");
    }

    builder.build();
}
