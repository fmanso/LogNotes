import QtQuick
import QtQuick.Controls
import QtQuick.Window
import QtQuick.Dialogs
import QtWebEngine
import QtWebChannel
import com.lognotes.app 1.0

ApplicationWindow {
    id: root
    objectName: "mainWindow"
    width: 820
    height: 900
    // Shown from the start and faded in once the store has answered, because the theme lives there:
    // appearing light and then turning dark is worse than a few milliseconds of nothing. `visible` stays
    // true — a window that is created hidden and then shown gets tiled by the compositor, and one that is
    // never shown at all is a window nobody can use.
    visible: true
    // Window opacity is a QPA capability, and not every plugin has it: Wayland has no protocol for it
    // (the compositor printed "This plugin does not support setting window opacity" and ignored the
    // value), and offscreen/minimal, which the tests run on, have none either. The fade is cosmetic,
    // so it is set only on the plugins known to implement it; everywhere else the window is opaque
    // from the start, which is what it looked like there anyway. The list is an allowlist on purpose:
    // a new platform starts with no fade rather than a warning on every reveal.
    readonly property bool windowOpacitySupported: ["xcb", "windows", "cocoa"].includes(Qt.platform.pluginName)
    opacity: root.windowOpacitySupported && !root.revealed ? 0 : 1
    title: qsTr("LogNotes")
    color: theme.page

    // Since Qt 6.9 an ApplicationWindow insets its content by the window's safe-area margins, and on
    // Windows `ExpandedClientAreaHint` reports the title bar height as one. The bar below *is* the title
    // bar, so without this its 48 DIP start 31 DIP down and the window colour shows as an empty strip.
    topPadding: theme.dvalue(0)

    readonly property bool customChrome: Qt.platform.os === "windows"
    flags: root.customChrome
           ? (Qt.Window | Qt.ExpandedClientAreaHint | Qt.NoTitleBarBackgroundHint
              | Qt.CustomizeWindowHint | Qt.WindowSystemMenuHint)
           : Qt.Window

    // Where the caret should land once the model has been rebuilt. Every save returns a fresh
    // snapshot and resets the model, so the delegate that had focus is gone by the time the rows
    // come back; these carry the caret across that rebuild.
    property int focusRow: -1
    property int focusCursor: 0
    property bool wantsFocus: false

    // Set while a command is in flight. Every command answers with a snapshot, and that snapshot
    // destroys the focused delegate — so the blur that follows must not queue another save, or each
    // save would reset the model again and the caret would never come back.
    property bool rebuilding: false
    property int focusRetries: 0

    // The date whose Remote switch last held key focus, and whether the write it made should give
    // the focus back. Every write rebuilds the column, so the switch that was focused is gone by
    // then; the delegate that replaces it takes the focus back, as the calendar keeps its date.
    property string dayModeFocusDate: ""
    property bool dayModeFocusPending: false
    // The restore is one frame's work; this bounds the pending state when the delegate that
    // should take the focus never comes back.
    Timer {
        id: dayModeFocusTimeout
        interval: 2000
        onTriggered: root.dayModeFocusPending = false
    }

    function holdDayModeFocus(date) {
        root.dayModeFocusDate = date
        root.dayModeFocusPending = true
        dayModeFocusTimeout.restart()
    }

    // The heading Close-the-day button that should regain focus after its sheet closes.
    property string dayCloseFocusDate: ""
    property bool dayCloseFocusPending: false
    Timer {
        id: dayCloseFocusTimeout
        interval: 2000
        onTriggered: root.dayCloseFocusPending = false
    }

    function holdDayCloseFocus(date) {
        root.dayCloseFocusDate = date
        root.dayCloseFocusPending = true
        dayCloseFocusTimeout.restart()
    }

    // A Remote switch press flips on the press, and the write's snapshot then destroys the
    // delegate the button is still held on. Until the press ages out, the column is not
    // interactive, so the moves and release that follow the rebuild cannot be taken by the
    // flickable or its scrollbar (which jumps the column to the pointer's height). The state
    // lives here because the delegate that set it is gone by the time it matters.
    property bool switchPressHeld: false
    Timer {
        id: switchPressTimeout
        interval: 350
        onTriggered: root.switchPressHeld = false
    }

    function holdSwitchPress() {
        root.switchPressHeld = true
        switchPressTimeout.restart()
    }

    // Text typed but not yet written, keyed by row. The debounce would otherwise lose it when the
    // window closes: the process exits before the timer fires.
    property var unsaved: ({})

    // Every theme the bridge resolved, in picker order. The palette's single source is the
    // bridge: Theme.qml binds the active entry's tokens and QML hardcodes no hex.
    property var themeList: []
    property var activeTheme: ({})
    // Derived in the bridge from the page token's luminance; feeds the Windows frame and the
    // board's light/dark enum.
    readonly property bool darkTheme: activeTheme.isDark === true
    readonly property real densityFactor: activeTheme.densityFactor || 1
    property bool themePickerOpen: false
    // The theme editor's font token travels through the root because the font picker is
    // instantiated here while the editor lives in SettingsPage.qml.
    property bool fontPickForTheme: false
    property var themeEditorFont: null

    Theme {
        id: theme
        tokens: root.activeTheme.tokens || ({})
        densityFactor: root.densityFactor
        darkTheme: root.darkTheme
    }
    readonly property var appTheme: theme
    readonly property var appJournal: journal
    readonly property var fontDialogItem: fontDialog
    property alias searchField: topBar.field
    property alias searchFieldBox: topBar.fieldBox

    function refreshThemes() {
        let list = []
        try {
            list = JSON.parse(journal.themes || "[]")
        } catch (error) {
            list = []
        }
        root.themeList = list
        root.refreshActiveTheme()
    }

    function refreshActiveTheme() {
        let found = null
        for (let index = 0; index < root.themeList.length && !found; index++) {
            if (root.themeList[index].id === journal.theme) {
                found = root.themeList[index]
            }
        }
        if (!found) {
            for (let index = 0; index < root.themeList.length && !found; index++) {
                if (root.themeList[index].id === "light") {
                    found = root.themeList[index]
                }
            }
        }
        root.activeTheme = found || ({})
    }

    function densityLabel(density) {
        if (density === "compact") return qsTr("Compact")
        if (density === "spacious") return qsTr("Spacious")
        return qsTr("Comfortable")
    }

    function openThemePicker() {
        root.themePickerOpen = true
        themePicker.openPicker()
    }

    function toggleThemePicker() {
        if (root.themePickerOpen) {
            root.themePickerOpen = false
        } else {
            root.openThemePicker()
        }
    }

    function openThemeEditor(id) {
        settingsPage.openEditor(id)
    }

    function openThemeEditorNew() {
        settingsPage.openEditorNew()
    }

    // The board's theme is the resolved palette plus isDark, not an id: the canvas colours new
    // cards from the palette itself and needs only the enum from isDark.
    function boardThemeObject() {
        return { "palette": root.activeTheme.tokens || {}, "isDark": root.darkTheme }
    }
    // A property change cannot deliver the first value, so the reveal covers a store that answers
    // light: without it DWM keeps the frame it picked from the system palette at creation.
    onDarkThemeChanged: journal.apply_window_theme(root.darkTheme)
    onRevealedChanged: if (root.revealed) journal.apply_window_theme(root.darkTheme)

    // The note font: the family the store remembered, or the app font. Chrome keeps the app font.
    property string noteFont: root.fontInstalled(journal.font_family)
                              ? journal.font_family : Qt.application.font.family
    property var fontFamilies: []

    // The settings page covers the column, the way the results view does — it is a place you go to and
    // come back from, not a dialog over the notes.
    property bool settingsOpen: false
    // The remote-work statistics page covers the column the same way, over Settings itself when it
    // was opened from there: Esc closes it and focus goes back to whatever opened it.
    property bool remoteStatsOpen: false
    property var remoteStatsReturnItem: null
    // The quarter calendar's rolling focus, by date: it survives a snapshot rebuild and a quarter
    // crossing, so focus returns to the same date and never the same cell slot.
    property string remoteCalendarFocusDate: ""
    property bool remoteCalendarFocusWritten: false
    property string remoteCalendarFocusEffective: ""
    // The folder a confirmed export would write into.
    property string pendingExport: ""
    // The folder an import choice would read, and the backup a confirmed restore would install.
    property string pendingImport: ""
    property string pendingRestore: ""
    property string pendingRestoreName: ""
    // The page whose header menu is open, for the rename/delete dialogs.
    property string pageActionName: ""

    function openSettings() {
        root.settingsOpen = true
        journal.open_settings()
    }

    function closeSettings() {
        root.settingsOpen = false
        list.forceActiveFocus()
    }

    function openRemoteStats(fromItem) {
        if (root.remoteStatsOpen) {
            return
        }
        root.remoteStatsReturnItem = fromItem ? fromItem
                                   : (root.activeFocusItem ? root.activeFocusItem : null)
        root.remoteCalendarFocusDate = ""
        if (journal.ready) {
            journal.reset_remote_calendar()
        }
        root.remoteStatsOpen = true
    }

    function closeRemoteStats() {
        if (!root.remoteStatsOpen) {
            return
        }
        root.remoteStatsOpen = false
        const item = root.remoteStatsReturnItem
        root.remoteStatsReturnItem = null
        if (item !== null && item !== undefined) {
            try {
                item.forceActiveFocus()
                if (item.activeFocus) {
                    return
                }
            } catch (error) {
            }
        }
        list.forceActiveFocus()
    }

    // A shell control took the caret: the remembered block stays the place Back returns to, but a
    // snapshot landing now must not pull focus back into an editor the user just left.
    function shellFocusTaken() {
        root.wantsFocus = false
    }

    // A selected folder as a plain path: Qt hands it over as a file:// URL.
    function localPath(url) {
        const text = url.toString()
        const bare = text.startsWith("file://") ? text.slice(7) : text
        return decodeURIComponent(bare)
    }

    function sizeText(bytes) {
        if (bytes >= 1048576) return (bytes / 1048576).toFixed(1) + " MB"
        if (bytes >= 1024) return Math.round(bytes / 1024) + " KB"
        return bytes + " B"
    }

    // `lognotes-2026-11-02.db` reads as a date; a manual copy adds `T202538`, which reads as 20:25.
    // Safety copies carry their context in the name.
    function backupLabel(name) {
        if (name.startsWith("pre-migration-")) {
            return name.replace(/^pre-migration-/, "").replace(/\.db$/, "")
        }
        if (name.startsWith("pre-restore-")) {
            return name.replace(/^pre-restore-/, "").replace(/\.db$/, "")
        }
        const bare = name.replace(/^lognotes-/, "").replace(/\.db$/, "")
        const parts = bare.split("T")
        if (parts.length !== 2) return bare
        const time = parts[1]
        return parts[0] + " " + time.slice(0, 2) + ":" + time.slice(2, 4)
    }

    function backupKindLabel(kind) {
        if (kind === "daily") return qsTr("daily")
        if (kind === "weekly") return qsTr("weekly")
        if (kind === "manual") return qsTr("manual")
        if (kind === "pre-migration") return qsTr("before upgrade")
        if (kind === "pre-restore") return qsTr("before restore")
        return kind
    }

    // A family stored on another machine is kept, not replaced: until it is installed here the note
    // text falls back to the app font.
    function fontInstalled(name) {
        if (name === "") return false
        const wanted = name.toLowerCase()
        for (let index = 0; index < root.fontFamilies.length; index++) {
            if (root.fontFamilies[index].toLowerCase() === wanted) return true
        }
        return false
    }

    function toggleFold(row, depth, collapsed) {
        if (!collapsed) {
            let cursor = root.focusRow
            while (cursor > row && cursor < list.count) {
                const item = list.itemAtIndex(cursor)
                if (!item || item.rowDepth <= depth) {
                    break
                }
                cursor -= 1
            }
            if (cursor === row) {
                root.focusRow = row
            }
        }
        root.rebuilding = true
        root.wantsFocus = true
        journal.set_collapsed(row, !collapsed)
    }

    function editableRowFrom(row, step) {
        for (let index = row + step; index >= 0 && index < list.count; index += step) {
            const item = list.itemAtIndex(index)
            if (item && item.isBlock) {
                return index
            }
        }
        return -1
    }

    // The quick switcher: one field over the whole graph. `searchHits` is rebuilt from the model's JSON
    // answer, and `searchMessage` is empty unless there is something to say.
    property int searchSelected: -1
    property string searchMessage: ""
    property bool searchOpen: false
    // Where the block hits start, so the list can label its two groups.
    property int searchFirstBlock: -1

    // The one block currently in edit mode; every other block shows its markdown rendered. It lives on
    // the window rather than on a delegate because delegates are rebuilt after every save.
    property int editingRow: -1
    // A word to put the caret on once a block is focused — the search term a hit was found by. It is
    // applied in `focusBlock`, because the delegate may not exist yet when the hit is activated.
    property string focusTerm: ""
    // The term a search hit was activated with, captured before the field is cleared.
    property string pendingTerm: ""

    // The unlinked-mentions group is collapsed until you ask for it; 0.x behaviour, and it keeps a
    // page's reference panel short.
    property bool unlinkedExpanded: false
    // Switching views replaces every row, so the caret has to be placed somewhere afterwards.
    property bool pendingViewFocus: false
    property bool sidebarOpen: true
    property var sidebarFavourites: []
    property var sidebarRecent: []
    // The board pages' names from the latest snapshot, for the New board dialog and the type mark.
    property var boardNames: []
    // The window waits for the store, because the theme lives there and appearing light and then
    // turning dark is worse than appearing a few milliseconds later.
    property bool revealed: false
    readonly property bool namedPageHeaderVisible: (journal.view === "page" || journal.view === "board")
                                                    && journal.page_name !== ""
                                                    && !root.isDateName(journal.page_name)
                                                    && !root.settingsOpen && !root.remoteStatsOpen

    // ---- navigation history ----------------------------------------------------------------
    // Session-only back and forward over column destinations. An entry is captured when a view is
    // left, so it holds the caret and the journal scroll place the user last saw. The cap is 50.
    readonly property int historyLimit: 50
    property var backStack: []
    property var forwardStack: []
    readonly property bool canGoBack: root.backStack.length > 0
    readonly property bool canGoForward: root.forwardStack.length > 0
    // The entry the snapshot now arriving has to restore, or null.
    property var pendingHistoryEntry: null
    property bool leavingBoard: false
    property var pendingLeaveAction: null

    function destinationOfView() {
        if (journal.view === "search") {
            return { kind: "search", name: "", query: journal.view_query }
        }
        if (journal.view === "page" || journal.view === "board") {
            return { kind: "page", name: journal.page_name, query: "" }
        }
        return { kind: "journal", name: "", query: "" }
    }

    // A page and its canvas are one destination: both report kind "page" with the same name, so
    // opening the same name again is not a new history step.
    function sameDestination(a, b) {
        return a.kind === b.kind && a.name === b.name && a.query === b.query
    }

    // A page entry is only usable while the page still exists; the names come from the last snapshot.
    function pageNameExists(name) {
        let names = []
        try {
            names = JSON.parse(journal.page_names)
        } catch (error) {
            names = []
        }
        const wanted = name.toLowerCase()
        for (let index = 0; index < names.length; index++) {
            if (names[index].toLowerCase() === wanted) return true
        }
        return false
    }

    function entryRestorable(entry) {
        return entry.kind !== "page" || root.pageNameExists(entry.name)
    }

    function journalEntry() {
        return {
            kind: "journal",
            name: "",
            query: "",
            blockId: -1,
            cursor: 0,
            loadedDays: journal.loaded_days,
            firstRow: 0
        }
    }

    function caretRow() {
        const row = root.editingRow >= 0 ? root.editingRow : root.focusRow
        return row >= 0 && row < list.count ? row : -1
    }

    function captureViewEntry() {
        const entry = root.destinationOfView()
        entry.blockId = -1
        entry.cursor = 0
        entry.loadedDays = journal.loaded_days
        entry.firstRow = 0
        const row = root.caretRow()
        if (row >= 0) {
            const item = list.itemAtIndex(row)
            if (item && item.isBlock) {
                entry.blockId = item.rowBlockId
                entry.cursor = item.blockEditor && item.blockEditor.activeFocus
                               ? item.blockEditor.cursorPosition : root.focusCursor
            }
        }
        if (entry.kind === "journal" && list.count > 0) {
            entry.firstRow = Math.max(0, list.indexAt(1, list.contentY + 1))
            const last = list.indexAt(1, list.contentY + list.height - 1)
            // A caret the user scrolled away from must not drag the column back on return: the visible
            // place wins, and the caret goes to the first editable block in it.
            if (entry.blockId >= 0 && (row < entry.firstRow || (last >= 0 && row > last))) {
                entry.blockId = -1
                entry.cursor = 0
            }
        }
        return entry
    }

    function pushBack(entry) {
        let stack = root.backStack.slice()
        stack.push(entry)
        while (stack.length > root.historyLimit) {
            stack.shift()
        }
        root.backStack = stack
        root.forwardStack = []
    }

    // Structural commands stop the debounce before writing; leaving a view does the same, then writes
    // every pending row with the blocking save the close path uses.
    function flushEditing() {
        const row = root.caretRow()
        if (row >= 0) {
            const item = list.itemAtIndex(row)
            if (item && item.stopPendingSave) {
                item.stopPendingSave()
            }
        }
        root.flushUnsaved()
    }

    // The canvas owns a debounced document save inside the web page. Leave it through the same drain
    // the window close uses, so a shape drawn a moment before Back is not lost with the view.
    function leaveView(action) {
        if (journal.view === "board" && blockWeb.loaded) {
            if (root.leavingBoard) {
                return
            }
            root.leavingBoard = true
            blockWeb.runJavaScript("window.lognotesFlush ? window.lognotesFlush() : null")
            root.pendingLeaveAction = action
            boardLeaveTimer.restart()
            return
        }
        root.flushEditing()
        action()
    }

    function navigateTo(target, action) {
        // The board drain owns the next view change; a second click in that quarter second is dropped
        // rather than replacing the action that is already queued.
        if (root.leavingBoard) {
            return
        }
        if (root.sameDestination(root.destinationOfView(), target)) {
            action()
            return
        }
        root.pushBack(root.captureViewEntry())
        root.leaveView(action)
    }

    // The one place a destination change resets the transient parts of the shell.
    function prepareViewChange() {
        root.settingsOpen = false
        root.remoteStatsOpen = false
        root.remoteStatsReturnItem = null
        root.closeSlash()
        root.closeLinkMenu()
        root.pendingTerm = ""
        root.searchOpen = false
        searchField.text = ""
        searchField.focus = false
        root.editingRow = -1
        root.unlinkedExpanded = false
        root.focusRow = -1
        root.pendingViewFocus = false
        // A pending entry this change supersedes must not restore a caret later.
        root.pendingHistoryEntry = null
        root.rebuilding = true
    }

    function goBack() {
        if (root.leavingBoard || root.pendingHistoryEntry !== null
                || root.backStack.length === 0) {
            return
        }
        const stack = root.backStack.slice()
        let chosen = -1
        for (let index = stack.length - 1; index >= 0; index--) {
            if (root.entryRestorable(stack[index])) {
                chosen = index
                break
            }
        }
        const entry = chosen >= 0 ? stack[chosen] : root.journalEntry()
        let forward = root.forwardStack.slice()
        forward.push(root.captureViewEntry())
        while (forward.length > root.historyLimit) {
            forward.shift()
        }
        root.backStack = chosen >= 0 ? stack.slice(0, chosen) : []
        root.forwardStack = forward
        root.leaveView(function () { root.restoreEntry(entry) })
    }

    function goForward() {
        if (root.leavingBoard || root.pendingHistoryEntry !== null
                || root.forwardStack.length === 0) {
            return
        }
        const stack = root.forwardStack.slice()
        let chosen = -1
        for (let index = stack.length - 1; index >= 0; index--) {
            if (root.entryRestorable(stack[index])) {
                chosen = index
                break
            }
        }
        const entry = chosen >= 0 ? stack[chosen] : root.journalEntry()
        let back = root.backStack.slice()
        back.push(root.captureViewEntry())
        while (back.length > root.historyLimit) {
            back.shift()
        }
        root.forwardStack = chosen >= 0 ? stack.slice(0, chosen) : []
        root.backStack = back
        root.leaveView(function () { root.restoreEntry(entry) })
    }

    function navigateBack() {
        if (root.modalDialogOpen() || root.settingsOpen || root.remoteStatsOpen
                || !root.claimShortcutAction()) {
            return
        }
        root.goBack()
    }

    function navigateForward() {
        if (root.modalDialogOpen() || root.settingsOpen || root.remoteStatsOpen
                || !root.claimShortcutAction()) {
            return
        }
        root.goForward()
    }

    function restoreEntry(entry) {
        // The backstop for a caller that did not scan the stack: never recreate a deleted page.
        if (entry.kind === "page" && !root.pageNameExists(entry.name)) {
            return
        }
        root.prepareViewChange()
        root.pendingHistoryEntry = entry
        if (entry.kind === "page") {
            journal.show_page(entry.name)
        } else if (entry.kind === "search") {
            journal.open_search(entry.query)
        } else {
            journal.show_journal_days(entry.loadedDays)
        }
    }

    // The snapshot this entry waits for, not an unrelated one that happened to land first.
    function historyEntryMatches(entry) {
        if (entry.kind === "journal") {
            return journal.view === "journal"
        }
        if (entry.kind === "search") {
            return journal.view === "search" && journal.view_query === entry.query
        }
        return journal.page_name === entry.name
    }

    // Runs once the restored snapshot has landed: the block id resolves against the new rows, and a
    // block that is gone or folded away falls back to the view's first editable block.
    function restoreHistoryView(entry) {
        root.pendingHistoryEntry = null
        root.pendingViewFocus = false
        if (entry.kind === "search") {
            root.focusRow = 0
            root.wantsFocus = false
            list.forceActiveFocus()
            return
        }
        // A board has no rows to focus; the view, not the entry kind, says which one this is.
        if (journal.view === "board") {
            root.focusRow = 0
            root.wantsFocus = false
            return
        }
        let row = entry.blockId >= 0 ? journal.row_for_block(entry.blockId) : -1
        if (entry.kind === "journal" && entry.firstRow > 0) {
            list.positionViewAtIndex(entry.firstRow, ListView.Beginning)
        }
        if (row < 0) {
            row = entry.kind === "journal" && entry.firstRow > 0
                  ? journal.first_editable_row_from(entry.firstRow)
                  : journal.first_editable_row()
        }
        if (row < 0) {
            return
        }
        root.focusRow = row
        root.focusCursor = Math.max(0, entry.cursor)
        root.editingRow = row
        root.wantsFocus = true
        root.rebuilding = true
        if (!root.focusBlock(row)) {
            Qt.callLater(root.focusBlock, row)
        }
    }

    function openPage(name) {
        root.navigateTo({ kind: "page", name: name, query: "" }, function () {
            root.doOpenPage(name)
        })
    }

    function doOpenPage(name) {
        root.prepareViewChange()
        root.pendingViewFocus = true
        journal.open_page(name)
    }

    function goJournal() {
        root.navigateTo({ kind: "journal", name: "", query: "" }, function () {
            root.doGoJournal()
        })
    }

    function doGoJournal() {
        root.prepareViewChange()
        root.pendingViewFocus = true
        journal.show_journal()
    }
    function flushUnsaved() {
        for (const row in root.unsaved) {
            journal.save_now(Number(row), root.unsaved[row])
        }
        root.unsaved = ({})
    }

    property bool boardCloseFlushed: false

    onClosing: function (close) {
        // Give the canvas one turn to flush a debounced document save before the web view goes away.
        if (blockWeb.loaded && journal.view === "board" && !root.boardCloseFlushed) {
            root.boardCloseFlushed = true
            blockWeb.runJavaScript("window.lognotesFlush ? window.lognotesFlush() : null")
            close.accepted = false
            boardCloseTimer.restart()
            return
        }
        root.flushUnsaved()
        close.accepted = true
    }

    Timer {
        id: boardCloseTimer
        interval: 250
        onTriggered: root.close()
    }

    // The same drain, for leaving a board without closing the window.
    Timer {
        id: boardLeaveTimer
        interval: 250
        onTriggered: {
            root.leavingBoard = false
            const action = root.pendingLeaveAction
            root.pendingLeaveAction = null
            if (action) {
                action()
            }
        }
    }

    // Every button in the window: an outlined, quiet control in the app's own palette, instead of the
    // control style's default dark chrome (which read as a different application on a cream page).
    component QuietButton: QuietButtonBase {
        host: root
        theme: appTheme
    }

    // Every glyph is a rectangle: a font glyph can resolve through the colour emoji font and arrive in
    // someone else's colour.
    component WindowControl: WindowControlBase {
        host: root
        theme: appTheme
    }

    // Every in-app dialog: the app's page surface and hairline border, a themed title, and a dimming
    // overlay from the same palette. The control style's own dialog takes its panel and header from the
    // system palette, which is not the app theme, and its stock chrome read as a different application.
    component ThemedDialog: ThemedDialogBase {
        theme: appTheme
    }

    // A text field inside a dialog, drawn like the bar's search field: the page surface, a hairline
    // border that takes the accent on focus, and the theme's text and placeholder colours.
    component QuietField: QuietFieldBase {
        theme: appTheme
    }

    // If the store never answers, show the window anyway rather than leave nothing on screen.
    Timer {
        interval: 2000
        running: !root.revealed
        onTriggered: {
            root.revealed = true
            if (root.focusRow < 0) {
                root.beginEdit(root.firstBlockRow(), 0)
            }
        }
    }

    Journal {
        id: journal
    }

    Component.onCompleted: {
        const families = Qt.fontFamilies()
        families.sort((a, b) => a.localeCompare(b))
        root.fontFamilies = families
        blockWeb.registerBridge(journal)
        root.refreshAiState()
        root.syncAiSheet()
        journal.start()
    }

    /// The block picker: "add" from the board header, "relink" from a missing card.
    property string pickerMode: ""
    property string pickerElement: ""

    function openBlockPicker(request) {
        blockPicker.openFor(request)
    }

    function openDatePopup(row, purpose) {
        datePopup.openFor(row, purpose)
    }

    function openNewBoard() {
        newBoardDialog.begin()
    }

    function openFontDialog() {
        // visible, not open(): Popup::open() is setVisible(true), and the AOT-typed
        // open() call segfaults on this composite dialog in Qt 6.10 (null metaobject).
        fontDialog.visible = true
    }

    function chooseExportFolder() {
        exportFolder.open()
    }

    function chooseImportFolder() {
        importFolder.open()
    }

    function askRestore(path, name) {
        root.pendingRestore = path
        root.pendingRestoreName = name
        confirmRestore.open()
        // The check runs before the confirmation; a damaged copy is refused without offering Restore.
        journal.check_backup(path)
    }

    function openRestoreFileDialog() {
        restoreBackupFile.open()
    }

    function choosePickerBlock(blockId) {
        blockPicker.close()
        if (root.pickerMode === "relink") {
            blockWeb.runJavaScript("window.lognotesRelink(" + JSON.stringify(root.pickerElement)
                                   + "," + blockId + ")")
        } else {
            blockWeb.runJavaScript("window.lognotesAddBlock(" + blockId + ")")
        }
        journal.board_clear_pick()
    }

    // The app opens ready to type: today's empty block has the caret before the first keystroke.
    // `revision` fires on every applied snapshot, which `countChanged` cannot do — editing a block
    // leaves the row count untouched.
    Connections {
        target: journal

        function onThemesChanged() {
            root.refreshThemes()
        }

        function onThemeChanged() {
            root.refreshActiveTheme()
        }

        function onReadyChanged() {
            // The ready path reveals in `onRevisionChanged`, after the column has been filled; only the
            // failure path has no snapshot to wait for.
            if (journal.error !== "") {
                root.revealed = true
            }
        }

        function onSidebarChanged() {
            let body = { favourites: [], recent: [] }
            try {
                body = JSON.parse(journal.sidebar)
            } catch (error) {
                body = { favourites: [], recent: [] }
            }
            root.sidebarFavourites = body.favourites || []
            root.sidebarRecent = body.recent || []
        }

        function onBoard_namesChanged() {
            let names = []
            try {
                names = JSON.parse(journal.board_names)
            } catch (error) {
                names = []
            }
            root.boardNames = names
        }

        function onHitsChanged() {
            root.applySearchHits()
        }

        function onCompletionChanged() {
            let body = null
            try {
                body = JSON.parse(journal.completion)
            } catch (error) {
                body = null
            }
            if (body !== null) {
                root.applyLinkCompletion(body)
            }
        }

        function onDump_stateChanged() {
            dumpDialog.sync()
        }

        function onAi_stateChanged() {
            root.refreshAiState()
        }

        function onAi_sheetChanged() {
            root.syncAiSheet()
        }

        function onAi_copyChanged() {
            root.handleAiCopy()
        }

        function onAi_announceChanged() {
            const message = journal.ai_announce
            if (message !== "") {
                standupClipboard.announce(message)
                journal.clear_ai_announce()
            }
        }

        function onRevisionChanged() {
            // `rebuilding` stays up for the rest of this turn: the delegate that was just destroyed
            // reports its blur *after* this handler, and that blur must not render the block the
            // caret is about to go back into.
            Qt.callLater(function () { root.rebuilding = false })

            if (!root.revealed) {
                root.revealed = true
                if (journal.ready && list.atYEnd && list.count > 0) {
                    journal.load_more()
                }
            }

            // A history restore owns the caret once its snapshot lands; the normal focus paths must
            // not race it into the first row of the new view.
            if (root.pendingHistoryEntry !== null) {
                if (root.historyEntryMatches(root.pendingHistoryEntry)) {
                    root.restoreHistoryView(root.pendingHistoryEntry)
                    root.unsaved = ({})
                    return
                }
            }

            // A search hit asked for the caret to be put in a block: this snapshot has the row, so put
            // the caret on the match rather than at the start of the block.
            if (journal.focus_row >= 0) {
                const row = journal.focus_row
                journal.clear_focus_row()
                root.focusTerm = root.pendingTerm
                root.beginEdit(row, 0)
            }
            // A page hit has no row to put the caret in, so the term it carried must not linger.
            root.pendingTerm = ""
            if (root.pendingViewFocus) {
                root.pendingViewFocus = false
                root.beginEdit(root.firstBlockRow(), 0)
            }
            // A snapshot answers a command dispatched earlier; text typed since (the
            // debounce has not saved it yet) is not in it, and rebuilding the delegate
            // would take it. Keep any unsaved entry the snapshot does not already carry
            // and put it back into its editor once the rebuild lands, saving it then.
            const typedSince = root.unsaved
            root.unsaved = ({})
            Qt.callLater(function () {
                for (const row in typedSince) {
                    const item = list.itemAtIndex(Number(row))
                    if (item && item.blockEditor && item.rowText !== typedSince[row]) {
                        item.blockEditor.text = typedSince[row]
                        root.unsaved = Object.assign({}, root.unsaved,
                                                     { [row]: typedSince[row] })
                        journal.save_now(Number(row), typedSince[row])
                    }
                }
            })

            if (root.focusRow < 0) {
                // Nothing has asked for the caret yet: the app opens ready to type.
                root.beginEdit(root.firstBlockRow(), 0)
            } else if (root.wantsFocus) {
                root.focusRetries = 0
                // Take the focus back now rather than next frame, for the same reason a click does:
                // whatever is typed while the model rebuilds must land in the block being edited.
                if (!root.focusBlock(root.focusRow)) {
                    Qt.callLater(root.focusBlock, root.focusRow)
                }
            }
        }
    }

    // A leading row belongs to the query that answered. While a new query is pending, take it out;
    // the answer for the new text will put its own row back.
    Connections {
        target: searchField
        function onTextChanged() {
            if (!root.searchOpen || searchModel.count === 0) {
                return
            }
            const lead = searchModel.get(0)
            if (lead === undefined || lead.lead === undefined
                    || lead.lead === searchField.text.trim()) {
                return
            }
            searchModel.remove(0)
            if (root.searchSelected > 0) {
                root.searchSelected -= 1
            } else if (root.searchSelected === 0 && searchModel.count === 0) {
                root.searchSelected = -1
            }
            root.searchFirstBlock = -1
            for (let index = 0; index < searchModel.count; index++) {
                if (searchModel.get(index).kind === "block") {
                    root.searchFirstBlock = index
                    break
                }
            }
        }
    }

    Shortcut {
        sequences: ["Ctrl+Z"]
        onActivated: {
            root.rebuilding = true
            journal.undo()
        }
    }

    Shortcut {
        sequences: ["Ctrl+Shift+Z"]
        onActivated: {
            root.rebuilding = true
            journal.redo()
        }
    }

    // Window-level shortcuts. Inside a block editor the delegate sees these keys too, because
    // TextEdit binds Ctrl+K and Ctrl+B itself, and which of the two the key reaches first is
    // not ours to rely on — so both call claimShortcutAction(): whichever arrives first does
    // the thing, the other stands down within the same press. Outside an editor only the
    // window shortcut is in reach. A modal dialog keeps its own keys instead.
    property var shortcutsReturnItem: null
    property int shortcutsReturnRow: -1
    property bool shortcutActionDone: false

    function claimShortcutAction() {
        if (root.shortcutActionDone) {
            return false
        }
        root.shortcutActionDone = true
        Qt.callLater(function () { root.shortcutActionDone = false })
        return true
    }

    function modalDialogOpen() {
        return shortcutsHelpDialog.opened || dumpDialog.opened || aiReviewDialog.opened
               || aiPendingChooser.opened || fontDialog.opened
               || renamePageDialog.opened || deletePageDialog.opened || newBoardDialog.opened
               || importModeChooser.opened || confirmRestore.opened || confirmReplace.opened
               || blockPicker.opened || datePopup.opened || pageMenu.opened
    }

    function fieldFocused() {
        return searchField.activeFocus || renamePageDialog.fieldFocused
               || newBoardDialog.fieldFocused || blockPicker.fieldFocused
               || fontDialog.fieldFocused || dumpDialog.fieldFocused || aiReviewDialog.fieldFocused
    }

    // The block a shortcut can act on without an editor: the live editing row, else the row
    // that last held the caret. A heading or a read-only row is never a valid target.
    function currentBlockRow() {
        const candidate = root.editingRow >= 0 ? root.editingRow : root.focusRow
        if (candidate < 0 || candidate >= list.count) {
            return -1
        }
        const item = list.itemAtIndex(candidate)
        return item && item.isBlock ? candidate : -1
    }

    function refuseRemoteDay() {
        journal.show_note(qsTr("could not toggle remote: no journal day in view"))
        if (root.settingsOpen) {
            settingsPage.scrollToBottom()
        }
    }

    // The toggle lives here because the keyboard is its only traveller: a saved remote becomes no
    // saved mode, and no saved mode or a saved office becomes remote. The journal never writes
    // office; only the statistics calendar pins an office day.
    function nextDayMode(current) {
        return current === "remote" ? "" : "remote"
    }

    function isoToday() {
        return Qt.formatDate(new Date(), "yyyy-MM-dd")
    }

    // The result of a toggle, announced where a refusal already speaks. A future date is planned,
    // so it says so; a day with no text blocks does not count yet, so it says when it will.
    function announceDayMode(date, mode, written) {
        root.announceDayModeFor(date, mode, written, Qt.formatDate(new Date(), "yyyy-MM-dd"))
    }

    function announceDayModeFor(date, mode, written, today) {
        let text = mode === "remote" ? qsTr("%1 remote").arg(date)
                                     : qsTr("%1 office").arg(date)
        if (date > today) {
            text += qsTr(" (planned)")
        }
        if (!written) {
            text += qsTr(" \u2014 will count once the day has notes")
        }
        journal.show_note(text)
    }

    function toggleRemoteDay() {
        if (root.modalDialogOpen() || !root.claimShortcutAction()) {
            return
        }
        if (root.remoteStatsOpen) {
            if (!remoteStatsPage.toggleFocusedCalendarDay()) {
                root.refuseRemoteDay()
            }
        } else if (root.settingsOpen) {
            root.refuseRemoteDay()
        } else if (journal.view === "journal") {
            const row = root.currentBlockRow()
            const item = row >= 0 ? list.itemAtIndex(row) : null
            if (!item || item.rowDate === "") {
                root.refuseRemoteDay()
            } else {
                const next = root.nextDayMode(item.rowDayMode)
                root.announceDayMode(item.rowDate, next, item.rowWritten)
                root.rebuilding = true
                journal.set_day_mode(item.rowDate, next)
            }
        } else if (journal.view === "page" && root.isDateName(journal.page_name)) {
            const row = root.currentBlockRow()
            const item = row >= 0 ? list.itemAtIndex(row) : null
            const next = root.nextDayMode(journal.page_day_mode)
            root.announceDayMode(journal.page_name, next, item ? item.rowWritten : true)
            root.rebuilding = true
            journal.set_day_mode(journal.page_name, next)
        } else {
            root.refuseRemoteDay()
        }
    }

    function scheduleCurrentBlock() {
        if (root.modalDialogOpen() || root.settingsOpen || root.remoteStatsOpen
                || root.fieldFocused()) {
            return
        }
        if (journal.view === "board" || journal.view === "search") {
            return
        }
        const row = root.currentBlockRow()
        if (row >= 0 && root.claimShortcutAction()) {
            datePopup.openFor(row)
        }
    }

    function refuseFold(message) {
        journal.show_note(message)
        if (root.settingsOpen) {
            settingsPage.scrollToBottom()
        }
    }

    // Ctrl+. folds the current block the way the chevron does. The editor and the window shortcut
    // share the claim, so one press folds exactly once whichever sees it first. Behind a modal the
    // key is not ours at all; in Settings, on the board, in the search results, or in a text field
    // there is no block to fold, and that refusal goes to the note line rather than vanishing.
    function foldCurrentBlock() {
        if (root.modalDialogOpen()) {
            return
        }
        if (!root.claimShortcutAction()) {
            return
        }
        if (root.settingsOpen || root.remoteStatsOpen || root.fieldFocused()
                || journal.view === "board" || journal.view === "search") {
            root.refuseFold(qsTr("could not fold: no current block"))
            return
        }
        const row = root.currentBlockRow()
        if (row < 0) {
            root.refuseFold(qsTr("could not fold: no current block"))
            return
        }
        const item = list.itemAtIndex(row)
        if (!item || !item.rowFoldable) {
            root.refuseFold(qsTr("could not fold: this block has no children"))
            return
        }
        // Flush pending text the way Tab and Ctrl+Z do, so the fold never lands on stale text and
        // the caret comes back into this same block after the rebuild.
        if (item.stopPendingSave) {
            item.stopPendingSave()
        }
        const editor = item.blockEditor
        root.focusRow = row
        root.rebuilding = true
        root.wantsFocus = true
        if (editor && editor.text !== item.rowText) {
            root.focusCursor = editor.cursorPosition
            journal.edit(row, editor.text)
        }
        root.toggleFold(row, item.rowDepth, item.rowCollapsed)
    }

    function openShortcutsHelp() {
        if (shortcutsHelpDialog.opened || root.modalDialogOpen()) {
            return
        }
        root.closeSlash()
        root.closeLinkMenu()
        root.shortcutsReturnItem = root.activeFocusItem ? root.activeFocusItem : null
        root.shortcutsReturnRow = root.editingRow >= 0 ? root.editingRow : root.focusRow
        shortcutsHelpDialog.open()
        shortcutsHelpDialog.focusContent()
    }

    function restoreShortcutsFocus() {
        const item = root.shortcutsReturnItem
        const row = root.shortcutsReturnRow
        root.shortcutsReturnItem = null
        root.shortcutsReturnRow = -1
        if (item !== null && item !== undefined) {
            try {
                item.forceActiveFocus()
                if (item.activeFocus) {
                    return
                }
            } catch (error) {
            }
        }
        if (row >= 0 && row < list.count) {
            const target = list.itemAtIndex(row)
            if (target && target.isBlock) {
                root.focusBlock(row)
            }
        }
    }

    Shortcut {
        sequences: ["Ctrl+K"]
        context: Qt.WindowShortcut
        onActivated: {
            if (!root.modalDialogOpen() && root.claimShortcutAction()) {
                root.focusSearch()
            }
        }
    }

    Shortcut {
        sequences: ["Ctrl+B"]
        context: Qt.WindowShortcut
        onActivated: {
            if (!root.modalDialogOpen() && root.claimShortcutAction()) {
                root.sidebarOpen = !root.sidebarOpen
            }
        }
    }

    Shortcut {
        sequences: ["Alt+Left"]
        context: Qt.WindowShortcut
        onActivated: root.navigateBack()
    }

    Shortcut {
        sequences: ["Alt+Right"]
        context: Qt.WindowShortcut
        onActivated: root.navigateForward()
    }

    Shortcut {
        sequences: ["Ctrl+Shift+R"]
        context: Qt.WindowShortcut
        onActivated: root.toggleRemoteDay()
    }

    // Escape closes the statistics page from anywhere inside it. The page's own key handler only
    // sees the press while the page itself holds focus; a focused pill between them swallows the
    // route there, so the window shortcut carries it instead.
    Shortcut {
        sequences: ["Escape"]
        context: Qt.WindowShortcut
        enabled: root.remoteStatsOpen
        onActivated: {
            if (!root.modalDialogOpen()) {
                root.closeRemoteStats()
            }
        }
    }

    Shortcut {
        sequences: ["Ctrl+Shift+T"]
        context: Qt.WindowShortcut
        onActivated: {
            if (root.claimShortcutAction()) {
                root.toggleThemePicker()
            }
        }
    }

    Shortcut {
        sequences: ["Ctrl+Shift+S"]
        context: Qt.WindowShortcut
        onActivated: root.scheduleCurrentBlock()
    }

    Shortcut {
        sequences: ["Ctrl+."]
        context: Qt.WindowShortcut
        onActivated: root.foldCurrentBlock()
    }

    Shortcut {
        sequences: ["Ctrl+/"]
        context: Qt.WindowShortcut
        onActivated: root.openShortcutsHelp()
    }

    function firstBlockRow() {
        for (let i = 0; i < list.count; i++) {
            const item = list.itemAtIndex(i)
            if (item && item.isBlock) {
                return i
            }
        }
        return 1
    }

    // Clicking a rendered block enters edit mode at the caret the click landed on. Focus is taken in the
    // same event, not on the next frame: a keystroke typed the instant the block is clicked has to land
    // in it, and a frame's delay loses the character. The deferred attempt stays for the case where the
    // delegate for that row is not instantiated yet.
    function beginEdit(row, caret) {
        root.closeSlash()
        root.closeLinkMenu()
        root.editingRow = row
        root.focusRow = row
        root.focusCursor = Math.max(0, caret)
        root.wantsFocus = true
        root.focusRetries = 0
        if (!root.focusBlock(row)) {
            Qt.callLater(root.focusBlock, row)
        }
    }

    function focusBlock(row) {
        if (row < 0 || row >= list.count) {
            return false
        }
        // Moving the caret into a block — with the arrow keys, or after a rebuild — is editing it, so
        // the row shows its editor rather than its rendered form.
        root.editingRow = row
        root.focusRow = row
        root.wantsFocus = true
        list.currentIndex = row
        list.positionViewAtIndex(row, ListView.Contain)

        const item = list.itemAtIndex(row)
        if (item && item.blockEditor && !item.isHeading) {
            item.blockEditor.forceActiveFocus()
            if (root.focusTerm !== "") {
                const at = item.blockEditor.text.toLowerCase().indexOf(root.focusTerm.toLowerCase())
                if (at >= 0) {
                    root.focusCursor = at
                }
                root.focusTerm = ""
            }
            root.focusCursor = Math.min(root.focusCursor, item.blockEditor.length)
            item.blockEditor.cursorPosition = root.focusCursor
            return true
        }

        // The delegate for this row is not instantiated yet; try again on the next frame.
        if (root.focusRetries < 8) {
            root.focusRetries += 1
            focusRetry.restart()
        }
        return false
    }

    Timer {
        id: focusRetry
        interval: 16
        onTriggered: root.focusBlock(root.focusRow)
    }

    function formatDay(iso) {
        if (!iso) return ""
        return Qt.formatDate(new Date(iso + "T12:00:00"), "MMM d")
    }

    function isDateName(name) {
        return /^\d{4}-\d{2}-\d{2}$/.test(name)
    }

    // A page name cannot carry brackets or a line break: the `[[` token parser cuts at them, and
    // Ctrl+K must not offer to create a name it could never write back as a link.
    function invalidPageQuery(query) {
        return query.includes("[") || query.includes("]")
                || query.includes("\n") || query.includes("\r")
    }

    // The stored spelling of a board name, or "" when the name is not a board. Names are unique by
    // name_key, so the comparison is case-insensitive.
    function boardNameFor(name) {
        const wanted = name.trim().toLowerCase()
        for (let index = 0; index < root.boardNames.length; index++) {
            if (root.boardNames[index].toLowerCase() === wanted) return root.boardNames[index]
        }
        return ""
    }

    function isBoardName(name) {
        return root.boardNameFor(name) !== ""
    }

    function isCurrentPage(name) {
        return root.namedPageHeaderVisible
                && journal.page_name.toLowerCase() === name.toLowerCase()
    }

    function offersDayMode(kind, date) {
        return (kind === "heading" && journal.view === "journal")
               || (kind === "page-header" && date !== "")
    }

    // A JSON property from the journal model, or null when it is empty or malformed.
    function remoteValue(text) {
        if (!text) return null
        try {
            return JSON.parse(text)
        } catch (error) {
            return null
        }
    }

    // ---- the slash menu ----------------------------------------------------------------------
    // Typing "/" where it begins a word opens a list of the block's commands beside the caret. The
    // state lives on the window, not in a delegate: every save rebuilds the delegates, and the menu has
    // to outlive the editor the caret is in.
    property int slashRow: -1
    property int slashStart: -1
    property int slashEnd: -1
    property var slashItems: []
    property int slashSelected: 0
    property point slashAnchor: Qt.point(0, 0)
    // The block's text, and the text the store holds, as of the last refresh: what closing has to write,
    // and what it may skip writing.
    property string slashText: ""
    property string slashSaved: ""
    // A command whose dialog is open — what the token was, so accepting rewrites the block in the same
    // step the date lands in, and cancelling leaves the token as typed.
    property var slashPending: null
    // A token the user backed out of — Esc, a cancelled dialog, a refused pick. It stays
    // ordinary text: restoring the caret into it must not reopen the menu it just left,
    // or the next Enter picks the command again instead of splitting the block. The
    // dismissal holds only for that exact token; typing on changes it and reopens.
    property var slashDismissed: null

    function dismissSlash(row, start, end) {
        root.slashDismissed = { row: row, start: start, end: end }
    }

    function slashDismissedMatches(row, token) {
        const dismissed = root.slashDismissed
        return dismissed !== null && dismissed.row === row
                && dismissed.start === token.start && dismissed.end === token.end
    }

    property bool dumpReady: false
    property string dumpHint: ""
    property int dumpGeneration: -1
    property int dumpRow: -1
    property var dumpChecked: ({})
    property var dumpState: ({ ready: false, hint: "", pending: false, sheet: null,
                                    applying: false, error: "", raw: "" })

    // The one AI state JSON the sub-view, strip and chooser render from.
    property var aiState: ({ enabled: true, language: "auto", confirm_before_send: true,
                             pending_runs: [], pending_total: 0, features: [],
                             provider: { status: "missing", path: "", error: "", host: "",
                                         model: "", session_configured: false },
                             test: { state: "idle", message: "" } })
    property var aiSheet: ({ active: false })
    property var aiSheetReturnItem: null
    property var dayCloseReturn: null
    property bool aiSheetCopied: false
    property string aiSheetStatusText: ""
    property int aiCopySeenNonce: 0
    property int aiSheetSeenGeneration: -1
    property int aiTreeGeneration: -1
    property bool weeklyIncludeDraft: false
    property int weeklyDraftRevision: -1
    property bool weeklyDraftWasStale: false
    property int weeklyStaleAnnounceCount: 0
    property string aiSheetFocusMode: ""
    property int aiSheetFocusGeneration: -1
    property bool digestClearBrief: false
    property string digestTreeSignature: ""
    property bool digestStaleAnnounced: false
    property bool digestSettledFocused: false
    property bool digestBatchSettledAnnounced: false

    function dayCloseAvailable() {
        return root.aiState && root.aiState.enabled === true
                && root.aiFeatureEnabled("day_close")
                && root.aiState.provider && root.aiState.provider.status === "valid"
    }

    function weeklyReviewAvailable() {
        return root.aiState && root.aiState.enabled === true
                && root.aiFeatureEnabled("weekly_review")
                && root.aiState.provider && root.aiState.provider.status === "valid"
    }

    function weeklyDraftButtonEnabled() {
        if (!root.aiFeatureEnabled("weekly_review")) return false
        return root.aiFeatureSetting("weekly_review", "draft_button") === true
    }

    function projectDigestAvailable() {
        return root.aiState && root.aiState.enabled === true
                && root.aiFeatureEnabled("project_digest")
                && root.aiState.provider && root.aiState.provider.status === "valid"
    }

    function projectDigestSlashAvailable() {
        return root.projectDigestAvailable()
                && journal.view === "page"
                && !root.isDateName(journal.page_name || "")
    }

    function projectDigestFeature() {
        const features = root.aiState && root.aiState.features ? root.aiState.features : []
        for (let i = 0; i < features.length; i++) {
            if (features[i].id === "project_digest") return features[i]
        }
        return null
    }

    function projectDigestOptedIn(pageName) {
        if (!pageName) return false
        const feature = root.projectDigestFeature()
        const opted = feature && feature.opted_in_projects ? feature.opted_in_projects : []
        for (let i = 0; i < opted.length; i++) {
            if (opted[i].name === pageName) return true
        }
        return false
    }

    function startProjectDigest(pageName, full, opener) {
        if (!pageName || !root.projectDigestAvailable()) return
        const candidate = (opener !== undefined && opener !== null)
                ? opener : root.activeFocusItem
        root.aiSheetReturnItem = (candidate && typeof candidate.forceActiveFocus === "function")
                ? candidate : null
        root.digestClearBrief = false
        root.digestTreeSignature = ""
        root.digestStaleAnnounced = false
        root.digestSettledFocused = false
        root.digestBatchSettledAnnounced = false
        journal.project_digest(pageName, full === true)
    }

    function toggleDigestOptIn(pageName, opted) {
        if (!pageName) return
        journal.digest_set_opt_in(pageName, opted === true)
    }

    function projectDigestFull() {
        const sheet = root.aiSheet
        if (!sheet || sheet.feature !== "project_digest" || sheet.batch) return
        journal.digest_full(sheet.generation || 0)
    }

    function digestClearAvailable() {
        const sheet = root.aiSheet
        return sheet && sheet.active === true
                && sheet.feature === "project_digest"
                && sheet.mode === "result"
                && sheet.body === "tree"
                && sheet.has_existing_brief === true
                && sheet.empty_reply !== true
                && sheet.stale !== true
    }

    function digestBriefLineIndices() {
        const sheet = root.aiSheet
        if (!sheet || sheet.feature !== "project_digest") return []
        return sheet.brief_line_indices || []
    }

    function digestBriefUnchecked() {
        const indices = root.digestBriefLineIndices()
        for (let i = 0; i < indices.length; i++) {
            if (aiFixtureTree.isLineChecked(indices[i])) return false
        }
        return indices.length > 0
    }

    function digestSelectionHasBriefOrTimeline() {
        const sheet = root.aiSheet
        if (!sheet || sheet.body !== "tree") return false
        const lines = sheet.lines || []
        for (let i = 0; i < lines.length; i++) {
            const badge = lines[i].badge || ""
            if (badge === "Current state" || badge === "Decisions"
                    || badge === "Open questions" || badge === "Timeline") {
                if (aiFixtureTree.isLineChecked(lines[i].index)) return true
            }
        }
        return false
    }

    function hasUncheckedDigestLine() {
        const sheet = root.aiSheet
        if (!sheet || sheet.body !== "tree") return false
        return aiFixtureTree.selectedCount < aiFixtureTree.lineCount
    }

    function digestNoticeText() {
        const sheet = root.aiSheet
        if (!sheet || sheet.feature !== "project_digest") return ""
        if (sheet.mode !== "result") return ""
        if (sheet.stale === true || sheet.empty_reply === true) return ""
        if (sheet.body !== "tree") return ""
        const parts = []
        if (sheet.deferred_notice && sheet.deferred_notice !== "") {
            parts.push(sheet.deferred_notice)
        }
        const keepExisting = sheet.has_existing_brief === true
        const briefOff = sheet.brief_off === true
        const briefLines = sheet.brief_line_indices || []
        const allBriefUnchecked = briefLines.length > 0 && root.digestBriefUnchecked()
        const clearTicked = root.digestClearBrief === true
        const existingKept = keepExisting && !clearTicked
                && (briefLines.length === 0 || allBriefUnchecked)
        if (existingKept) {
            parts.push(qsTr("The existing brief will be kept; unchecked brief lines are not written."))
        }
        if (briefOff) {
            parts.push(qsTr("Brief is off in Settings; the existing brief will be kept."))
        }
        let unchecked = []
        if (root.hasUncheckedDigestLine()) {
            for (let i = 0; i < aiFixtureTree.lineCount; i++) {
                if (!aiFixtureTree.isLineChecked(i)) unchecked.push(i)
            }
        }
        let uncheckedBriefOnly = unchecked.length > 0
        for (let i = 0; i < unchecked.length; i++) {
            if (briefLines.indexOf(unchecked[i]) < 0) uncheckedBriefOnly = false
        }
        if (unchecked.length > 0
                && !(existingKept && uncheckedBriefOnly)
                && !(clearTicked && uncheckedBriefOnly)) {
            parts.push(qsTr("This refresh will be partial; unchecked lines are not written."))
        }
        if (clearTicked) {
            parts.push(qsTr("The existing brief will be cleared; proposed brief lines will not be written."))
        }
        return parts.join(" ")
    }

    function handleDigestClearToggle(checked) {
        if (root.digestClearBrief === checked) return
        root.digestClearBrief = checked
        if (checked) {
            const indices = root.digestBriefLineIndices()
            for (let i = 0; i < indices.length; i++) {
                aiFixtureTree.setLineChecked(indices[i], false, true)
            }
            standupClipboard.announce(
                qsTr("The existing brief will be cleared. Proposed brief lines will not be written."))
        }
    }

    function handleDigestTreeToggle(index) {
        const sheet = root.aiSheet
        if (!sheet || sheet.feature !== "project_digest") return
        if (root.digestClearBrief === true && aiFixtureTree.isLineChecked(index)
                && (sheet.brief_line_indices || []).indexOf(index) >= 0) {
            root.digestClearBrief = false
        }
    }

    function startRefreshAllDigest() {
        if (!root.projectDigestAvailable()) return
        root.aiSheetReturnItem = root.activeFocusItem
        root.digestClearBrief = false
        journal.digest_refresh_all()
    }

    function openDigestBatchReview(pendingId) {
        if (!pendingId) return
        if (root.aiSheetReturnItem === null) {
            root.aiSheetReturnItem = aiPendingStrip
        }
        journal.review_ai_pending(pendingId)
    }

    function dismissDigestReconciliation() {
        journal.digest_dismiss_reconciliation()
    }

    function startWeeklyReview(opener) {
        if (!root.weeklyReviewAvailable()) return
        const candidate = (opener !== undefined && opener !== null)
                ? opener : root.activeFocusItem
        root.aiSheetReturnItem = (candidate && typeof candidate.forceActiveFocus === "function")
                ? candidate : null
        journal.weekly_review()
    }

    function selectWeeklyWeek(choice) {
        const sheet = root.aiSheet
        if (!sheet || sheet.feature !== "weekly_review") return
        journal.weekly_select_week(sheet.generation || 0, choice)
    }

    function retryWeeklyDraft() {
        const sheet = root.aiSheet
        if (!sheet || sheet.feature !== "weekly_review") return
        journal.weekly_draft_start(sheet.generation || 0,
                                   JSON.stringify(aiFixtureTree.acceptedIndices()))
    }

    function handleWeeklyTreeToggle() {
        const sheet = root.aiSheet
        if (!sheet || sheet.feature !== "weekly_review" || sheet.mode !== "result") return
        if (sheet.draft !== null && sheet.draft !== undefined) {
            journal.weekly_draft_selection_changed(sheet.generation || 0)
        }
    }

    function copyPlainText(text, message) {
        standupClipboard.text = text === undefined || text === null ? "" : String(text)
        standupClipboard.selectAll()
        standupClipboard.copy()
        if (message && message !== "") standupClipboard.announce(message)
    }

    function aiFeatureSetting(id, key) {
        const features = root.aiState && root.aiState.features ? root.aiState.features : []
        for (let i = 0; i < features.length; i++) {
            if (features[i].id !== id) continue
            const settings = features[i].settings || []
            for (let j = 0; j < settings.length; j++) {
                if (settings[j].key === key) return settings[j].value
            }
        }
        return undefined
    }

    function dayCloseStandupEnabled() {
        if (!root.aiFeatureEnabled("day_close")) return false
        return root.aiFeatureSetting("day_close", "standup") !== false
    }

    function setAiSetting(key, value) {
        journal.set_ai_setting(key, value)
    }

    function refreshAiSchedule() {
        journal.ai_tick()
    }

    function isoNextDay(date) {
        if (!date) return ""
        const when = new Date(date + "T12:00:00")
        when.setDate(when.getDate() + 1)
        return Qt.formatDate(when, "yyyy-MM-dd")
    }

    function startDayClose(date, opener) {
        if (!date || !root.isDateName(date) || !root.dayCloseAvailable()) return
        root.dayCloseReturn = opener === undefined ? null : opener
        journal.day_close(date)
    }

    function copyDayCloseStandupFromSheet() {
        const sheet = root.aiSheet
        if (!sheet || sheet.feature !== "day_close") return
        const accepted = aiFixtureTree.acceptedIndices()
        journal.day_close_copy_standup(sheet.generation || 0, JSON.stringify(accepted))
    }

    function copyDayCloseStandupRoot(blockId, date) {
        if (!root.dayCloseAvailable()) return
        journal.day_close_copy_standup_root(blockId)
    }

    function handleAiCopy() {
        let copy = null
        try {
            copy = JSON.parse(journal.ai_copy)
        } catch (error) {
            copy = null
        }
        if (copy === null || copy.nonce === root.aiCopySeenNonce) return
        root.aiCopySeenNonce = copy.nonce
        standupClipboard.text = copy.text || ""
        standupClipboard.selectAll()
        standupClipboard.copy()
        const sentence = copy.sentence || ""
        if (sentence !== "") standupClipboard.announce(sentence)
        if (copy.source === "sheet") {
            root.aiSheetCopied = true
            root.aiSheetStatusText = sentence
            aiSheetCopyReset.restart()
        }
    }

    function restoreDayCloseFocus(target) {
        if (target === null || target === undefined) return
        if (target.kind === "heading") {
            root.holdDayCloseFocus(target.date)
            return
        }
        if (target.kind === "editor") {
            let row = journal.row_for_block(target.blockId)
            if (row < 0 && target.row !== undefined) row = target.row
            if (row >= 0) root.beginEdit(row, 0)
        }
    }

    function refreshAiState() {
        let parsed = null
        try {
            parsed = JSON.parse(journal.ai_state)
        } catch (error) {
            parsed = null
        }
        if (parsed === null || typeof parsed !== "object") {
            parsed = { enabled: true, language: "auto", confirm_before_send: true,
                       pending_runs: [], pending_total: 0, features: [],
                       provider: { status: "missing", path: "", error: "", host: "",
                                   model: "", session_configured: false },
                       test: { state: "idle", message: "" } }
        }
        root.aiState = parsed
    }

    function syncAiSheet() {
        let sheet = { active: false }
        try {
            sheet = JSON.parse(journal.ai_sheet)
        } catch (error) {
            sheet = { active: false }
        }
        if (sheet === null || typeof sheet !== "object") {
            sheet = { active: false }
        }
        root.aiSheet = sheet
        if (sheet.active) {
            const generation = sheet.generation || 0
            const newGeneration = generation !== root.aiSheetSeenGeneration
            if (newGeneration) {
                root.aiSheetSeenGeneration = generation
                root.aiSheetCopied = false
                root.aiSheetStatusText = ""
                root.digestStaleAnnounced = false
                root.digestSettledFocused = false
                root.digestBatchSettledAnnounced = false
            }
            if (sheet.feature === "project_digest") {
                root.weeklyIncludeDraft = false
                root.weeklyDraftRevision = -1
                root.weeklyDraftWasStale = false
                if (sheet.mode === "result" && sheet.body === "tree") {
                    const signature = JSON.stringify(sheet.lines || [])
                    if (generation !== root.aiTreeGeneration
                            || signature !== root.digestTreeSignature) {
                        root.aiTreeGeneration = generation
                        root.digestTreeSignature = signature
                        aiFixtureTree.setLines(sheet.lines || [])
                        root.digestClearBrief = false
                    }
                } else if (newGeneration && sheet.mode !== "confirm") {
                    root.aiTreeGeneration = -1
                    root.digestTreeSignature = ""
                    aiFixtureTree.setLines([])
                    root.digestClearBrief = false
                }
                if (sheet.stale === true && !root.digestStaleAnnounced) {
                    root.digestStaleAnnounced = true
                    standupClipboard.announce(sheet.stale_sentence
                        || qsTr("The digest or its sources changed since this sheet was prepared; re-run the refresh."))
                }
                if (sheet.batch && sheet.batch.settled === true) {
                    if (!root.digestBatchSettledAnnounced) {
                        root.digestBatchSettledAnnounced = true
                        if (sheet.sentence && sheet.sentence !== "") {
                            standupClipboard.announce(sheet.sentence)
                        }
                    }
                    if (sheet.mode === "result" && !root.digestSettledFocused) {
                        root.digestSettledFocused = true
                        aiSheetFocus.restart()
                    }
                }
            } else if (sheet.feature === "weekly_review") {
                const draft = sheet.draft === undefined ? null : sheet.draft
                const revision = draft !== null ? (draft.revision || 0) : -1
                if (revision !== root.weeklyDraftRevision) {
                    root.weeklyDraftRevision = revision
                    root.weeklyIncludeDraft = false
                }
                if (draft !== null && draft.stale === true) {
                    root.weeklyIncludeDraft = false
                    if (!root.weeklyDraftWasStale && draft.text && draft.text !== "") {
                        root.weeklyDraftWasStale = true
                        root.weeklyStaleAnnounceCount += 1
                        standupClipboard.announce(
                            qsTr("The update draft is out of date. Draft it again before including it."))
                    }
                } else if (draft !== null) {
                    root.weeklyDraftWasStale = false
                }
                if (sheet.body === "tree" && sheet.mode === "result"
                        && root.aiTreeGeneration !== generation) {
                    root.aiTreeGeneration = generation
                    aiFixtureTree.setLines(sheet.lines || [])
                }
            } else {
                root.weeklyIncludeDraft = false
                root.weeklyDraftRevision = -1
                root.weeklyDraftWasStale = false
                if (sheet.body === "tree") {
                    root.aiTreeGeneration = generation
                    aiFixtureTree.setLines(sheet.lines || [])
                } else {
                    root.aiTreeGeneration = -1
                    aiFixtureTree.setLines([])
                }
            }
            if (!aiReviewDialog.opened) {
                if (root.aiSheetReturnItem === null) {
                    root.aiSheetReturnItem = root.activeFocusItem
                }
                aiReviewDialog.open()
            }
            const mode = sheet.mode || ""
            if (!aiReviewDialog.opened || generation !== root.aiSheetFocusGeneration
                    || mode !== root.aiSheetFocusMode) {
                root.aiSheetFocusGeneration = generation
                root.aiSheetFocusMode = mode
                if (!aiReviewDialog.preferExtraActionFocus) {
                    aiSheetFocus.restart()
                }
            }
        } else {
            root.aiTreeGeneration = -1
            root.digestTreeSignature = ""
            root.weeklyIncludeDraft = false
            root.weeklyDraftRevision = -1
            root.weeklyDraftWasStale = false
            root.aiSheetFocusMode = ""
            root.aiSheetFocusGeneration = -1
            root.digestClearBrief = false
            root.digestStaleAnnounced = false
            root.digestSettledFocused = false
            root.digestBatchSettledAnnounced = false
            aiFixtureTree.setLines([])
            if (aiReviewDialog.opened) {
                aiReviewDialog.close()
            }
            if (root.dayCloseReturn !== null) {
                const target = root.dayCloseReturn
                root.dayCloseReturn = null
                root.aiSheetReturnItem = null
                Qt.callLater(function () { root.restoreDayCloseFocus(target) })
            } else if (root.aiSheetReturnItem !== null) {
                const returnItem = root.aiSheetReturnItem
                root.aiSheetReturnItem = null
                Qt.callLater(function () {
                    if (returnItem && typeof returnItem.forceActiveFocus === "function") {
                        returnItem.forceActiveFocus()
                    }
                })
            }
        }
    }

    function openAiPending(id, opener) {
        const candidate = (opener !== undefined && opener !== null)
                ? opener : root.activeFocusItem
        root.aiSheetReturnItem = (candidate && typeof candidate.forceActiveFocus === "function")
                ? candidate : null
        journal.review_ai_pending(id)
    }

    function openAiPendingFromChooser(id) {
        if (root.aiSheetReturnItem === null) {
            root.aiSheetReturnItem = aiPendingStrip
        }
        journal.review_ai_pending(id)
    }

    function openAiPendingFromStrip() {
        const runs = root.aiState && root.aiState.pending_runs
                   ? root.aiState.pending_runs : []
        if (runs.length === 0) {
            return
        }
        if (runs.length === 1) {
            root.openAiPending(runs[0].id, aiPendingStrip)
        } else {
            root.aiSheetReturnItem = aiPendingStrip
            aiPendingChooser.open()
        }
    }

    function aiSheetAccept(generation, accepted) {
        journal.ai_sheet_accept(generation, accepted === undefined ? "[]" : accepted)
    }

    function aiSheetReject(generation) {
        journal.ai_sheet_reject(generation)
    }

    Timer {
        id: aiSheetFocus
        interval: 50
        repeat: false
        onTriggered: if (aiReviewDialog.opened) aiReviewDialog.focusInitial()
    }

    Timer {
        id: aiSheetCopyReset
        interval: 2000
        repeat: false
        onTriggered: root.aiSheetCopied = false
    }

    TextEdit {
        id: standupClipboard
        visible: false
        width: 0
        height: 0
        readOnly: true

        function announce(message) {
            Accessible.announce(message)
        }
    }

    Timer {
        interval: 300000
        running: true
        repeat: true
        onTriggered: if (journal.ready) journal.ai_tick()
    }

    // Typing `[[` or `#` opens completion over the names core ranks for the query. The state lives
    // here for the same reason the slash menu does: a save rebuilds the delegates, and the menu must
    // outlive them. `linkKind` is core's word for which menu this is — QML never infers it.
    property int linkRow: -1
    property var linkEditor: null
    property var linkSave: null
    property string linkKind: ""
    property int linkStart: -1
    property int linkEnd: -1
    property string linkQuery: ""
    property var linkItems: []
    property string linkCreateName: ""
    property int linkTotal: 0
    property int linkSelected: -1
    // Set when an empty answer is about to hide the popup: that close is the list going empty,
    // not the user leaving the token, so `onClosed` must not tear the menu state down with it.
    property bool linkIgnoreClose: false
    property point linkAnchor: Qt.point(0, 0)

    // Every block command. `match` is what typing after the "/" filters on, so "/sch" and "/due" both
    // find Scheduled while the name stays short.
    readonly property var blockCommands: [
        { name: "Task", description: qsTr("Mark this block as a task"), match: "todo task", action: "task" },
        { name: "Done", description: qsTr("Mark this block as done"), match: "done complete", action: "done" },
        { name: "Remove task", description: qsTr("Clear the task state"), match: "remove status clear marker remove task", action: "remove-task" },
        { name: "Scheduled", description: qsTr("Pick the date this block is due"), match: "scheduled schedule due", action: "scheduled" },
        { name: "Clear date", description: qsTr("Take the scheduled date off"), match: "clear date scheduled", action: "no-scheduled" },
        { name: "Today", description: qsTr("Link to today's journal day"), match: "today", action: "today" },
        { name: "Tomorrow", description: qsTr("Link to tomorrow's day"), match: "tomorrow", action: "tomorrow" },
        { name: "Pick a date", description: qsTr("Link to a day you choose"), match: "date pick calendar", action: "pick-date" },
        { name: "Code block", description: qsTr("Start a fenced code block"), match: "code fence snippet", action: "code" },
        { name: "Image", description: qsTr("Insert an image from a file"), match: "image picture photo screenshot", action: "image" },
        { name: "Time", description: qsTr("Insert the current time"), match: "time now clock", action: "time" },
        { name: "Dump and sort", description: qsTr("Turn this block into a tree"), match: "dump sort tidy ai", action: "dump" },
        { name: "Close the day", description: qsTr("Draft this day's close with AI"), match: "close day", action: "close-day", needsDate: true },
        { name: "Refresh digest", description: qsTr("Refresh this page's digest with AI"), match: "digest refresh project", action: "digest", needsNamedPage: true },
        { name: "Fold/Unfold block", description: qsTr("Fold or unfold this block"), match: "fold unfold collapse expand", action: "fold" },
        { name: "Delete block", description: qsTr("Delete this block and its children"), match: "delete remove", action: "delete" },
        { name: "Indent block", description: qsTr("Indent this block"), match: "indent nest", action: "indent" },
        { name: "Outdent block", description: qsTr("Outdent this block"), match: "outdent unindent", action: "outdent" }
    ]

    function aiFeatureEnabled(id) {
        const features = root.aiState && root.aiState.features ? root.aiState.features : []
        for (let i = 0; i < features.length; i++) {
            if (features[i].id === id) {
                return features[i].enabled === true
            }
        }
        return false
    }

    function aiFeatureActive(id) {
        return root.aiState && root.aiState.enabled === true && root.aiFeatureEnabled(id)
    }

    function availableBlockCommands() {
        return root.blockCommands.filter(function (command) {
            if (command.action === "dump") return root.aiFeatureActive("dump")
            if (command.action === "close-day") return root.dayCloseAvailable()
            if (command.action === "digest") return root.projectDigestSlashAvailable()
            return true
        })
    }

    // A run of non-whitespace text that begins with "/" is a command token, so "/" at the start of a
    // block or after a space opens the menu — and "and/or" or a URL never does.
    function slashTokenAt(text, caret) {
        let start = caret
        while (start > 0 && !/[\s]/.test(text.charAt(start - 1))) {
            start -= 1
        }
        if (text.charAt(start) !== "/") {
            return null
        }
        return { start: start, end: caret, query: text.substring(start + 1, caret) }
    }

    // What the query leaves of the command list, in table order: a word of its name or of its `match`
    // string has to start with what was typed.
    function slashMatches(query, date) {
        const needle = query.toLowerCase()
        let found = []
        const commands = root.availableBlockCommands()
        for (let i = 0; i < commands.length; i++) {
            const command = commands[i]
            if (command.needsDate === true && !root.isDateName(date || "")) continue
            if (command.needsNamedPage === true && !root.projectDigestSlashAvailable()) continue
            const words = (command.name + " " + command.match).toLowerCase().split(" ")
            for (let w = 0; w < words.length; w++) {
                if (words[w].startsWith(needle)) {
                    found.push(command)
                    break
                }
            }
        }
        return found
    }

    // Open (or move) the menu for the token the caret is in. `anchor` is the caret's rectangle in the
    // window, so the list sits under the character being typed rather than under the block.
    function openSlash(row, token, text, saved, anchor, date) {
        root.slashRow = row
        root.slashStart = token.start
        root.slashEnd = token.end
        root.slashText = text
        root.slashSaved = saved
        root.slashAnchor = anchor
        root.slashItems = root.slashMatches(token.query, date)
        root.slashSelected = 0
    }

    // Forget the menu without writing anything: the text keeps changing under it, or the caret left the
    // token and the ordinary debounce will save as usual.
    function dropSlash() {
        root.slashRow = -1
        root.slashItems = []
    }

    // Leave the menu from somewhere that is about to take the editor away: the token stays as ordinary
    // text, and has to be written here because saving is held while the menu is open.
    function closeSlash() {
        if (root.slashRow < 0) {
            return
        }
        const row = root.slashRow
        const text = root.slashText
        const saved = root.slashSaved
        root.dropSlash()
        if (text !== saved && !root.rebuilding) {
            root.rebuilding = true
            journal.edit(row, text)
        }
    }

    // Where the caret sits in the window, in the overlay's own coordinates: the menu hangs from the
    // character being typed rather than from the block, so it follows the text.
    function caretAnchor(editor) {
        const rect = editor.positionToRectangle(editor.cursorPosition)
        return editor.mapToItem(Overlay.overlay, rect.x, rect.y + rect.height + 4)
    }

    function closeLinkMenu() {
        if (root.linkRow < 0) {
            return
        }
        if (root.linkSave !== null) {
            root.linkSave.restart()
            root.linkSave = null
        }
        root.linkRow = -1
        root.linkEditor = null
        root.linkKind = ""
        root.linkItems = []
        root.linkCreateName = ""
        root.linkTotal = 0
        root.linkSelected = -1
        root.linkIgnoreClose = false
        if (linkMenu.opened) {
            linkMenu.close()
        }
    }

    // Core has answered a completion query: paint exactly the names it returned, and only while
    // they still answer the token under the caret. An answer for an earlier query — typing does
    // not wait for the worker — is dropped rather than shown.
    function applyLinkCompletion(body) {
        if (root.linkRow < 0 || body.kind !== root.linkKind || body.query !== root.linkQuery) {
            return
        }
        const names = body.names || []
        const trimmed = root.linkQuery.trim()
        const create = body.kind === "link" && names.length === 0
                && trimmed !== "" && !root.invalidPageQuery(trimmed) ? trimmed : ""
        // The menu only closes here when there is nothing to paint: names or a create row.
        if (names.length === 0 && create === "" && linkMenu.opened) {
            root.linkIgnoreClose = true
        }
        root.linkItems = names
        root.linkTotal = body.total || 0
        root.linkCreateName = create
        root.linkSelected = create !== ""
                ? 0 : (root.linkQuery === "" || names.length === 0 ? -1 : 0)
        if (root.linkEditor !== null) {
            root.linkAnchor = root.caretAnchor(root.linkEditor)
        }
        if ((names.length > 0 || create !== "") && !linkMenu.opened) {
            linkMenu.open()
        }
    }

    function syncLink(row, editor, timer) {
        if (root.slashRow >= 0) {
            root.closeLinkMenu()
            return
        }
        const info = journal.link_query(editor.text, editor.cursorPosition)
        if (info === "") {
            root.closeLinkMenu()
            return
        }

        let parsed
        try {
            parsed = JSON.parse(info)
        } catch (error) {
            root.closeLinkMenu()
            return
        }
        if (parsed.kind !== "link" && parsed.kind !== "tag") {
            root.closeLinkMenu()
            return
        }

        // The caret moving inside the same token changes nothing core would answer differently.
        // The start and the editor are still taken from this parse: two identical tokens in one
        // block share a query, and keeping the first token's start would make a commit replace
        // across both of them.
        if (root.linkRow === row && root.linkKind === parsed.kind
                && root.linkQuery === parsed.query) {
            root.linkEditor = editor
            root.linkStart = parsed.start
            root.linkEnd = parsed.end
            root.linkAnchor = root.caretAnchor(editor)
            return
        }

        root.linkRow = row
        root.linkEditor = editor
        root.linkSave = timer
        root.linkKind = parsed.kind
        root.linkStart = parsed.start
        root.linkEnd = parsed.end
        root.linkQuery = parsed.query
        // The previous answer stays painted until the new one lands: clearing here would hide
        // the popup, and its close would tear the menu state down before the answer arrives.
        // Nothing can be committed from the stale rows meanwhile — the selection is cleared,
        // so Enter falls back to the query.
        root.linkSelected = -1
        root.linkAnchor = root.caretAnchor(editor)
        timer.stop()
        journal.request_completion(parsed.kind, parsed.query)
    }

    function commitLink(name) {
        if (root.linkRow < 0 || root.linkEditor === null) {
            return
        }
        let picked = name
        if (picked === undefined || picked === null || picked === "") {
            if (root.linkQuery === "") {
                root.closeLinkMenu()
                return
            }
            picked = root.linkQuery
        }

        const editor = root.linkEditor
        const text = editor.text
        let suffix = text.substring(root.linkEnd)
        if (root.linkKind !== "tag" && suffix.startsWith("]]")) {
            suffix = suffix.substring(2)
        }
        const insertion = root.linkKind === "tag" ? "#" + picked : "[[" + picked + "]]"
        editor.text = text.substring(0, root.linkStart) + insertion + suffix
        editor.cursorPosition = root.linkStart + insertion.length
        root.focusRow = root.linkRow
        root.focusCursor = editor.cursorPosition
        root.unsaved = Object.assign({}, root.unsaved, { [root.linkRow]: editor.text })
        root.closeLinkMenu()
    }

    // Ctrl+V in a block editor. The bridge answers whether the clipboard held an image and no
    // plain text; only then is the press claimed, and the reference lands at the caret as one
    // undo step. A selection is replaced, as a text paste would replace it.
    function pasteImage(row, editor) {
        let text = editor.text
        let caret = editor.cursorPosition
        if (editor.selectedText.length > 0) {
            caret = editor.selectionStart
            text = text.substring(0, editor.selectionStart)
                    + text.substring(editor.selectionEnd)
        }
        const reference = journal.paste_image(row, text, caret)
        if (reference === 0) {
            return false
        }
        if (reference < 0) {
            // Refused before dispatch, note already shown: claim the press so the editor
            // does not also try, and leave the typed text exactly as it is.
            return true
        }
        root.dropUnsavedRow(row)
        root.editingRow = row
        root.focusRow = row
        root.focusCursor = caret + reference
        root.wantsFocus = true
        root.rebuilding = true
        return true
    }

    // Files dropped on a block: the images append to its text in drop order as one undo step,
    // each non-image refused by name on the note line while the rest still land. Refusals are
    // asked about first, so a drop of nothing but refusals writes nothing at all.
    function dropImages(row, text, paths) {
        const item = list.itemAtIndex(row)
        if (!item || !item.isBlock) {
            return
        }
        const accepted = []
        const refusals = []
        for (const path of paths) {
            const refusal = journal.image_file_refusal(path)
            if (refusal === "") {
                accepted.push(path)
            } else {
                const parts = path.split("/")
                refusals.push(parts[parts.length - 1] + ": " + refusal)
            }
        }
        if (refusals.length > 0) {
            journal.show_note(qsTr("could not attach %1").arg(refusals.join("; ")))
        }
        if (accepted.length === 0) {
            return
        }
        let content = text
        if (content !== "" && !content.endsWith(" ") && !content.endsWith("\n")) {
            content += " "
        }
        root.dropUnsavedRow(row)
        root.rebuilding = true
        journal.attach_image_files(row, content, content.length, JSON.stringify(accepted))
    }

    // /Image: the token waits while the picker is open, like the date dialog's. The picker is
    // a native modal, so opening it is its own step: the live test drives the pick directly
    // rather than blocking on a dialog no harness can answer.
    function beginImagePick(openPicker) {
        root.slashPending = {
            row: root.slashRow,
            start: root.slashStart,
            end: root.slashEnd,
            text: root.slashText,
            saved: root.slashSaved,
            purpose: "image"
        }
        root.dropSlash()
        if (openPicker) {
            // Next turn, like the date dialog: the menu is closing under this key press.
            Qt.callLater(imageFile.open)
        }
    }

    function pickImageFile(path) {
        const pending = root.slashPending
        root.slashPending = null
        if (pending === null) {
            return
        }
        const refusal = journal.image_file_refusal(path)
        if (refusal !== "") {
            // The token stays as ordinary text and is written, like cancelling the date
            // dialog; the refusal is one quiet line naming the file.
            const parts = path.split("/")
            journal.show_note(qsTr("could not attach %1: %2")
                              .arg(parts[parts.length - 1]).arg(refusal))
            root.dismissSlash(pending.row, pending.start, pending.end)
            root.editingRow = pending.row
            root.focusRow = pending.row
            root.focusCursor = pending.end
            root.wantsFocus = true
            if (pending.text !== pending.saved) {
                root.rebuilding = true
                journal.edit(pending.row, pending.text)
            }
            return
        }
        const rewritten = pending.text.substring(0, pending.start)
                + pending.text.substring(pending.end)
        root.dropUnsavedRow(pending.row)
        root.editingRow = pending.row
        root.focusRow = pending.row
        root.wantsFocus = true
        root.rebuilding = true
        // The bridge answers the reference's real length, alt sanitised as inserted.
        root.focusCursor = pending.start
                + journal.attach_image_file(pending.row, rewritten, pending.start, path)
    }

    function cancelImagePick() {
        const pending = root.slashPending
        root.slashPending = null
        if (pending !== null) {
            root.dismissSlash(pending.row, pending.start, pending.end)
            root.editingRow = pending.row
            root.focusRow = pending.row
            root.focusCursor = pending.end
            root.wantsFocus = true
            if (pending.text !== pending.saved) {
                root.rebuilding = true
                journal.edit(pending.row, pending.text)
            }
        }
    }

    // The block's text with the token swapped for `replacement`; the whole point of the menu is that the
    // token does not survive the command.
    function slashRewrite(replacement) {
        return root.slashText.substring(0, root.slashStart) + replacement
                + root.slashText.substring(root.slashEnd)
    }

    function isoAfter(days) {
        const when = new Date()
        when.setDate(when.getDate() + days)
        return Qt.formatDate(when, "yyyy-MM-dd")
    }

    // Pick a dialog command off the menu: the token waits, and the dialog's accept rewrites the block in
    // the same step the date lands in.
    function slashDialog(purpose) {
        root.slashPending = {
            row: root.slashRow,
            start: root.slashStart,
            end: root.slashEnd,
            text: root.slashText,
            saved: root.slashSaved,
            purpose: purpose
        }
        const row = root.slashRow
        root.dropSlash()
        // Next turn, not this one: the menu is closing as part of this key press, and a dialog opened
        // under it while the overlay is still tearing that popup down ends up with the focus but not
        // the keys — Enter then goes nowhere at all.
        Qt.callLater(datePopup.openFor, row, purpose)
    }

    function dropUnsavedRow(row) {
        const unsaved = ({})
        for (const key in root.unsaved) {
            if (Number(key) !== row) {
                unsaved[key] = root.unsaved[key]
            }
        }
        root.unsaved = unsaved
    }

    // A slash command QML refuses itself: the typed text (token included) is kept as ordinary text
    // and written the way leaving the menu writes it, and the refusal goes to the note line. The
    // row survives, so nothing the user typed is lost with the command.
    function refuseSlash(message) {
        const row = root.slashRow
        if (row < 0) {
            return
        }
        const text = root.slashText
        const saved = root.slashSaved
        const caret = root.slashEnd
        root.dismissSlash(row, root.slashStart, root.slashEnd)
        root.dropSlash()
        root.editingRow = row
        root.focusRow = row
        root.focusCursor = caret
        root.wantsFocus = true
        journal.show_note(message)
        if (text !== saved) {
            root.rebuilding = true
            journal.edit(row, text)
        }
    }

    // /fold toggles this block through the chevron's own path. Folding itself stays outside undo;
    // the token's removal is an ordinary edit, written only when the rewritten text differs from
    // what the store holds, so a fold typed after the last save costs no spurious step.
    function foldSlashBlock(row, item) {
        if (!item || !item.rowFoldable) {
            root.refuseSlash(qsTr("could not fold: this block has no children"))
            return
        }
        const rewritten = root.slashRewrite("")
        const editor = item.blockEditor
        root.dropUnsavedRow(row)
        root.dropSlash()
        root.editingRow = row
        root.focusRow = row
        root.focusCursor = root.slashStart
        root.wantsFocus = true
        root.rebuilding = true
        if (rewritten !== root.slashSaved) {
            journal.edit(row, rewritten)
        }
        root.toggleFold(row, item.rowDepth, item.rowCollapsed)
        if (editor) {
            editor.text = rewritten
        }
    }

    // /delete removes this block and its subtree through the Backspace key's own remove. The caret
    // neighbour is worked out before the rows move: the previous editable block, else the next one
    // past the subtree, its index shifted by the rows the delete takes with it.
    function deleteSlashBlock(row, item) {
        if (!item || item.rowPlaceholder) {
            root.refuseSlash(qsTr("could not delete block: there is no block here yet"))
            return
        }
        const depth = item.rowDepth
        let subtreeEnd = row
        for (let index = row + 1; index < list.count; index++) {
            const below = list.itemAtIndex(index)
            if (!below || below.rowDepth <= depth) {
                break
            }
            subtreeEnd = index
        }
        let target = root.editableRowFrom(row, -1)
        if (target < 0) {
            target = root.editableRowFrom(subtreeEnd, 1)
        }
        const caretAtEnd = target >= 0 && target < row
        if (target > row) {
            target -= subtreeEnd - row + 1
        }
        root.dropUnsavedRow(row)
        root.dropSlash()
        root.focusRow = target >= 0 ? target : row
        root.focusCursor = caretAtEnd ? 1000000 : 0
        if (target >= 0) {
            root.editingRow = target
        }
        root.wantsFocus = true
        root.rebuilding = true
        journal.remove(row)
    }

    // /indent and /outdent write the token-stripped text and the new level as one core command,
    // so one Ctrl+Z takes back both halves — the marker and schedule commands' pattern.
    function moveSlashBlock(action, row, item, editor) {
        if (!item || item.rowPlaceholder) {
            root.refuseSlash(action === "indent"
                             ? qsTr("could not indent block: there is no block here yet")
                             : qsTr("could not outdent block: there is no block here yet"))
            return
        }
        const rewritten = root.slashRewrite("")
        root.dropUnsavedRow(row)
        root.dropSlash()
        root.editingRow = row
        root.focusRow = row
        root.focusCursor = root.slashStart
        root.wantsFocus = true
        root.rebuilding = true
        if (action === "indent") {
            journal.indent_with_content(row, rewritten)
        } else {
            journal.outdent_with_content(row, rewritten)
        }
        if (editor) {
            editor.text = rewritten
        }
    }

    // Run one command against the block the menu belongs to. Every write is a single command, so one
    // Ctrl+Z takes the whole command back — the token's removal included.
    function runSlash(action) {
        const row = root.slashRow
        if (row < 0) {
            return
        }
        const start = root.slashStart
        const item = list.itemAtIndex(row)
        const editor = item && item.blockEditor ? item.blockEditor : null

        if (action === "scheduled" || action === "pick-date") {
            root.slashDialog(action === "scheduled" ? "schedule" : "insert")
            return
        }

        if (action === "image") {
            root.beginImagePick(true)
            return
        }

        if (action === "fold") {
            root.foldSlashBlock(row, item)
            return
        } else if (action === "delete") {
            root.deleteSlashBlock(row, item)
            return
        } else if (action === "indent" || action === "outdent") {
            root.moveSlashBlock(action, row, item, editor)
            return
        } else if (action === "digest") {
            if (!root.projectDigestSlashAvailable()) return
            const pageName = journal.page_name || ""
            if (pageName === "") return
            const rewrittenDigest = root.slashRewrite("")
            const blockIdDigest = item ? item.rowBlockId : -1
            root.dropUnsavedRow(row)
            root.dropSlash()
            root.editingRow = row
            root.focusRow = row
            root.focusCursor = start
            root.wantsFocus = true
            root.rebuilding = true
            journal.edit(row, rewrittenDigest)
            if (editor) editor.text = rewrittenDigest
            root.dayCloseReturn = { "kind": "editor", "row": row, "blockId": blockIdDigest }
            root.startProjectDigest(pageName, false, null)
            return
        } else if (action === "close-day") {
            const date = item ? (item.rowDate || "") : ""
            if (!root.dayCloseAvailable()) return
            if (!root.isDateName(date)) {
                root.refuseSlash(qsTr("could not close the day: this block is not on a dated day"))
                return
            }
            const rewritten = root.slashRewrite("")
            const blockId = item ? item.rowBlockId : -1
            root.dropUnsavedRow(row)
            root.dropSlash()
            root.editingRow = row
            root.focusRow = row
            root.focusCursor = start
            root.wantsFocus = true
            root.rebuilding = true
            journal.edit(row, rewritten)
            if (editor) editor.text = rewritten
            root.startDayClose(date, { "kind": "editor", "row": row, "blockId": blockId })
            return
        }

        let rewritten = root.slashRewrite("")
        let caret = start
        if (action === "today" || action === "tomorrow") {
            const link = "[[" + root.isoAfter(action === "today" ? 0 : 1) + "]]"
            rewritten = root.slashRewrite(link)
            caret = start + link.length
        } else if (action === "code") {
            // The grave key is a dead key on a Spanish layout, so three presses give two backticks and
            // no fence. Inserting the closed fence here makes the block independent of the keyboard.
            const before = root.slashText.substring(0, start)
            const after = root.slashText.substring(root.slashEnd)
            const lead = before === "" || before.endsWith("\n") ? "" : "\n"
            const trail = after === "" || after.startsWith("\n") ? "" : "\n"
            rewritten = before + lead + "```\n\n```" + trail + after
            caret = start + lead.length + 4
        } else if (action === "time") {
            const stamp = Qt.formatTime(new Date(), "HH:mm")
            rewritten = root.slashRewrite(stamp)
            caret = start + stamp.length
        }

        if (action === "dump" && !root.aiFeatureActive("dump")) {
            return
        }

        // This block's text is about to come back from the store, so the copy held for the close-time
        // flush is dropped rather than written again on the way out.
        root.dropUnsavedRow(row)

        root.dropSlash()
        root.editingRow = row
        root.focusRow = row
        root.focusCursor = caret
        root.wantsFocus = true
        root.rebuilding = true
        const status = { "task": "TODO", "done": "DONE", "remove-task": "" }[action]
        if (action === "dump") {
            journal.edit(row, rewritten)
            root.dumpRow = row
            journal.dump_block(row, rewritten)
        } else if (status !== undefined) {
            journal.set_marker_with_content(row, status, rewritten)
        } else if (action === "no-scheduled") {
            journal.set_scheduled_with_content(row, "", rewritten)
        } else {
            journal.edit(row, rewritten)
        }
        // Take the old token out of the editor in the same breath, so the block never shows the command
        // it just ran while the answer is on its way.
        if (editor) {
            editor.text = rewritten
        }
    }

    function pickSlash(index) {
        if (index < 0 || index >= root.slashItems.length) {
            return
        }
        root.runSlash(root.slashItems[index].action)
    }


    ListModel {
        id: searchModel
    }

    // ---- the quick switcher ------------------------------------------------------------------
    // Ctrl+K over anything: page names first, then blocks whose text matches.
    // Typing in the bar is what opens the results; Ctrl+K only puts the caret there.
    function applySearchHits() {
        let body = { error: "", total: 0, hits: [] }
        try {
            body = JSON.parse(journal.hits)
        } catch (error) {
            body = { error: qsTr("The search answer could not be read."), total: 0, hits: [] }
        }

        const query = searchField.text.trim()
        const answered = body.query === query
        const hits = body.hits.slice()
        // A leading row is a page-kind hit: the group label, the trailing "page", the board
        // mark (a create title is never a board name) and searchActivate already handle it. It
        // appears only when the answer belongs to the query now in the field.
        const hasDatePage = hits.some(hit => hit.kind === "page" && hit.page === query)
        if (answered && root.isDateName(query) && !hasDatePage) {
            hits.unshift({
                "kind": "page",
                "title": qsTr("Go to “%1”").arg(query),
                "where": "page",
                "blockId": -1,
                "page": query,
                "date": "",
                "lead": query
            })
        } else if (answered && query !== "" && !root.invalidPageQuery(query)
                   && body.error === "" && body.hits.length === 0) {
            hits.unshift({
                "kind": "page",
                "title": qsTr("Create page “%1”").arg(query),
                "where": "page",
                "blockId": -1,
                "page": query,
                "date": "",
                "lead": query
            })
        }

        searchModel.clear()
        for (const hit of hits) {
            searchModel.append(hit)
        }
        blockPicker.offerHits(body.hits)
        // The preview is a preview: when there is more, the last row says so and opens the rest.
        if (body.total > body.hits.length) {
            searchModel.append({
                "kind": "all",
                "title": qsTr("All results (%1)").arg(body.total),
                "where": qsTr("ctrl+⏎"),
                "blockId": -1,
                "page": "",
                "date": ""
            })
        }
        root.searchSelected = searchModel.count > 0 ? 0 : -1
        root.searchFirstBlock = -1
        for (let i = 0; i < searchModel.count; i++) {
            if (searchModel.get(i).kind === "block") {
                root.searchFirstBlock = i
                break
            }
        }
        root.searchMessage = body.error !== ""
                ? body.error
                : (searchModel.count === 0 && query !== ""
                   ? qsTr("Nothing matches “%1”").arg(searchField.text) : "")
    }

    function focusSearch() {
        root.closeSlash()
        root.editingRow = -1
        // Nothing is waiting for a block caret while the field has it, or the next snapshot would take
        // the caret back out of the search box.
        root.wantsFocus = false
        searchField.forceActiveFocus()
        searchField.selectAll()
        if (searchField.text !== "") {
            root.searchOpen = true
        }
    }

    function searchMove(step) {
        searchPanel.move(step)
    }

    function searchActivate(index) {
        if (index < 0 || index >= searchModel.count) {
            return
        }
        const hit = searchModel.get(index)
        if (hit.kind === "all") {
            root.openAllResults()
            return
        }
        root.searchOpen = false
        // Give the caret back to the content: leaving it in the field meant the next keystroke landed in
        // the search box instead of the page that had just opened.
        root.pendingTerm = searchField.text.trim()
        searchField.text = ""
        searchField.focus = false
        if (hit.kind === "page") {
            root.openLink("page:" + hit.page)
        } else {
            root.openBlockFrom(hit.blockId, hit.page, hit.date)
        }
    }

    // Where a hit lives: a page's name, a day's date, or "today".
    // Every match, in the column area, for what is typed in the field.
    function openAllResults() {
        const query = searchField.text.trim()
        if (query === "") {
            return
        }
        root.navigateTo({ kind: "search", name: "", query: query }, function () {
            root.searchOpen = false
            root.wantsFocus = false
            journal.open_search(query)
        })
    }

    // A block hit, a "from …" jump, and a board card all land the caret in a block on its page or
    // day; each is a destination change, so each records the view it leaves.
    function openBlockFrom(blockId, pageName, journalDate) {
        const destination = journalDate !== ""
                ? { kind: "journal", name: "", query: "" }
                : { kind: "page", name: pageName, query: "" }
        root.navigateTo(destination, function () {
            root.settingsOpen = false
            root.closeSlash()
            root.closeLinkMenu()
            root.searchOpen = false
            searchField.focus = false
            root.editingRow = -1
            root.focusRow = -1
            root.pendingViewFocus = false
            root.rebuilding = true
            journal.open_block(blockId, pageName, journalDate)
        })
    }

    function searchWhere(hit) {
        if (!/^\d{4}-\d{2}-\d{2}$/.test(hit.where)) {
            return hit.where
        }
        const today = Qt.formatDate(new Date(), "yyyy-MM-dd")
        return hit.where === today ? qsTr("today") : formatDay(hit.where)
    }


    // "from Nov 1" goes to the block itself: its journal day, or the page it lives on, with the caret
    // in it — the same move a search hit makes.
    function openSource(blockId, source) {
        root.pendingTerm = ""
        const isDate = /^\d{4}-\d{2}-\d{2}$/.test(source)
        root.openBlockFrom(blockId, isDate ? "" : source, isDate ? source : "")
    }

    // One place decides what following a link means: a page link opens that page, anything else leaves
    // the app. Page links and tags share the `page:` scheme, so they behave the same everywhere.
    function openLink(href) {
        if (href.indexOf("page:") === 0) {
            root.openPage(href.substring("page:".length))
        } else if (href !== "") {
            Qt.openUrlExternally(href)
        }
    }

    SlashMenu {
        id: slashMenu
        host: root
        theme: appTheme
    }

    LinkMenu {
        id: linkMenu
        host: root
        theme: appTheme
    }

    DatePopup {
        id: datePopup
        host: root
        theme: appTheme
        journal: appJournal
    }

    DumpDialog {
        id: dumpDialog
        host: root
        theme: appTheme
        journal: appJournal
    }

    Component {
        id: weeklyWeekSelectorComponent

        WeeklyWeekSelector {
            host: root
            theme: appTheme
            weekChoice: root.aiSheet && root.aiSheet.week_choice
                        ? root.aiSheet.week_choice : "current"
        }
    }

    Component {
        id: weeklyDraftPanelComponent

        WeeklyDraftPanel {
            host: root
            theme: appTheme
            draft: root.aiSheet && root.aiSheet.draft !== undefined
                   ? root.aiSheet.draft : null
        }
    }

    Component {
        id: digestPanelComponent

        ProjectDigestPanel {
            host: root
            theme: appTheme
        }
    }

    Component {
        id: digestBatchPanelComponent

        ProjectDigestBatchList {
            host: root
            theme: appTheme
        }
    }

    Component {
        id: digestConfirmExtraComponent

        ProjectDigestConfirmExtra {
            host: root
            theme: appTheme
        }
    }

    AiReviewDialog {
        id: aiReviewDialog
        host: root
        theme: appTheme
        journal: appJournal
        idPrefix: "ai"
        objectName: "aiReviewDialog"
        heading: root.aiSheet && root.aiSheet.title ? root.aiSheet.title : ""
        generation: root.aiSheet && root.aiSheet.generation ? root.aiSheet.generation : 0
        sentenceText: root.aiSheet && root.aiSheet.sentence ? root.aiSheet.sentence : ""
        confirmVisible: root.aiSheet && root.aiSheet.active === true
                        && (root.aiSheet.mode === "confirm"
                            || root.aiSheet.mode === "draft_confirm")
        confirmLine: root.aiSheet && root.aiSheet.confirm_line ? root.aiSheet.confirm_line : ""
        confirmBackOnCancel: root.aiSheet && root.aiSheet.confirm_back === true
        confirmSendText: root.aiSheet && root.aiSheet.confirm_send_label
                         && root.aiSheet.confirm_send_label !== ""
                         ? root.aiSheet.confirm_send_label : qsTr("Send")
        confirmExtraComponent: root.aiSheet && root.aiSheet.active === true
                               && root.aiSheet.feature === "project_digest"
                               ? (root.aiSheet.batch ? digestBatchPanelComponent
                                                     : digestConfirmExtraComponent)
                               : (root.aiSheet && root.aiSheet.active === true
                                  && root.aiSheet.feature === "weekly_review"
                                  && (root.aiSheet.mode === "confirm"
                                      || (root.aiSheet.mode === "error"
                                          && root.aiSheet.hint === true
                                          && root.aiSheet.week_switch === true))
                                  ? weeklyWeekSelectorComponent : null)
        hintExtraVisible: root.aiSheet && root.aiSheet.feature === "weekly_review"
                          && root.aiSheet.hint === true
                          && root.aiSheet.week_switch === true
        busyVisible: root.aiSheet && root.aiSheet.active === true
                     && (root.aiSheet.mode === "busy" || root.aiSheet.mode === "draft_busy")
        busyText: root.aiSheet && root.aiSheet.mode === "draft_busy"
                  ? qsTr("Drafting update…") : qsTr("Sending…")
        busyCancellable: false
        errorText: root.aiSheet && root.aiSheet.active === true && root.aiSheet.mode === "error"
                   ? (root.aiSheet.error || "") : ""
        rawText: root.aiSheet && root.aiSheet.active === true && root.aiSheet.mode === "error"
                 ? (root.aiSheet.raw || "") : ""
        errorIsHint: root.aiSheet && root.aiSheet.hint === true
        resultVisible: root.aiSheet && root.aiSheet.active === true
                       && root.aiSheet.mode === "result"
        bodyVisible: root.aiSheet && root.aiSheet.active === true
                     && root.aiSheet.mode === "result"
                     && root.aiSheet.body !== undefined && root.aiSheet.body !== ""
        dropped: root.aiSheet && root.aiSheet.counters ? (root.aiSheet.counters.dropped || 0) : 0
        cappedOutput: root.aiSheet && root.aiSheet.counters
                      ? (root.aiSheet.counters.capped_output || 0) : 0
        truncatedBlocks: root.aiSheet && root.aiSheet.counters
                         ? (root.aiSheet.counters.truncated_blocks || 0) : 0
        truncatedDays: root.aiSheet && root.aiSheet.counters
                       ? (root.aiSheet.counters.truncated_days || 0) : 0
        selectedCount: root.aiSheet && root.aiSheet.body === "tree"
                       ? aiFixtureTree.selectedCount
                       : (root.aiSheet ? (root.aiSheet.selected_count || 0) : 0)
        totalCount: root.aiSheet && root.aiSheet.body === "tree"
                    ? aiFixtureTree.lineCount
                    : (root.aiSheet ? (root.aiSheet.total_count || 0) : 0)
        acceptText: root.aiSheet && root.aiSheet.accept_label
                    ? root.aiSheet.accept_label : qsTr("Accept")
        cancelText: root.aiSheet && root.aiSheet.cancel_label
                    ? root.aiSheet.cancel_label : qsTr("Cancel")
        warningText: {
            const sheet = root.aiSheet
            if (!sheet) return ""
            if (sheet.feature === "project_digest") {
                if (sheet.stale === true || sheet.empty_reply === true) return ""
                return (root.digestSelectionHasBriefOrTimeline()
                        || root.digestClearBrief === true)
                    ? (sheet.warning_text || "") : ""
            }
            return sheet.warning_text ? sheet.warning_text : ""
        }
        noticeText: {
            const sheet = root.aiSheet
            if (!sheet || !sheet.active) return ""
            if (sheet.feature === "project_digest") return root.digestNoticeText()
            if (!sheet.partial_notice || sheet.partial_notice === "") return ""
            const unchecked = sheet.body === "tree"
                              && aiFixtureTree.selectedCount < aiFixtureTree.lineCount
            return (sheet.partial_always === true || unchecked) ? sheet.partial_notice : ""
        }
        acceptConfirmText: {
            const sheet = root.aiSheet
            if (!sheet) return ""
            if (sheet.feature === "project_digest") {
                if (sheet.stale === true || sheet.empty_reply === true) return ""
                return (root.digestSelectionHasBriefOrTimeline()
                        || root.digestClearBrief === true)
                    ? (sheet.accept_confirm_label || "") : ""
            }
            return sheet.accept_confirm_label ? sheet.accept_confirm_label : ""
        }
        acceptWithoutSelection: root.aiSheet && root.aiSheet.feature === "project_digest"
                                && root.digestClearBrief === true
        acceptDisabledReason: root.aiSheet && root.aiSheet.feature === "project_digest"
                              ? qsTr("Select at least one line or tick Clear the existing brief.")
                              : qsTr("Nothing is selected.")
        closeEnabled: root.aiSheet && root.aiSheet.feature === "project_digest"
                      ? root.aiSheet.close_enabled !== false : true
        closeDisabledReason: root.aiSheet && root.aiSheet.close_disabled_reason
                             ? root.aiSheet.close_disabled_reason : ""
        extraActionText: {
            const sheet = root.aiSheet
            if (!sheet || !sheet.active) return ""
            if (sheet.feature === "project_digest") {
                if (aiReviewDialog.confirmingAccept && sheet.body === "tree") return ""
                return sheet.extra_action_text || ""
            }
            if (sheet.feature === "weekly_review") {
                if (sheet.mode !== "result" || sheet.body !== "tree") return ""
                if (!root.weeklyDraftButtonEnabled()) return ""
                if (aiReviewDialog.confirmingAccept) return ""
                return sheet.draft !== null && sheet.draft !== undefined && sheet.draft.text
                       ? qsTr("Draft again") : qsTr("Draft update")
            }
            if (sheet.standup !== true || !root.dayCloseStandupEnabled()) return ""
            if (aiReviewDialog.confirmingAccept) return ""
            return root.aiSheetCopied ? qsTr("Copied") : qsTr("Copy standup")
        }
        extraActionEnabled: root.aiSheet && root.aiSheet.feature === "project_digest"
                            ? root.aiSheet.extra_action_enabled !== false
                            : (root.aiSheet && root.aiSheet.feature === "weekly_review"
                               ? aiFixtureTree.selectedCount > 0 : true)
        extraActionDisabledReason: root.aiSheet && root.aiSheet.feature === "weekly_review"
                                   ? qsTr("Select at least one line first.") : ""
        extraPanelComponent: root.aiSheet && root.aiSheet.feature === "project_digest"
                             ? (root.aiSheet.batch ? digestBatchPanelComponent
                                                   : digestPanelComponent)
                             : weeklyDraftPanelComponent
        extraPanelVisible: root.aiSheet && root.aiSheet.active === true
                           && (root.aiSheet.feature === "weekly_review"
                               ? (root.aiSheet.mode === "result"
                                  && root.aiSheet.draft !== undefined
                                  && root.aiSheet.draft !== null)
                               : (root.aiSheet.feature === "project_digest"
                                  && ((root.aiSheet.batch && root.aiSheet.mode === "result")
                                      || root.digestClearAvailable())))
        statusText: root.aiSheet && root.aiSheet.feature === "project_digest"
                    ? (root.aiSheet.stale === true
                       ? qsTr("Nothing was written and Accept is unavailable.")
                       : (root.aiSheet.empty_reply === true
                          ? qsTr("Nothing was written and Last consolidated did not change.")
                          : root.aiSheetStatusText))
                    : root.aiSheetStatusText
        bodyFocusTarget: root.aiSheet && root.aiSheet.body === "tree"
                         ? aiFixtureTree.list : aiFixtureBody

        onConfirmBackRequested: {
            if (!root.aiSheet) return
            if (root.aiSheet.feature === "project_digest") {
                journal.digest_confirm_back(root.aiSheet.generation || 0)
                return
            }
            if (root.aiSheet.feature !== "weekly_review"
                    || root.aiSheet.mode !== "draft_confirm") {
                return
            }
            aiReviewDialog.preferExtraActionFocus = true
            journal.weekly_draft_cancel(root.aiSheet.generation || 0)
        }
        onAcceptRequested: {
            if (!root.aiSheet || root.aiSheet.active !== true) {
                return
            }
            const accepted = JSON.stringify(aiFixtureTree.acceptedIndices())
            if (root.aiSheet.feature === "project_digest") {
                journal.digest_accept(root.aiSheet.generation || 0, accepted,
                                      root.digestClearBrief === true)
                return
            }
            if (root.aiSheet.feature === "weekly_review") {
                const drafting = root.aiSheet.draft !== null
                                 && root.aiSheet.draft !== undefined
                                 && root.aiSheet.draft.stale !== true
                journal.weekly_accept(root.aiSheet.generation || 0, accepted,
                                      drafting && root.weeklyIncludeDraft === true)
                return
            }
            if (root.aiSheet.feature === "day_close") {
                root.aiSheetAccept(root.aiSheet.generation || 0, accepted)
                return
            }
            if (root.aiSheet.kind === "pending") {
                return
            }
            root.aiSheetAccept(root.aiSheet.generation || 0)
        }
        onCancelRequested: {
            if (!aiReviewDialog.closeEnabled) {
                return
            }
            if (!root.aiSheet || root.aiSheet.active !== true) {
                return
            }
            if (root.aiSheet.feature === "project_digest" && root.aiSheet.batch
                    && root.aiSheet.mode === "result"
                    && root.aiSheet.batch.settled !== true) {
                return
            }
            const generation = root.aiSheet.generation || 0
            if (root.aiSheet.kind === "pending") {
                journal.reject_ai_pending(generation, root.aiSheet.pending_id || 0)
            } else {
                root.aiSheetReject(generation)
            }
        }
        onSendRequested: {
            if (!root.aiSheet) return
            if (root.aiSheet.feature === "project_digest") {
                if (root.aiSheet.batch) {
                    journal.digest_batch_send(root.aiSheet.generation || 0)
                } else {
                    journal.digest_send(root.aiSheet.generation || 0)
                }
            } else if (root.aiSheet.feature === "weekly_review") {
                if (root.aiSheet.mode === "draft_confirm") {
                    journal.weekly_draft_send(root.aiSheet.generation || 0)
                } else {
                    journal.weekly_send(root.aiSheet.generation || 0)
                }
            } else if (root.aiSheet.feature === "day_close") {
                journal.ai_sheet_send(root.aiSheet.generation || 0)
            } else {
                journal.ai_fixture_send(root.aiSheet.generation || 0)
            }
        }
        onExtraActionRequested: {
            if (root.aiSheet && root.aiSheet.feature === "project_digest") {
                const generation = root.aiSheet.generation || 0
                if (root.aiSheet.stale === true) {
                    journal.digest_stale_refresh(generation)
                } else if (root.aiSheet.empty_reply === true
                           && root.aiSheet.body !== "tree") {
                    journal.digest_advance(generation)
                } else if (root.aiSheet.mode === "result"
                           && root.aiSheet.body === "tree") {
                    root.projectDigestFull()
                }
            } else if (root.aiSheet && root.aiSheet.feature === "weekly_review") {
                journal.weekly_draft_start(root.aiSheet.generation || 0,
                                           JSON.stringify(aiFixtureTree.acceptedIndices()))
            } else {
                root.copyDayCloseStandupFromSheet()
            }
        }

        TreeLineBody {
            id: aiFixtureTree
            width: parent.width
            theme: aiReviewDialog.theme
            visible: root.aiSheet && root.aiSheet.body === "tree"
            compact: aiReviewDialog.extraPanelVisible
            listObjectName: "aiTreeList"
            checkObjectName: "aiTreeCheck"
            hitObjectName: "aiTreeCheckHit"
            onAcceptRequested: aiReviewDialog.accept()
            onRejectRequested: aiReviewDialog.cancelAction()
            onLineToggled: function(index) {
                root.handleWeeklyTreeToggle()
                root.handleDigestTreeToggle(index)
            }
        }

        FixtureBody {
            id: aiFixtureBody
            width: parent.width
            theme: aiReviewDialog.theme
            visible: root.aiSheet && root.aiSheet.body !== undefined
                     && root.aiSheet.body !== "" && root.aiSheet.body !== "tree"
            text: root.aiSheet && root.aiSheet.fixture_text ? root.aiSheet.fixture_text : ""
            bodyKind: root.aiSheet && root.aiSheet.body_kind ? root.aiSheet.body_kind : ""
            onAcceptRequested: aiReviewDialog.accept()
            onRejectRequested: aiReviewDialog.cancelAction()
        }
    }

    AiPendingChooser {
        id: aiPendingChooser
        host: root
        theme: appTheme
        journal: appJournal
    }

    TopBar {
        id: topBar
        host: root
        theme: appTheme
        journal: appJournal
    }

    Sidebar {
        id: sidebar
        host: root
        theme: appTheme
        journal: appJournal
        anchors.top: topBar.bottom
        anchors.bottom: parent.bottom
        anchors.left: parent.left
    }

    ThemePicker {
        id: themePicker
        host: root
        theme: appTheme
        journal: appJournal
    }

    SearchPanel {
        id: searchPanel
        host: root
        theme: appTheme
        hits: searchModel
        x: searchFieldBox.x
        y: topBar.height + 6
        width: searchFieldBox.width
    }

    PageHeader {
        id: pageHeader
        host: root
        theme: appTheme
        journal: appJournal
        anchors.top: topBar.bottom
        anchors.left: root.sidebarOpen ? sidebar.right : parent.left
        anchors.right: parent.right
        anchors.leftMargin: 28
        anchors.rightMargin: 28
    }

    PageMenu {
        id: pageMenu
        host: root
        theme: appTheme
        parent: pageHeader.menuButton
        onRenameRequested: renamePageDialog.open()
        onDeleteRequested: deletePageDialog.open()
    }

    RemoteStrip {
        id: remoteStrip
        host: root
        theme: appTheme
        journal: appJournal
        anchors.top: topBar.bottom
        anchors.topMargin: 20
        anchors.left: root.sidebarOpen ? sidebar.right : parent.left
        anchors.leftMargin: 28
        anchors.right: parent.right
        anchors.rightMargin: 28
    }

    AiPendingStrip {
        id: aiPendingStrip
        host: root
        theme: appTheme
        journal: appJournal
        anchors.top: remoteStrip.bottom
        anchors.topMargin: aiPendingStrip.visible ? 4 : 0
        anchors.left: root.sidebarOpen ? sidebar.right : parent.left
        anchors.leftMargin: 28
        anchors.right: parent.right
        anchors.rightMargin: 28
    }

    ListView {
        id: list
        objectName: "column"
        anchors.top: root.namedPageHeaderVisible ? pageHeader.bottom
                      : (aiPendingStrip.visible ? aiPendingStrip.bottom
                         : (remoteStrip.visible ? remoteStrip.bottom : topBar.bottom))
        anchors.topMargin: root.namedPageHeaderVisible ? 10 : 28
        anchors.bottom: parent.bottom
        anchors.left: root.sidebarOpen ? sidebar.right : parent.left
        anchors.right: parent.right
        anchors.margins: 28
        model: journal
        spacing: theme.dvalue(3)
        clip: true
        // The results view has no editor to hold the caret, so the list takes the focus while it is
        // showing and Esc leaves from here. A window shortcut would need the window to be active.
        focus: journal.view === "search"
        Keys.onPressed: (event) => {
            if (event.key === Qt.Key_Escape && journal.view === "search") {
                // Esc leaves the results as a destination change, so Back can return to them.
                root.pendingTerm = ""
                root.goJournal()
                event.accepted = true
            }
        }
        // No off-screen delegate cache: every save rebuilds the model, and a cached delegate from before
        // the rebuild lingers in the tree — invisible on screen, visible to anything that walks it.
        cacheBuffer: 0
        interactive: !root.switchPressHeld
        boundsBehavior: Flickable.StopAtBounds
        visible: journal.ready && journal.error === "" && journal.view !== "board"

        // The column's scrollbar overlays the list's right edge, over the delegates: a press in
        // its strip never reaches the row under it, which made the Remote switch's right end —
        // where the thumb rests when on — hard to hit. The delegate below therefore reserves the
        // scrollbar's own width, so no row content goes under it.
        ScrollBar.vertical: ScrollBar {
            id: columnScrollBar
            objectName: "columnScrollBar"
            enabled: !root.switchPressHeld
        }

        // Days load lazily backwards: reaching the end of what is loaded pulls in a chunk older.
        onAtYEndChanged: {
            if (atYEnd && count > 0) {
                journal.load_more()
            }
        }

        delegate: BlockRow {
            rowWidth: list.width - columnScrollBar.implicitWidth
            host: root
            theme: appTheme
            journal: appJournal
        }
    }

    BoardView {
        id: blockWeb
        host: root
        journal: appJournal
        anchors.top: root.namedPageHeaderVisible ? pageHeader.bottom : topBar.bottom
        anchors.bottom: parent.bottom
        anchors.left: root.sidebarOpen ? sidebar.right : parent.left
        anchors.right: parent.right
        anchors.margins: 12
    }

    StatusOverlay {
        id: statusOverlay
        host: root
        theme: appTheme
        journal: appJournal
    }

    NewBoardDialog {
        id: newBoardDialog
        host: root
        theme: appTheme
        journal: appJournal
    }

    BlockPicker {
        id: blockPicker
        host: root
        journal: appJournal
    }

    SettingsPage {
        id: settingsPage
        host: root
        theme: appTheme
        journal: appJournal
        anchors.top: topBar.bottom
        anchors.bottom: parent.bottom
        anchors.left: root.sidebarOpen ? sidebar.right : parent.left
        anchors.right: parent.right
    }

    RemoteStatsPage {
        id: remoteStatsPage
        host: root
        theme: appTheme
        journal: appJournal
        anchors.top: topBar.bottom
        anchors.bottom: parent.bottom
        anchors.left: root.sidebarOpen ? sidebar.right : parent.left
        anchors.right: parent.right
    }

    FolderDialog {
        id: exportFolder
        title: qsTr("Export notes into…")
        onAccepted: {
            const dir = root.localPath(selectedFolder)
            // An export is meant to be the safe copy, so it never replaces notes without being asked.
            if (journal.folder_has_notes(dir)) {
                root.pendingExport = dir
                confirmReplace.open()
            } else {
                journal.export_to(dir)
            }
        }
    }

    FolderDialog {
        id: importFolder
        title: qsTr("Import a Logseq folder…")
        onAccepted: {
            root.pendingImport = root.localPath(selectedFolder)
            importModeChooser.open()
        }
    }

    ImportModeChooser {
        id: importModeChooser
        host: root
        theme: appTheme
        journal: appJournal
    }

    FileDialog {
        id: restoreBackupFile
        title: qsTr("Restore a backup…")
        currentFolder: journal.backup_folder
        nameFilters: [qsTr("LogNotes backups (*.db)"), qsTr("All files (*)")]
        onAccepted: {
            const parts = selectedFile.toString().split("/")
            root.askRestore(root.localPath(selectedFile), parts[parts.length - 1])
        }
    }

    FileDialog {
        id: imageFile
        objectName: "imageFileDialog"
        title: qsTr("Insert an image…")
        nameFilters: [qsTr("Images (*.png *.jpg *.jpeg *.webp *.gif)"), qsTr("All files (*)")]
        onAccepted: root.pickImageFile(root.localPath(selectedFile))
        onRejected: root.cancelImagePick()
    }

    FontDialog {
        id: fontDialog
        host: root
        theme: appTheme
        journal: appJournal
    }

    RenamePageDialog {
        id: renamePageDialog
        host: root
        theme: appTheme
        journal: appJournal
    }

    DeletePageDialog {
        id: deletePageDialog
        host: root
        theme: appTheme
        journal: appJournal
    }

    ConfirmRestore {
        id: confirmRestore
        host: root
        theme: appTheme
        journal: appJournal
    }

    ConfirmReplace {
        id: confirmReplace
        host: root
        theme: appTheme
        journal: appJournal
    }

    // `?` opens the help only where it cannot be typed: while a text entry holds focus this
    // shortcut is disabled outright, so the key reaches the entry and types as before. It sits
    // here, after every field it names, so the enabled binding reads items that already exist.
    Shortcut {
        sequences: ["?", "Shift+?", "Shift+/"]
        context: Qt.WindowShortcut
        enabled: !searchField.activeFocus && !fontDialog.fieldFocused
                 && !renamePageDialog.fieldFocused && !newBoardDialog.fieldFocused
                 && !blockPicker.fieldFocused && !dumpDialog.fieldFocused
                 && !aiReviewDialog.fieldFocused && root.editingRow < 0
        onActivated: root.openShortcutsHelp()
    }

    ShortcutsHelpDialog {
        id: shortcutsHelpDialog
        host: root
        theme: appTheme
    }
}
