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
    opacity: root.revealed ? 1 : 0
    title: qsTr("LogNotes")
    color: theme.page

    // Since Qt 6.9 an ApplicationWindow insets its content by the window's safe-area margins, and on
    // Windows `ExpandedClientAreaHint` reports the title bar height as one. The bar below *is* the title
    // bar, so without this its 48 DIP start 31 DIP down and the window colour shows as an empty strip.
    topPadding: root.dvalue(0)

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

    // Text typed but not yet written, keyed by row. The debounce would otherwise lose it when the
    // window closes: the process exits before the timer fires.
    property var unsaved: ({})

    // Every theme the bridge resolved, built-ins first. The palette's single source is the
    // bridge: QML reads the resolved tokens here and hardcodes no hex of its own.
    property var themeList: []
    property var activeTheme: ({})
    // Derived in the bridge from the page token's luminance; feeds the Windows frame and the
    // board's light/dark enum.
    readonly property bool darkTheme: activeTheme.isDark === true
    readonly property real densityFactor: activeTheme.densityFactor || 1

    // Density: every size in the window is a constant through the factor. Comfortable is 1, so
    // the built-ins render exactly as they did before density existed.
    function scaled(value) {
        return Math.max(1, Math.round(value * root.densityFactor))
    }
    function dvalue(value) {
        return value * root.densityFactor
    }
    function scaledFor(value, factor) {
        return Math.max(1, Math.round(value * factor))
    }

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

    function token(name) {
        const tokens = root.activeTheme ? root.activeTheme.tokens : null
        return (tokens && tokens[name]) || "transparent"
    }

    QtObject {
        id: theme
        readonly property color page: root.token("page")
        readonly property color panel: root.token("panel")
        readonly property color rule: root.token("rule")
        readonly property color border: root.token("border")
        readonly property color hover: root.token("hover")
        readonly property color chipBg: root.token("chipBg")
        readonly property color scrim: root.token("scrim")
        readonly property color text: root.token("text")
        readonly property color textMuted: root.token("textMuted")
        readonly property color textFaint: root.token("textFaint")
        readonly property color textGhost: root.token("textGhost")
        readonly property color accent: root.token("accent")
        readonly property color accentBg: root.token("accentBg")
        readonly property color danger: root.token("danger")
        readonly property color dangerBg: root.token("dangerBg")
        readonly property color dangerText: root.token("dangerText")
        readonly property color success: root.token("success")
        readonly property color successBg: root.token("successBg")
        readonly property color warning: root.token("warning")
        readonly property color warningBg: root.token("warningBg")
        readonly property color markerIdle: root.token("markerIdle")
        readonly property color onMarker: root.token("onMarker")
        readonly property color highlight: root.token("highlight")
        readonly property color codeKeyword: root.token("codeKeyword")
        readonly property color codeString: root.token("codeString")
        readonly property color codeComment: root.token("codeComment")
        readonly property color codeNumber: root.token("codeNumber")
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

    function fillFonts() {
        fontModel.clear()
        const query = fontFilter.text.toLowerCase()
        const appFont = Qt.application.font.family
        if (query === "" || "default".indexOf(query) >= 0
                || appFont.toLowerCase().indexOf(query) >= 0) {
            fontModel.append({ name: "", label: qsTr("Default"), detail: appFont })
        }
        for (let index = 0; index < root.fontFamilies.length; index++) {
            const family = root.fontFamilies[index]
            if (query === "" || family.toLowerCase().indexOf(query) >= 0) {
                fontModel.append({ name: family, label: family, detail: "" })
            }
        }
        fontList.currentIndex = fontModel.count > 0 ? 0 : -1
        if (fontList.currentIndex >= 0) {
            fontDialog.selectedFamily = fontModel.get(fontList.currentIndex).name
            fontDialog.previewFamily = fontDialog.selectedFamily
        } else {
            fontDialog.selectedFamily = ""
            fontDialog.previewFamily = ""
        }
    }

    function fontIndex(name) {
        for (let index = 0; index < fontModel.count; index++) {
            if (fontModel.get(index).name === name) return index
        }
        return -1
    }

    function applyFont() {
        if (root.fontPickForTheme) {
            // The picker's other job: choosing the theme editor's font token, not applying a
            // font to the notes. The draft keeps it until the theme is saved.
            root.fontPickForTheme = false
            root.themeEditorFont = fontDialog.selectedFamily
            fontDialog.close()
            return
        }
        journal.apply_font_family(fontDialog.selectedFamily)
        fontDialog.close()
    }

    // ---- custom themes: picker, editor, and contrast ---------------------------------------
    // The editor is a sub-view of the Settings page. Its draft is a base id plus token
    // overrides; resolution (base tokens under the overrides) happens here for the preview and
    // again in the bridge for the saved theme, from the same base table.
    property bool themePickerOpen: false
    property bool themeEditorOpen: false
    property bool themeEditorIsNew: true
    property string themeEditorId: ""
    property string themeEditorBase: "light"
    property string themeEditorDensity: "comfortable"
    property var themeEditorFont: null
    property var themeEditorTokens: ({})
    property var themeTokenRows: []
    property string themeEditorSnapshot: ""
    property string themeEditorError: ""
    property bool fontPickForTheme: false

    readonly property var themeTokenGroups: [
        { "group": qsTr("Surfaces"), "tokens": [
            ["page", qsTr("Page")], ["panel", qsTr("Panel")], ["rule", qsTr("Rule")],
            ["border", qsTr("Border")], ["hover", qsTr("Hover")], ["chipBg", qsTr("Chips")],
            ["scrim", qsTr("Dimmed overlay")] ] },
        { "group": qsTr("Text"), "tokens": [
            ["text", qsTr("Text")], ["textMuted", qsTr("Muted text")],
            ["textFaint", qsTr("Faint text")], ["textGhost", qsTr("Ghost text")] ] },
        { "group": qsTr("States"), "tokens": [
            ["accent", qsTr("Accent")], ["accentBg", qsTr("Accent background")],
            ["danger", qsTr("Danger")], ["dangerBg", qsTr("Danger background")],
            ["dangerText", qsTr("Danger text")], ["success", qsTr("Success")],
            ["successBg", qsTr("Success background")], ["warning", qsTr("Warning")],
            ["warningBg", qsTr("Warning background")], ["markerIdle", qsTr("Empty marker")],
            ["onMarker", qsTr("On marker")] ] },
        { "group": qsTr("Code"), "tokens": [
            ["highlight", qsTr("Highlight")], ["codeKeyword", qsTr("Keyword")],
            ["codeString", qsTr("String")], ["codeComment", qsTr("Comment")],
            ["codeNumber", qsTr("Number")] ] }
    ]

    function densityLabel(density) {
        if (density === "compact") return qsTr("Compact")
        if (density === "spacious") return qsTr("Spacious")
        return qsTr("Comfortable")
    }

    function themeById(id) {
        for (let index = 0; index < root.themeList.length; index++) {
            if (root.themeList[index].id === id) return root.themeList[index]
        }
        return null
    }

    function fillThemes() {
        themePickerModel.clear()
        const query = themeFilter.text.trim().toLowerCase()
        for (let index = 0; index < root.themeList.length; index++) {
            const entry = root.themeList[index]
            if (query !== "" && entry.name.toLowerCase().indexOf(query) < 0
                    && entry.id.toLowerCase().indexOf(query) < 0) {
                continue
            }
            const detail = entry.builtin
                    ? qsTr("Built in · %1").arg(root.densityLabel(entry.density))
                    : qsTr("%1 based · %2").arg(entry.base === "dark" ? qsTr("Dark") : qsTr("Light"))
                             .arg(root.densityLabel(entry.density))
            themePickerModel.append({
                "id": entry.id,
                "name": entry.name,
                "detail": detail,
                "builtin": entry.builtin,
                "page": entry.tokens.page,
                "panel": entry.tokens.panel,
                "border": entry.tokens.border,
                "accent": entry.tokens.accent,
                "text": entry.tokens.text
            })
        }
        themeListView.currentIndex = themePickerModel.count > 0 ? 0 : -1
    }

    function openThemePicker() {
        root.themePickerOpen = true
        themeFilter.text = ""
        root.fillThemes()
        themeFilter.forceActiveFocus()
    }

    function toggleThemePicker() {
        if (root.themePickerOpen) {
            root.themePickerOpen = false
        } else {
            root.openThemePicker()
        }
    }

    function builtinTokens(base) {
        const entry = root.themeById(base)
        return entry ? entry.tokens : {}
    }

    function draftTokens() {
        return Object.assign({}, root.builtinTokens(root.themeEditorBase), root.themeEditorTokens)
    }

    function draftToken(key) {
        return root.draftTokens()[key] || "transparent"
    }

    function editorDensityFactor() {
        if (root.themeEditorDensity === "compact") return 0.85
        if (root.themeEditorDensity === "spacious") return 1.15
        return 1
    }

    function refreshTokenRows() {
        const resolved = root.draftTokens()
        const rows = []
        for (let g = 0; g < root.themeTokenGroups.length; g++) {
            const group = root.themeTokenGroups[g]
            for (let i = 0; i < group.tokens.length; i++) {
                const key = group.tokens[i][0]
                rows.push({
                    "group": group.group,
                    "key": key,
                    "label": group.tokens[i][1],
                    "value": resolved[key] || "",
                    "overridden": key in root.themeEditorTokens
                })
            }
        }
        root.themeTokenRows = rows
    }

    function editorRowsFor(group) {
        return root.themeTokenRows.filter(function (row) { return row.group === group })
    }

    function normalizeHex(text) {
        let bare = String(text).trim()
        if (bare.startsWith("#")) bare = bare.slice(1)
        if (!/^[0-9a-fA-F]{6}$/.test(bare)) return ""
        return "#" + bare.toLowerCase()
    }

    function colorToHex(color) {
        const part = function (n) {
            const hex = Math.round(n * 255).toString(16)
            return hex.length === 1 ? "0" + hex : hex
        }
        return "#" + part(color.r) + part(color.g) + part(color.b)
    }

    function setToken(key, hex) {
        const normalized = root.normalizeHex(hex)
        if (normalized === "") {
            root.themeEditorError = qsTr("Enter a six-digit hex colour like #1a2b3c.")
            return
        }
        root.themeEditorError = ""
        const tokens = Object.assign({}, root.themeEditorTokens)
        if (normalized === root.builtinTokens(root.themeEditorBase)[key]) {
            delete tokens[key]
        } else {
            tokens[key] = normalized
        }
        root.themeEditorTokens = tokens
        root.refreshTokenRows()
    }

    function resetToken(key) {
        const tokens = Object.assign({}, root.themeEditorTokens)
        delete tokens[key]
        root.themeEditorTokens = tokens
        root.refreshTokenRows()
    }

    function commitTokenHex(key, text) {
        root.setToken(key, text)
    }

    function relativeLuminance(hex) {
        const bare = String(hex).replace("#", "")
        const channel = function (at) {
            const c = parseInt(bare.substr(at, 2), 16) / 255
            return c <= 0.03928 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4)
        }
        return 0.2126 * channel(0) + 0.7152 * channel(2) + 0.0722 * channel(4)
    }

    function contrastRatio(a, b) {
        const first = root.relativeLuminance(a)
        const second = root.relativeLuminance(b)
        const hi = Math.max(first, second)
        const lo = Math.min(first, second)
        return (hi + 0.05) / (lo + 0.05)
    }

    // Live contrast: weak pairs warn; saving blocks only when the text itself falls below 2.0 on
    // the page or the panel. The bridge re-checks the blocking rule on save.
    function editorContrast() {
        const tokens = root.draftTokens()
        const pairs = [
            ["text", "page", qsTr("Text on the page")],
            ["text", "panel", qsTr("Text on the panel")],
            ["textMuted", "page", qsTr("Muted text on the page")],
            ["textMuted", "panel", qsTr("Muted text on the panel")],
            ["textFaint", "page", qsTr("Faint text on the page")],
            ["codeKeyword", "page", qsTr("Keywords on the page")],
            ["codeString", "page", qsTr("Strings on the page")],
            ["codeNumber", "page", qsTr("Numbers on the page")]
        ]
        const warnings = []
        let blocked = false
        for (let i = 0; i < pairs.length; i++) {
            const ratio = root.contrastRatio(tokens[pairs[i][0]], tokens[pairs[i][1]])
            if (ratio < 4.5) {
                warnings.push(qsTr("%1 is weak (%2)").arg(pairs[i][2]).arg(ratio.toFixed(2)))
            }
            if (i < 2 && ratio < 2.0) {
                blocked = true
            }
        }
        return { "blocked": blocked, "warnings": warnings }
    }

    function themeFontLabel() {
        if (root.themeEditorFont === null) {
            return qsTr("Font: inherited from the legacy setting")
        }
        if (root.themeEditorFont === "") {
            return qsTr("Font: Default")
        }
        return root.fontInstalled(root.themeEditorFont)
               ? qsTr("Font: %1").arg(root.themeEditorFont)
               : qsTr("Font: %1 (not installed)").arg(root.themeEditorFont)
    }

    function previewBodyHtml() {
        const tokens = root.draftTokens()
        return qsTr("Body text with <a href=\"page:Preview\" style=\"color:%1\">a link</a> and "
                    + "<span style=\"background-color:%2\">highlighted words</span>.")
               .arg(tokens.accent).arg(tokens.highlight)
    }

    function previewCodeHtml() {
        const tokens = root.draftTokens()
        return "<span style=\"color:" + tokens.codeKeyword + "\">fn</span> "
               + "<span style=\"color:" + tokens.codeString + "\">\"warm\"</span> "
               + "<span style=\"color:" + tokens.codeComment + "\">// a note</span> "
               + "<span style=\"color:" + tokens.codeNumber + "\">42</span>"
    }

    function draftSnapshot() {
        return JSON.stringify({
            "name": themeNameField ? themeNameField.text : "",
            "base": root.themeEditorBase,
            "density": root.themeEditorDensity,
            "font": root.themeEditorFont,
            "tokens": root.themeEditorTokens
        })
    }

    function editorDirty() {
        return root.themeEditorOpen && root.draftSnapshot() !== root.themeEditorSnapshot
    }

    function beginThemeEditor() {
        settingsFlickable.contentY = 0
        root.themePickerOpen = false
        root.themeEditorError = ""
        root.refreshTokenRows()
        root.themeEditorOpen = true
        root.themeEditorSnapshot = root.draftSnapshot()
        if (!root.settingsOpen) {
            root.openSettings()
        }
    }

    function openThemeEditor(id) {
        const entry = root.themeById(id)
        if (!entry || entry.builtin) {
            return
        }
        root.themeEditorIsNew = false
        root.themeEditorId = entry.id
        root.themeEditorBase = entry.base === "dark" ? "dark" : "light"
        root.themeEditorDensity = entry.density || "comfortable"
        root.themeEditorFont = entry.fontFamily === undefined ? null : entry.fontFamily
        root.themeEditorTokens = Object.assign({}, entry.overrides || {})
        themeNameField.text = entry.name
        root.beginThemeEditor()
    }

    function openThemeEditorNew() {
        root.themeEditorIsNew = true
        root.themeEditorId = "custom-" + Date.now().toString(36)
        root.themeEditorBase = root.activeTheme.base === "dark" ? "dark" : "light"
        root.themeEditorDensity = "comfortable"
        root.themeEditorFont = null
        root.themeEditorTokens = {}
        themeNameField.text = qsTr("My theme")
        root.beginThemeEditor()
    }

    function closeThemeEditor() {
        root.themeEditorOpen = false
        root.fontPickForTheme = false
    }

    function requestCloseThemeEditor() {
        if (root.editorDirty()) {
            themeDiscardDialog.open()
        } else {
            root.closeThemeEditor()
        }
    }

    function saveThemeEditor() {
        const name = themeNameField.text.trim()
        if (name === "") {
            return
        }
        const draft = {
            "id": root.themeEditorId,
            "name": name,
            "base": root.themeEditorBase,
            "tokens": root.themeEditorTokens,
            "fontFamily": root.themeEditorFont,
            "density": root.themeEditorDensity
        }
        journal.save_custom_theme(JSON.stringify(draft))
        journal.apply_theme(root.themeEditorId)
        root.closeThemeEditor()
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
    // The window waits for the store, because the theme lives there and appearing light and then
    // turning dark is worse than appearing a few milliseconds later.
    property bool revealed: false
    readonly property bool namedPageHeaderVisible: (journal.view === "page" || journal.view === "board")
                                                    && journal.page_name !== ""
                                                    && !root.isDateName(journal.page_name)
                                                    && !root.settingsOpen

    function openPage(name) {
        root.settingsOpen = false
        root.closeSlash()
        root.closeLinkMenu()
        root.pendingTerm = ""
        root.searchOpen = false
        searchField.text = ""
        searchField.focus = false
        root.editingRow = -1
        root.unlinkedExpanded = false
        root.focusRow = -1
        root.pendingViewFocus = true
        root.rebuilding = true
        journal.open_page(name)
    }

    function goJournal() {
        root.settingsOpen = false
        root.closeSlash()
        root.closeLinkMenu()
        root.pendingTerm = ""
        root.searchOpen = false
        searchField.text = ""
        searchField.focus = false
        root.editingRow = -1
        root.unlinkedExpanded = false
        root.focusRow = -1
        root.pendingViewFocus = true
        root.rebuilding = true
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

    // Every button in the window: an outlined, quiet control in the app's own palette, instead of the
    // control style's default dark chrome (which read as a different application on a cream page).
    component QuietButton: Button {
        id: control
        property string variant: "default"
        opacity: enabled ? 1 : 0.45
        leftPadding: root.dvalue(12)
        rightPadding: root.dvalue(12)
        topPadding: root.dvalue(6)
        bottomPadding: root.dvalue(6)
        implicitHeight: Math.max(28, contentItem.implicitHeight + topPadding + bottomPadding)
        background: Rectangle {
            color: control.variant === "primary"
                   ? (control.hovered ? Qt.darker(theme.accent, 1.08) : theme.accent)
                   : (control.variant === "danger"
                      ? (control.hovered ? theme.danger : theme.dangerBg)
                      : (control.variant === "active"
                         ? theme.hover
                         : (control.hovered ? theme.hover : "transparent")))
            border.color: control.variant === "primary" || control.variant === "active"
                          ? theme.accent
                          : (control.variant === "danger" ? theme.danger : theme.border)
            radius: root.dvalue(6)
        }
        contentItem: Label {
            text: control.text
            color: control.variant === "primary"
                   ? theme.page
                   : (control.variant === "danger"
                      ? (control.hovered ? theme.page : theme.danger)
                      : theme.text)
            font.pixelSize: root.scaled(13)
            font.bold: control.variant === "primary" || control.variant === "danger" || control.variant === "active"
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
        }
    }

    // Every glyph is a rectangle: a font glyph can resolve through the colour emoji font and arrive in
    // someone else's colour.
    component WindowControl: Item {
        id: control
        property string kind: "minimize"
        property bool hovered: false
        signal clicked()

        width: 44
        height: 48

        Rectangle {
            anchors.fill: parent
            color: control.kind === "close" && control.hovered
                   ? theme.danger
                   : (control.hovered ? theme.hover : "transparent")
        }

        Item {
            id: glyph
            anchors.centerIn: parent
            width: 12
            height: 12

            readonly property color stroke: control.kind === "close" && control.hovered
                                            ? theme.page : theme.text

            Rectangle {
                anchors.centerIn: parent
                visible: control.kind === "minimize"
                width: 10
                height: 1
                color: glyph.stroke
            }

            Rectangle {
                anchors.centerIn: parent
                visible: control.kind === "maximize"
                width: 10
                height: 10
                color: "transparent"
                border.color: glyph.stroke
                border.width: 1
            }

            Rectangle {
                x: 3
                y: 0
                visible: control.kind === "restore"
                width: 9
                height: 9
                color: "transparent"
                border.color: glyph.stroke
                border.width: 1
            }

            // Filled, not transparent: the back square's corner would show through.
            Rectangle {
                x: 0
                y: 3
                visible: control.kind === "restore"
                width: 9
                height: 9
                color: control.hovered ? theme.hover : theme.panel
                border.color: glyph.stroke
                border.width: 1
            }

            Rectangle {
                anchors.centerIn: parent
                visible: control.kind === "close"
                width: 11
                height: 1
                color: glyph.stroke
                rotation: 45
            }

            Rectangle {
                anchors.centerIn: parent
                visible: control.kind === "close"
                width: 11
                height: 1
                color: glyph.stroke
                rotation: -45
            }
        }

        MouseArea {
            anchors.fill: parent
            hoverEnabled: true
            onEntered: control.hovered = true
            onExited: control.hovered = false
            onClicked: control.clicked()
        }
    }

    // Every in-app dialog: the app's page surface and hairline border, a themed title, and a dimming
    // overlay from the same palette. The control style's own dialog takes its panel and header from the
    // system palette, which is not the app theme, and its stock chrome read as a different application.
    component ThemedDialog: Dialog {
        id: control
        anchors.centerIn: Overlay.overlay
        modal: true
        topPadding: root.dvalue(8)
        bottomPadding: root.dvalue(14)
        leftPadding: root.dvalue(14)
        rightPadding: root.dvalue(14)

        background: Rectangle {
            color: theme.page
            border.color: theme.border
            radius: root.dvalue(8)
        }

        header: Label {
            visible: control.title !== ""
            text: control.title
            color: theme.text
            font.pixelSize: root.scaled(14)
            font.bold: true
            topPadding: root.dvalue(12)
            bottomPadding: root.dvalue(4)
            leftPadding: root.dvalue(14)
            rightPadding: root.dvalue(14)
        }

        Overlay.modal: Rectangle {
            color: theme.scrim
            opacity: 0.35
        }
    }

    // A text field inside a dialog, drawn like the bar's search field: the page surface, a hairline
    // border that takes the accent on focus, and the theme's text and placeholder colours.
    component QuietField: TextField {
        id: control
        color: theme.text
        placeholderTextColor: theme.textGhost
        selectionColor: theme.accent
        selectedTextColor: theme.page
        leftPadding: root.dvalue(10)
        rightPadding: root.dvalue(10)
        topPadding: root.dvalue(7)
        bottomPadding: root.dvalue(7)

        background: Rectangle {
            color: theme.page
            border.color: control.activeFocus ? theme.accent : theme.border
            radius: root.dvalue(6)
        }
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
        blockChannel.registerObjects({ "bridge": journal })
        journal.start()
    }

    /// The block picker: "add" from the board header, "relink" from a missing card.
    property string pickerMode: ""
    property string pickerElement: ""

    // The board's theme is the resolved palette plus isDark, not an id: the canvas colours new
    // cards from the palette itself and needs only the enum from isDark.
    function boardThemeObject() {
        return { "palette": root.activeTheme.tokens || {}, "isDark": root.darkTheme }
    }

    function pushBoardTheme() {
        if (blockWeb.loaded && blockWeb.initialized) {
            blockWeb.runJavaScript("window.lognotesTheme(" + JSON.stringify(root.boardThemeObject()) + ")")
        }
    }

    function loadBoardDocument() {
        if (!blockWeb.loaded || !blockWeb.visible || journal.view !== "board" || journal.board === "") {
            return
        }
        const document = JSON.stringify(journal.board)
        const theme = JSON.stringify(root.boardThemeObject())
        if (!blockWeb.initialized) {
            blockWeb.initialized = true
            blockWeb.runJavaScript("window.lognotesInit(" + document + "," + theme + ")")
        } else {
            blockWeb.runJavaScript("window.lognotesLoad(" + document + ")")
        }
    }

    function openBlockPicker(request) {
        if (request === "") {
            return
        }
        let parsed = { mode: "add", elementId: "" }
        try {
            parsed = JSON.parse(request)
        } catch (error) {
            return
        }
        root.pickerMode = parsed.mode === "relink" ? "relink" : "add"
        root.pickerElement = parsed.elementId || ""
        pickerModel.clear()
        pickerField.text = ""
        blockPicker.open()
        pickerField.forceActiveFocus()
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

        function onReadyChanged() {
            // The ready path reveals in `onRevisionChanged`, after the column has been filled; only the
            // failure path has no snapshot to wait for.
            if (journal.error !== "") {
                root.revealed = true
            }
        }

        function onThemesChanged() {
            root.refreshThemes()
        }

        function onThemeChanged() {
            root.refreshActiveTheme()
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

        function onHitsChanged() {
            let body = { error: "", total: 0, hits: [] }
            try {
                body = JSON.parse(journal.hits)
            } catch (error) {
                body = { error: qsTr("The search answer could not be read."), total: 0, hits: [] }
            }

            searchModel.clear()
            for (const hit of body.hits) {
                searchModel.append(hit)
            }
            if (blockPicker.visible) {
                pickerModel.clear()
                for (const hit of body.hits) {
                    if (hit.kind === "block") {
                        pickerModel.append(hit)
                    }
                }
            }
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
                    : (searchModel.count === 0 && searchField.text.trim() !== ""
                       ? qsTr("Nothing matches “%1”").arg(searchField.text) : "")
        }

        function onDump_stateChanged() {
            root.syncDump()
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
            // Every applied snapshot means the pending text has been written.
            root.unsaved = ({})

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

    function markerColour(marker) {
        if (marker === "TODO") return theme.warning
        if (marker === "DOING") return theme.accent
        if (marker === "DONE") return theme.success
        return theme.markerIdle
    }

    function formatDay(iso) {
        if (!iso) return ""
        return Qt.formatDate(new Date(iso + "T12:00:00"), "MMM d")
    }

    function isDateName(name) {
        return /^\d{4}-\d{2}-\d{2}$/.test(name)
    }

    function isCurrentPage(name) {
        return root.namedPageHeaderVisible
                && journal.page_name.toLowerCase() === name.toLowerCase()
    }

    function offersDayRemote(kind, date) {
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

    property bool dumpReady: false
    property string dumpHint: ""
    property int dumpGeneration: -1
    property int dumpRow: -1
    property var dumpChecked: ({})
    property var dumpState: ({ ready: false, hint: "", pending: false, sheet: null,
                                    applying: false, error: "", raw: "" })

    // Typing `[[` opens completion over the page names in the snapshot. The state lives here for the
    // same reason the slash menu does: a save rebuilds the delegates, and the menu must outlive them.
    property int linkRow: -1
    property var linkEditor: null
    property var linkSave: null
    property int linkStart: -1
    property int linkEnd: -1
    property string linkQuery: ""
    property var linkItems: []
    property int linkSelected: -1
    property point linkAnchor: Qt.point(0, 0)

    // Every block command. `match` is what typing after the "/" filters on, so "/sch" and "/due" both
    // find Scheduled while the name stays short.
    readonly property var blockCommands: [
        { name: "TODO", description: qsTr("Mark this block as a task"), match: "todo task", action: "todo" },
        { name: "DOING", description: qsTr("Mark this block as in progress"), match: "doing", action: "doing" },
        { name: "DONE", description: qsTr("Mark this block as done"), match: "done complete", action: "done" },
        { name: "Remove status", description: qsTr("Take the task marker off"), match: "remove status clear marker", action: "no-status" },
        { name: "Scheduled", description: qsTr("Pick the date this block is due"), match: "scheduled schedule due", action: "scheduled" },
        { name: "Clear date", description: qsTr("Take the scheduled date off"), match: "clear date scheduled", action: "no-scheduled" },
        { name: "Today", description: qsTr("Link to today's journal day"), match: "today", action: "today" },
        { name: "Tomorrow", description: qsTr("Link to tomorrow's day"), match: "tomorrow", action: "tomorrow" },
        { name: "Pick a date", description: qsTr("Link to a day you choose"), match: "date pick calendar", action: "pick-date" },
        { name: "Code block", description: qsTr("Start a fenced code block"), match: "code fence snippet", action: "code" },
        { name: "Time", description: qsTr("Insert the current time"), match: "time now clock", action: "time" },
        { name: "Dump and sort", description: qsTr("Turn this block into a tree"), match: "dump sort tidy ai", action: "dump" }
    ]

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
    function slashMatches(query) {
        const needle = query.toLowerCase()
        let found = []
        for (let i = 0; i < root.blockCommands.length; i++) {
            const command = root.blockCommands[i]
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
    function openSlash(row, token, text, saved, anchor) {
        root.slashRow = row
        root.slashStart = token.start
        root.slashEnd = token.end
        root.slashText = text
        root.slashSaved = saved
        root.slashAnchor = anchor
        root.slashItems = root.slashMatches(token.query)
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

    function linkRank(name, query) {
        const lower = name.toLowerCase()
        if (lower === query) return 0
        if (lower.startsWith(query)) return 1
        return 2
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
        root.linkItems = []
        root.linkSelected = -1
        if (linkMenu.opened) {
            linkMenu.close()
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

        let names = []
        try {
            names = JSON.parse(journal.page_names === "" ? "[]" : journal.page_names)
        } catch (error) {
            names = []
        }
        const query = parsed.query.toLowerCase()
        let matches = []
        for (let index = 0; index < names.length; index++) {
            if (query === "" || names[index].toLowerCase().indexOf(query) >= 0) {
                matches.push(names[index])
            }
        }
        matches.sort((left, right) => linkRank(left, query) - linkRank(right, query))
        if (matches.length === 0 && parsed.query !== "") {
            matches = [parsed.query]
        }

        root.linkRow = row
        root.linkEditor = editor
        root.linkSave = timer
        root.linkStart = parsed.start
        root.linkEnd = parsed.end
        root.linkQuery = parsed.query
        root.linkItems = matches.slice(0, 8)
        root.linkSelected = parsed.query === "" ? -1 : 0
        root.linkAnchor = root.caretAnchor(editor)
        timer.stop()
        if (!linkMenu.opened) {
            linkMenu.open()
        }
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
        if (suffix.startsWith("]]")) {
            suffix = suffix.substring(2)
        }
        const insertion = "[[" + picked + "]]"
        editor.text = text.substring(0, root.linkStart) + insertion + suffix
        editor.cursorPosition = root.linkStart + insertion.length
        root.focusRow = root.linkRow
        root.focusCursor = editor.cursorPosition
        root.unsaved = Object.assign({}, root.unsaved, { [root.linkRow]: editor.text })
        root.closeLinkMenu()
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

        // This block's text is about to come back from the store, so the copy held for the close-time
        // flush is dropped rather than written again on the way out.
        const unsaved = ({})
        for (const key in root.unsaved) {
            if (Number(key) !== row) {
                unsaved[key] = root.unsaved[key]
            }
        }
        root.unsaved = unsaved

        root.dropSlash()
        root.editingRow = row
        root.focusRow = row
        root.focusCursor = caret
        root.wantsFocus = true
        root.rebuilding = true
        const status = { "todo": "TODO", "doing": "DOING", "done": "DONE", "no-status": "" }[action]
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

    function syncDump() {
        let state = { ready: false, hint: "", pending: false, sheet: null,
                      applying: false, error: "", raw: "" }
        try {
            state = JSON.parse(journal.dump_state)
        } catch (error) {
            state = { ready: false, hint: "", pending: false, sheet: null,
                      applying: false, error: "", raw: "" }
        }
        root.dumpState = state
        root.dumpReady = state.ready === true
        root.dumpHint = state.hint || ""

        if (state.sheet) {
            root.dumpGeneration = state.sheet.generation
            const checked = {}
            dumpModel.clear()
            for (let i = 0; i < state.sheet.lines.length; i++) {
                dumpModel.append(state.sheet.lines[i])
                checked[i] = true
            }
            root.dumpChecked = checked
            dumpList.currentIndex = dumpModel.count > 0 ? 0 : -1
            if (!dumpDialog.opened) {
                dumpDialog.open()
            }
            dumpFocus.restart()
            return
        }

        if (state.pending || state.error !== "" || (!root.dumpReady && root.dumpRow >= 0)) {
            if (!dumpDialog.opened) {
                dumpDialog.open()
            }
            return
        }

        if (dumpDialog.opened) {
            dumpDialog.close()
        }
    }

    ListModel {
        id: searchModel
    }

    ListModel {
        id: pickerModel
    }

    ListModel {
        id: dumpModel
    }

    // ---- the quick switcher ------------------------------------------------------------------
    // Ctrl+K over anything: page names first, then blocks whose text matches.
    // Typing in the bar is what opens the results; Ctrl+K only puts the caret there.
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
        if (searchModel.count === 0) {
            return
        }
        root.searchSelected = (root.searchSelected + step + searchModel.count) % searchModel.count
        searchList.positionViewAtIndex(root.searchSelected, ListView.Contain)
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
            root.rebuilding = true
            journal.open_block(hit.blockId, hit.page, hit.date)
        }
    }

    // Where a hit lives: a page's name, a day's date, or "today".
    // Every match, in the column area, for what is typed in the field.
    function openAllResults() {
        const query = searchField.text.trim()
        if (query === "") {
            return
        }
        root.searchOpen = false
        root.wantsFocus = false
        journal.open_search(query)
    }

    function searchWhere(hit) {
        if (!/^\d{4}-\d{2}-\d{2}$/.test(hit.where)) {
            return hit.where
        }
        const today = Qt.formatDate(new Date(), "yyyy-MM-dd")
        return hit.where === today ? qsTr("today") : formatDay(hit.where)
    }

    Timer {
        id: searchDebounce
        interval: 120
        onTriggered: {
            journal.search(searchField.text)
            if (searchField.text.trim() !== "") {
                root.searchOpen = true
            } else {
                root.searchOpen = false
            }
        }
    }

    // "from Nov 1" goes to the block itself: its journal day, or the page it lives on, with the caret
    // in it — the same move a search hit makes.
    function openSource(blockId, source) {
        root.pendingTerm = ""
        searchField.focus = false
        const isDate = /^\d{4}-\d{2}-\d{2}$/.test(source)
        root.rebuilding = true
        journal.open_block(blockId, isDate ? "" : source, isDate ? source : "")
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

    // The block command menu. It takes no focus (`focus: false`), so every keystroke keeps arriving in
    // the block's editor, whose key handler owns Up/Down/Enter/Esc while this is up; the rows are picked
    // with a tap. Closing it from outside — a click on another block — has to write what was typed,
    // because saving is held for as long as it is open.
    Popup {
        id: slashMenu
        objectName: "slashPopup"
        parent: Overlay.overlay
        visible: root.slashRow >= 0 && root.slashItems.length > 0
        focus: false
        modal: false
        closePolicy: Popup.CloseOnPressOutside
        width: 320
        padding: 5

        // Under the caret, kept inside the window: a command menu that opens off the edge of the
        // window is a command menu nobody can read.
        x: Math.max(12, Math.min(root.slashAnchor.x, root.width - width - 12))
        y: {
            const below = root.slashAnchor.y
            return below + implicitHeight > root.height - 12
                    ? Math.max(12, below - implicitHeight - 28) : below
        }

        background: Rectangle {
            color: theme.page
            border.color: theme.border
            radius: root.dvalue(8)
        }

        onClosed: root.closeSlash()

        Column {
            id: slashColumn
            objectName: "slashMenu"
            width: parent.width
            spacing: root.dvalue(1)

            Repeater {
                model: root.slashItems

                delegate: Rectangle {
                    objectName: "slashRow"
                    width: slashColumn.width
                    height: 27
                    radius: root.dvalue(6)
                    color: index === root.slashSelected ? theme.hover : "transparent"

                    Label {
                        text: modelData.name
                        color: theme.text
                        font.pixelSize: root.scaled(13)
                        font.bold: true
                        width: 120
                        elide: Text.ElideRight
                        anchors.left: parent.left
                        anchors.leftMargin: 8
                        anchors.verticalCenter: parent.verticalCenter
                    }

                    Label {
                        text: modelData.description
                        color: theme.textFaint
                        font.pixelSize: root.scaled(12)
                        elide: Text.ElideRight
                        anchors.left: parent.left
                        anchors.leftMargin: 136
                        anchors.right: parent.right
                        anchors.rightMargin: 8
                        anchors.verticalCenter: parent.verticalCenter
                    }

                    TapHandler {
                        onSingleTapped: root.pickSlash(index)
                    }

                    HoverHandler {
                        onHoveredChanged: {
                            if (hovered) {
                                root.slashSelected = index
                            }
                        }
                    }
                }
            }
        }
    }

    // The `[[` completion list. Like the slash menu it takes no focus, so typing continues in the
    // editor whose key handler owns Up/Down/Enter/Esc while it is up.
    Popup {
        id: linkMenu
        objectName: "linkPopup"
        parent: Overlay.overlay
        visible: root.linkRow >= 0 && root.linkItems.length > 0
        focus: false
        modal: false
        closePolicy: Popup.CloseOnPressOutside
        width: 240
        padding: 5

        x: Math.max(12, Math.min(root.linkAnchor.x, root.width - width - 12))
        y: {
            const below = root.linkAnchor.y
            return below + implicitHeight > root.height - 12
                    ? Math.max(12, below - implicitHeight - 28) : below
        }

        background: Rectangle {
            color: theme.page
            border.color: theme.border
            radius: root.dvalue(8)
        }

        onClosed: root.closeLinkMenu()

        Column {
            width: parent.width
            spacing: root.dvalue(1)

            Repeater {
                model: root.linkItems

                delegate: Rectangle {
                    objectName: "linkRow"
                    width: linkMenu.width - 10
                    height: 27
                    radius: root.dvalue(6)
                    color: index === root.linkSelected ? theme.hover : "transparent"

                    Label {
                        anchors.left: parent.left
                        anchors.leftMargin: 8
                        anchors.right: parent.right
                        anchors.rightMargin: 8
                        anchors.verticalCenter: parent.verticalCenter
                        text: modelData
                        color: theme.text
                        font.pixelSize: root.scaled(13)
                        elide: Text.ElideRight
                    }

                    TapHandler {
                        onSingleTapped: root.commitLink(modelData)
                    }

                    HoverHandler {
                        onHoveredChanged: {
                            if (hovered) {
                                root.linkSelected = index
                            }
                        }
                    }
                }
            }
        }
    }

    // Picking a date is one popup, one decision, Esc always backs out. Qt 6.12 ships Controls'
    // `Calendar` as a singleton that cannot be instantiated, so this is built from MonthGrid.
    Popup {
        id: datePopup
        property int row: -1
        // "schedule" sets the block's scheduled date; "insert" writes the picked day into the block as a
        // link, which is what the date commands do.
        property string purpose: "schedule"
        property date monthAnchor: new Date(new Date().getFullYear(), new Date().getMonth(), 1)
        property date picked: new Date()

        parent: Overlay.overlay
        anchors.centerIn: Overlay.overlay
        modal: true
        focus: true
        padding: 14

        background: Rectangle {
            color: theme.page
            border.color: theme.border
            radius: root.dvalue(8)
        }

        function sameDay(a, b) {
            return a.getFullYear() === b.getFullYear()
                    && a.getMonth() === b.getMonth()
                    && a.getDate() === b.getDate()
        }

        function cellDate(index) {
            const first = new Date(monthAnchor.getFullYear(), monthAnchor.getMonth(), 1)
            const offset = first.getDay()
            return new Date(first.getFullYear(), first.getMonth(), 1 - offset + index)
        }

        function openFor(rowIndex, why) {
            row = rowIndex
            purpose = why === undefined ? "schedule" : why
            picked = new Date()
            monthAnchor = new Date(picked.getFullYear(), picked.getMonth(), 1)
            open()
        }

        function shift(days) {
            picked = new Date(picked.getTime() + days * 86400000)
            monthAnchor = new Date(picked.getFullYear(), picked.getMonth(), 1)
        }

        // The block's text with the token swapped for `insert` — empty for the commands that only change
        // state, the day's link for the ones that write it down. It takes the pending record rather than
        // reading it back, because accepting clears it before the write.
        function rewrite(pending, insert) {
            return pending.text.substring(0, pending.start) + insert
                    + pending.text.substring(pending.end)
        }

        // One write, so one Ctrl+Z: the token's removal and the date land together.
        function accept() {
            const iso = Qt.formatDate(picked, "yyyy-MM-dd")
            if (purpose === "open") {
                close()
                root.openPage(iso)
                return
            }
            const pending = root.slashPending
            const text = pending !== null ? rewrite(pending, purpose === "insert" ? "[[" + iso + "]]" : "") : ""
            root.slashPending = null
            root.rebuilding = true
            if (pending !== null) {
                const link = purpose === "insert" ? "[[" + iso + "]]" : ""
                root.editingRow = pending.row
                root.focusRow = pending.row
                root.focusCursor = pending.start + link.length
                root.wantsFocus = true
                if (purpose === "insert") {
                    journal.edit(pending.row, text)
                } else {
                    journal.set_scheduled_with_content(pending.row, iso, text)
                }
            } else if (row >= 0) {
                journal.set_scheduled(row, iso)
            }
            close()
        }

        // Backing out leaves the token exactly as it was typed, and writes it: the menu had taken saving
        // out of the debounce's hands.
        function cancel() {
            const pending = root.slashPending
            root.slashPending = null
            if (pending !== null && pending.text !== pending.saved) {
                root.rebuilding = true
                journal.edit(pending.row, pending.text)
            }
            close()
        }

        onOpened: popupContent.forceActiveFocus()

        Column {
            id: popupContent
            objectName: "datePopupContent"
            focus: true
            spacing: root.dvalue(10)
            width: 252

            Keys.onPressed: (event) => {
                if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                    datePopup.accept()
                    event.accepted = true
                } else if (event.key === Qt.Key_Escape) {
                    datePopup.cancel()
                    event.accepted = true
                } else if (event.key === Qt.Key_Left) {
                    datePopup.shift(-1)
                    event.accepted = true
                } else if (event.key === Qt.Key_Right) {
                    datePopup.shift(1)
                    event.accepted = true
                } else if (event.key === Qt.Key_Up) {
                    datePopup.shift(-7)
                    event.accepted = true
                } else if (event.key === Qt.Key_Down) {
                    datePopup.shift(7)
                    event.accepted = true
                }
            }

            Row {
                width: parent.width
                spacing: root.dvalue(6)

                QuietButton {
                    text: "\u2039"
                    width: 28
                    height: 28
                    leftPadding: root.dvalue(0)
                    rightPadding: root.dvalue(0)
                    onClicked: datePopup.monthAnchor = new Date(datePopup.monthAnchor.getFullYear(),
                                                              datePopup.monthAnchor.getMonth() - 1, 1)
                }

                Label {
                    text: Qt.formatDate(datePopup.monthAnchor, "MMMM yyyy")
                    width: parent.width - 68
                    horizontalAlignment: Text.AlignHCenter
                    anchors.verticalCenter: parent.verticalCenter
                    color: theme.text
                    font.pixelSize: root.scaled(13)
                    font.bold: true
                }

                QuietButton {
                    text: "\u203a"
                    width: 28
                    height: 28
                    leftPadding: root.dvalue(0)
                    rightPadding: root.dvalue(0)
                    onClicked: datePopup.monthAnchor = new Date(datePopup.monthAnchor.getFullYear(),
                                                              datePopup.monthAnchor.getMonth() + 1, 1)
                }
            }

            Row {
                width: parent.width
                Repeater {
                    model: ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]
                    delegate: Label {
                        width: 36
                        height: 22
                        text: modelData
                        color: theme.textFaint
                        font.pixelSize: root.scaled(11)
                        font.bold: true
                        horizontalAlignment: Text.AlignHCenter
                        verticalAlignment: Text.AlignVCenter
                    }
                }
            }

            Grid {
                columns: 7
                width: parent.width

                Repeater {
                    model: 42
                    delegate: Rectangle {
                        id: dayCell
                        width: 36
                        height: 32
                        radius: root.dvalue(6)
                        property date day: datePopup.cellDate(index)
                        property bool inMonth: day.getMonth() === datePopup.monthAnchor.getMonth()
                        property bool isPicked: datePopup.sameDay(day, datePopup.picked)
                        property bool isToday: datePopup.sameDay(day, new Date())
                        property bool hovered: false

                        color: isPicked ? theme.accent : (hovered ? theme.hover : "transparent")
                        border.color: isToday && !isPicked ? theme.accent : "transparent"
                        border.width: isToday && !isPicked ? 1 : 0

                        Label {
                            anchors.centerIn: parent
                            text: dayCell.day.getDate()
                            color: dayCell.isPicked
                                   ? theme.page
                                   : (dayCell.inMonth ? theme.text : theme.textGhost)
                            font.pixelSize: root.scaled(13)
                            font.bold: dayCell.isPicked || dayCell.isToday
                        }

                        MouseArea {
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onEntered: dayCell.hovered = true
                            onExited: dayCell.hovered = false
                            onClicked: {
                                datePopup.picked = dayCell.day
                                datePopup.monthAnchor = new Date(dayCell.day.getFullYear(),
                                                                 dayCell.day.getMonth(), 1)
                            }
                        }
                    }
                }
            }

            Rectangle {
                width: parent.width
                height: 1
                color: theme.rule
            }

            Label {
                text: qsTr("Picked: %1").arg(Qt.formatDate(datePopup.picked, "ddd, MMM d, yyyy"))
                color: theme.textMuted
                font.pixelSize: root.scaled(12)
            }

            Row {
                spacing: root.dvalue(6)
                anchors.right: parent.right

                QuietButton {
                    text: qsTr("Clear")
                    visible: datePopup.purpose === "schedule"
                    onClicked: {
                        const pending = root.slashPending
                        const text = pending !== null ? datePopup.rewrite(pending, "") : ""
                        root.slashPending = null
                        root.rebuilding = true
                        if (pending !== null) {
                            journal.set_scheduled_with_content(pending.row, "", text)
                        } else {
                            journal.set_scheduled(datePopup.row, "")
                        }
                        datePopup.close()
                    }
                }

                QuietButton {
                    objectName: "dateCancel"
                    text: qsTr("Cancel")
                    onClicked: datePopup.cancel()
                }

                QuietButton {
                    text: qsTr("Today")
                    onClicked: {
                        datePopup.picked = new Date()
                        datePopup.monthAnchor = new Date(datePopup.picked.getFullYear(),
                                                         datePopup.picked.getMonth(), 1)
                    }
                }

                QuietButton {
                    text: qsTr("OK")
                    variant: "primary"
                    onClicked: datePopup.accept()
                }
            }
        }

    }

    ThemedDialog {
        id: dumpDialog
        objectName: "dumpDialog"
        title: qsTr("Dump and sort")
        width: 560
        focus: true
        closePolicy: Popup.NoAutoClose

        function selectionCount() {
            let count = 0
            for (let i = 0; i < dumpModel.count; i++) {
                if (root.dumpChecked[i]) {
                    count += 1
                }
            }
            return count
        }

        function toggle(index) {
            const value = !root.dumpChecked[index]
            let next = Object.assign({}, root.dumpChecked)
            next[index] = value
            if (!value) {
                const depth = dumpModel.get(index).depth
                for (let i = index + 1; i < dumpModel.count; i++) {
                    if (dumpModel.get(i).depth <= depth) {
                        break
                    }
                    next[i] = false
                }
            }
            root.dumpChecked = next
        }

        function acceptedIndices() {
            let out = []
            for (let i = 0; i < dumpModel.count; i++) {
                if (root.dumpChecked[i]) {
                    out.push(i)
                }
            }
            return out
        }

        function accept() {
            const indices = acceptedIndices()
            if (indices.length === 0) {
                return
            }
            journal.accept_dump(root.dumpGeneration, JSON.stringify(indices))
        }

        function reject() {
            journal.reject_dump(root.dumpGeneration)
        }

        onOpened: dumpFocus.restart()

        Timer {
            id: dumpFocus
            interval: 50
            repeat: false
            onTriggered: {
                if (root.dumpState.sheet) {
                    dumpList.forceActiveFocus()
                } else {
                    dumpContent.forceActiveFocus()
                }
            }
        }

        contentItem: Column {
            id: dumpContent
            width: 532
            spacing: root.dvalue(10)
            focus: true

            Keys.onEscapePressed: dumpDialog.reject()
            Keys.onUpPressed: {
                if (root.dumpState.sheet) {
                    dumpList.decrementCurrentIndex()
                }
            }
            Keys.onDownPressed: {
                if (root.dumpState.sheet) {
                    dumpList.incrementCurrentIndex()
                }
            }
            Keys.onReturnPressed: {
                if (root.dumpState.sheet) {
                    dumpDialog.accept()
                }
            }
            Keys.onSpacePressed: {
                if (root.dumpState.sheet && dumpList.currentIndex >= 0) {
                    dumpDialog.toggle(dumpList.currentIndex)
                }
            }

            Column {
                width: parent.width
                spacing: root.dvalue(10)
                visible: root.dumpState.pending

                Label {
                    text: qsTr("Sorting…")
                    color: theme.text
                    font.pixelSize: root.scaled(13)
                }

                Item {
                    width: parent.width
                    height: 32

                    QuietButton {
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        objectName: "dumpCancelPending"
                        text: qsTr("Cancel")
                        onClicked: dumpDialog.reject()
                    }
                }
            }

            Column {
                width: parent.width
                spacing: root.dvalue(8)
                visible: root.dumpState.sheet !== null

                ListView {
                    id: dumpList
                    objectName: "dumpList"
                    width: parent.width
                    height: Math.min(contentHeight, 380)
                    clip: true
                    focus: true
                    model: dumpModel

                    Keys.onPressed: (event) => {
                        if (event.key === Qt.Key_Space) {
                            if (dumpList.currentIndex >= 0) {
                                dumpDialog.toggle(dumpList.currentIndex)
                            }
                            event.accepted = true
                        } else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                            dumpDialog.accept()
                            event.accepted = true
                        } else if (event.key === Qt.Key_Escape) {
                            dumpDialog.reject()
                            event.accepted = true
                        }
                    }

                    delegate: Item {
                        width: dumpList.width
                        height: 30

                        Rectangle {
                            id: dumpCheck
                            x: 4 + model.depth * 18
                            anchors.verticalCenter: parent.verticalCenter
                            width: 16
                            height: 16
                            radius: root.dvalue(3)
                            color: root.dumpChecked[index] ? theme.accent : "transparent"
                            border.color: root.dumpChecked[index] ? theme.accent : theme.border

                            Label {
                                anchors.centerIn: parent
                                visible: root.dumpChecked[index]
                                text: "\u2713"
                                color: theme.page
                                font.pixelSize: root.scaled(11)
                            }

                            TapHandler {
                                onTapped: dumpDialog.toggle(index)
                            }
                        }

                        Row {
                            id: dumpLine
                            x: dumpCheck.x + 24
                            width: parent.width - x - 8
                            spacing: root.dvalue(8)
                            anchors.verticalCenter: parent.verticalCenter

                            Label {
                                width: dumpLine.width
                                       - (dumpMarker.visible ? dumpMarker.width + dumpLine.spacing : 0)
                                       - (dumpSchedule.visible ? dumpSchedule.width + dumpLine.spacing : 0)
                                text: model.text
                                color: theme.text
                                font.pixelSize: root.scaled(13)
                                elide: Text.ElideRight
                            }

                            Label {
                                id: dumpMarker
                                visible: model.marker !== ""
                                width: 40
                                text: model.marker
                                color: theme.accent
                                font.pixelSize: root.scaled(11)
                                font.bold: true
                            }

                            Label {
                                id: dumpSchedule
                                visible: model.scheduled !== ""
                                width: 82
                                text: model.scheduled
                                color: theme.textMuted
                                font.pixelSize: root.scaled(11)
                            }
                        }
                    }
                }

                Item {
                    width: parent.width
                    height: 32

                    Label {
                        anchors.left: parent.left
                        anchors.verticalCenter: parent.verticalCenter
                        objectName: "dumpCount"
                        text: qsTr("%1 of %2 selected")
                              .arg(dumpDialog.selectionCount())
                              .arg(dumpModel.count)
                        color: theme.textMuted
                        font.pixelSize: root.scaled(12)
                    }

                    Row {
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: root.dvalue(8)

                        QuietButton {
                            objectName: "dumpCancel"
                            text: qsTr("Cancel")
                            onClicked: dumpDialog.reject()
                        }

                        QuietButton {
                            objectName: "dumpAccept"
                            text: qsTr("Accept")
                            variant: "primary"
                            enabled: dumpDialog.selectionCount() > 0
                            onClicked: dumpDialog.accept()
                        }
                    }
                }
            }

            Column {
                width: parent.width
                spacing: root.dvalue(10)
                visible: root.dumpState.error !== "" || !root.dumpReady

                Label {
                    width: parent.width
                    text: root.dumpState.error !== ""
                          ? root.dumpState.error
                          : root.dumpHint
                    color: theme.text
                    font.pixelSize: root.scaled(13)
                    wrapMode: Text.WordWrap
                }

                TextEdit {
                    id: dumpRaw
                    visible: root.dumpState.raw !== ""
                    width: parent.width
                    height: Math.min(contentHeight, 160)
                    readOnly: true
                    selectByMouse: true
                    text: root.dumpState.raw
                    color: theme.textMuted
                    font.pixelSize: root.scaled(12)
                    wrapMode: TextEdit.Wrap
                }

                Item {
                    width: parent.width
                    height: 32

                    QuietButton {
                        anchors.left: parent.left
                        anchors.verticalCenter: parent.verticalCenter
                        visible: root.dumpState.raw !== ""
                        objectName: "dumpCopy"
                        text: qsTr("Copy")
                        onClicked: {
                            dumpRaw.selectAll()
                            dumpRaw.copy()
                        }
                    }

                    QuietButton {
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        objectName: "dumpClose"
                        text: qsTr("Close")
                        onClicked: dumpDialog.reject()
                    }
                }
            }
        }
    }

    // ---- the shell: a bar across the top, the sidebar under it -------------------------------
    Rectangle {
        id: topBar
        anchors.top: parent.top
        anchors.left: parent.left
        anchors.right: parent.right
        height: 48
        color: theme.panel

        Rectangle {
            anchors.bottom: parent.bottom
            width: parent.width
            height: 1
            color: theme.rule
        }

        QuietButton {
            id: sidebarButton
            objectName: "sidebarButton"
            anchors.left: parent.left
            anchors.leftMargin: 8
            anchors.verticalCenter: parent.verticalCenter
            text: root.sidebarOpen ? qsTr("\u2039") : qsTr("\u203a")
            width: 28
            height: 28
            leftPadding: root.dvalue(0)
            rightPadding: root.dvalue(0)
            onClicked: root.sidebarOpen = !root.sidebarOpen
        }

        Label {
            id: brand
            anchors.left: sidebarButton.right
            anchors.leftMargin: 10
            anchors.verticalCenter: parent.verticalCenter
            text: qsTr("LogNotes")
            color: theme.text
            font.pixelSize: root.scaled(14)
            font.bold: true
        }

        Row {
            id: windowControls
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            visible: root.customChrome
            spacing: root.dvalue(0)

            WindowControl {
                objectName: "minimizeButton"
                kind: "minimize"
                onClicked: root.showMinimized()
            }

            WindowControl {
                objectName: "maximizeButton"
                kind: root.visibility === Window.Maximized ? "restore" : "maximize"
                onClicked: root.visibility === Window.Maximized ? root.showNormal() : root.showMaximized()
            }

            WindowControl {
                objectName: "closeButton"
                kind: "close"
                onClicked: root.close()
            }
        }

        // The search field: typing in it opens the results just below.
        Rectangle {
            id: searchFieldBox
            objectName: "searchFieldBox"
            anchors.left: brand.right
            anchors.leftMargin: 18
            anchors.right: root.customChrome ? windowControls.left : parent.right
            anchors.rightMargin: 14
            anchors.verticalCenter: parent.verticalCenter
            height: 28
            radius: root.dvalue(14)
            color: theme.page
            border.color: searchField.activeFocus ? theme.accent : theme.border
            clip: true

            TextInput {
                id: searchField
                objectName: "searchField"
                anchors.fill: parent
                anchors.leftMargin: 12
                anchors.rightMargin: 12
                verticalAlignment: TextInput.AlignVCenter
                color: theme.text
                font.pixelSize: root.scaled(13)
                selectByMouse: true
                onTextChanged: searchDebounce.restart()
                onActiveFocusChanged: {
                    if (!activeFocus) {
                        root.searchOpen = false
                    }
                }

                Keys.onPressed: (event) => {
                    if (event.key === Qt.Key_Down) {
                        root.searchMove(1)
                        event.accepted = true
                    } else if (event.key === Qt.Key_Up) {
                        root.searchMove(-1)
                        event.accepted = true
                    } else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                        if (event.modifiers & Qt.ControlModifier) {
                            root.openAllResults()
                            event.accepted = true
                        } else if (root.searchOpen) {
                            root.searchActivate(root.searchSelected)
                            event.accepted = true
                        }
                    } else if (event.key === Qt.Key_Escape) {
                        root.searchOpen = false
                        searchField.text = ""
                        event.accepted = true
                    }
                }
            }

            // A plain TextInput has no placeholder, so the hint is its own label underneath it.
            Label {
                objectName: "searchPlaceholder"
                anchors.left: parent.left
                anchors.leftMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                visible: searchField.text === ""
                text: qsTr("Search pages and notes…")
                color: theme.textGhost
                font.pixelSize: root.scaled(13)
            }
        }
    }

    // The sidebar: pinned destinations and theme around scrolling collections.
    Rectangle {
        id: sidebar
        objectName: "sidebar"
        visible: root.sidebarOpen
        anchors.top: topBar.bottom
        anchors.bottom: parent.bottom
        anchors.left: parent.left
        width: 184
        color: theme.panel

        Rectangle {
            anchors.right: parent.right
            width: 1
            height: parent.height
            color: theme.rule
        }

        Column {
            id: sidebarNavigation
            anchors.top: parent.top
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.topMargin: 10
            anchors.leftMargin: 10
            anchors.rightMargin: 10
            spacing: root.dvalue(2)

            QuietButton {
                objectName: "journalButton"
                width: parent.width
                height: 28
                text: qsTr("Journal")
                variant: (journal.view === "journal" && !root.settingsOpen) ? "active" : "default"
                onClicked: root.goJournal()
            }

            QuietButton {
                objectName: "newBoardButton"
                width: parent.width
                height: 28
                text: qsTr("New board")
                onClicked: {
                    boardNameField.text = ""
                    newBoardDialog.open()
                }
            }

            QuietButton {
                objectName: "dateButton"
                width: parent.width
                height: 28
                text: qsTr("Go to date")
                onClicked: datePopup.openFor(-1, "open")
            }

            QuietButton {
                objectName: "settingsButton"
                width: parent.width
                height: 28
                text: qsTr("Settings")
                variant: root.settingsOpen ? "active" : "default"
                onClicked: root.openSettings()
            }
        }

        Rectangle {
            id: sidebarNavigationRule
            anchors.top: sidebarNavigation.bottom
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.topMargin: 8
            anchors.leftMargin: 10
            anchors.rightMargin: 10
            height: 1
            color: theme.rule
        }

        Flickable {
            id: sidebarCollections
            objectName: "sidebarCollections"
            anchors.top: sidebarNavigationRule.bottom
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: sidebarFooter.top
            anchors.margins: 10
            contentHeight: sidebarColumn.height
            clip: true

            ScrollBar.vertical: ScrollBar {
                objectName: "sidebarScrollBar"
                policy: ScrollBar.AsNeeded
            }

            Column {
                id: sidebarColumn
                width: parent.width
                spacing: root.dvalue(2)

                Label {
                    visible: root.sidebarFavourites.length === 0 && root.sidebarRecent.length === 0
                    width: parent.width - 12
                    x: 6
                    topPadding: root.dvalue(6)
                    text: qsTr("Pages you open or star will appear here.")
                    color: theme.textGhost
                    font.pixelSize: root.scaled(11)
                    wrapMode: Text.WordWrap
                }

                Label {
                    visible: root.sidebarFavourites.length > 0
                    text: qsTr("Favourites")
                    color: theme.textGhost
                    font.pixelSize: root.scaled(10)
                    font.capitalization: Font.AllUppercase
                    font.letterSpacing: 0.6
                    leftPadding: root.dvalue(6)
                    topPadding: root.dvalue(2)
                    bottomPadding: root.dvalue(2)
                }

                Repeater {
                    model: root.sidebarFavourites

                    delegate: Item {
                        objectName: "sidebarRow"
                        width: sidebarColumn.width
                        height: 26
                        property bool hovered: false
                        property bool isActive: root.isCurrentPage(modelData)

                        Rectangle {
                            anchors.fill: parent
                            radius: root.dvalue(5)
                            color: parent.isActive || parent.hovered ? theme.hover : "transparent"
                        }

                        Rectangle {
                            objectName: parent.isActive ? "activeSidebarRow" : ""
                            visible: parent.isActive
                            width: 2
                            height: 14
                            radius: root.dvalue(1)
                            anchors.left: parent.left
                            anchors.verticalCenter: parent.verticalCenter
                            color: theme.accent
                        }

                        Label {
                            anchors.left: parent.left
                            anchors.leftMargin: 6
                            anchors.verticalCenter: parent.verticalCenter
                            text: "\u2605"
                            color: theme.warning
                            font.pixelSize: root.scaled(10)
                        }

                        Label {
                            anchors.left: parent.left
                            anchors.leftMargin: 20
                            anchors.right: parent.right
                            anchors.rightMargin: 6
                            anchors.verticalCenter: parent.verticalCenter
                            text: modelData
                            color: theme.text
                            font.pixelSize: root.scaled(12)
                            font.bold: parent.isActive
                            elide: Text.ElideRight
                        }

                        MouseArea {
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onEntered: parent.hovered = true
                            onExited: parent.hovered = false
                            onClicked: root.openPage(modelData)
                        }
                    }
                }

                Label {
                    visible: root.sidebarRecent.length > 0
                    text: qsTr("Recent")
                    color: theme.textGhost
                    font.pixelSize: root.scaled(10)
                    font.capitalization: Font.AllUppercase
                    font.letterSpacing: 0.6
                    leftPadding: root.dvalue(6)
                    topPadding: root.dvalue(12)
                    bottomPadding: root.dvalue(2)
                }

                Repeater {
                    model: root.sidebarRecent

                    delegate: Item {
                        objectName: "sidebarRow"
                        width: sidebarColumn.width
                        height: 26
                        property bool hovered: false
                        property bool isActive: root.isCurrentPage(modelData)

                        Rectangle {
                            anchors.fill: parent
                            radius: root.dvalue(5)
                            color: parent.isActive || parent.hovered ? theme.hover : "transparent"
                        }

                        Rectangle {
                            objectName: parent.isActive ? "activeSidebarRow" : ""
                            visible: parent.isActive
                            width: 2
                            height: 14
                            radius: root.dvalue(1)
                            anchors.left: parent.left
                            anchors.verticalCenter: parent.verticalCenter
                            color: theme.accent
                        }

                        Label {
                            anchors.left: parent.left
                            anchors.leftMargin: 8
                            anchors.right: parent.right
                            anchors.rightMargin: 6
                            anchors.verticalCenter: parent.verticalCenter
                            text: modelData
                            color: theme.text
                            font.pixelSize: root.scaled(12)
                            font.bold: parent.isActive
                            elide: Text.ElideRight
                        }

                        MouseArea {
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onEntered: parent.hovered = true
                            onExited: parent.hovered = false
                            onClicked: root.openPage(modelData)
                        }
                    }
                }
            }
        }

        Item {
            id: sidebarFooter
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            height: 44

            Rectangle {
                anchors.top: parent.top
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.leftMargin: 10
                anchors.rightMargin: 10
                height: 1
                color: theme.rule
            }

            QuietButton {
                objectName: "themeButton"
                anchors.left: parent.left
                anchors.leftMargin: 10
                anchors.right: parent.right
                anchors.rightMargin: 10
                anchors.verticalCenter: parent.verticalCenter
                height: 28
                text: (root.darkTheme ? qsTr("\u2600") : qsTr("\u263e")) + "  "
                      + (root.activeTheme.name || qsTr("Light"))
                onClicked: root.toggleThemePicker()
            }
        }
    }

    // The results of what is typed in the bar, hanging under the field. Not a Popup: a popup lives in the
    // overlay and is positioned by hand, which put it outside the window when the numbers did not agree.
    // Anchored inside the window, clipped, and never focused — the field keeps the caret, and Esc, Enter
    // and the arrows are handled there.
    Rectangle {
        id: searchPanel
        objectName: "searchPopup"
        visible: root.searchOpen
        z: 20
        x: searchFieldBox.x
        y: topBar.height + 6
        width: searchFieldBox.width
        height: Math.min(root.height - y - 12, body.implicitHeight)
        color: theme.page
        border.color: theme.border
        radius: root.dvalue(10)
        clip: true

        Column {
            id: body
            width: parent.width
            spacing: root.dvalue(0)

            ListView {
                id: searchList
                objectName: "searchList"
                width: parent.width
                height: {
                    // Each group's first row carries a small heading above it.
                    let total = 0
                    for (let i = 0; i < searchModel.count; i++) {
                        total += 30 + ((i === 0 || i === root.searchFirstBlock) ? 20 : 0)
                    }
                    return Math.min(320, total)
                }
                model: searchModel
                clip: true
                interactive: false
                boundsBehavior: Flickable.StopAtBounds

                delegate: Item {
                    width: searchList.width
                    height: 30 + (labelsGroup ? 20 : 0)
                    property bool labelsGroup: index === 0 || index === root.searchFirstBlock

                    Label {
                        id: groupLabel
                        visible: parent.labelsGroup
                        anchors.top: parent.top
                        anchors.left: parent.left
                        anchors.leftMargin: 14
                        height: 20
                        verticalAlignment: Text.AlignBottom
                        text: model.kind === "page" ? qsTr("Pages") : qsTr("Blocks")
                        color: theme.textFaint
                        font.pixelSize: root.scaled(10)
                        font.capitalization: Font.AllUppercase
                        font.letterSpacing: 0.4
                    }

                    Rectangle {
                        id: rowBody
                        anchors.top: parent.labelsGroup ? groupLabel.bottom : parent.top
                        width: parent.width
                        height: 30
                        color: index === root.searchSelected ? theme.hover : "transparent"

                        Label {
                            anchors.verticalCenter: parent.verticalCenter
                            anchors.left: parent.left
                            anchors.leftMargin: 14
                            anchors.right: hitWhere.left
                            anchors.rightMargin: 10
                            height: parent.height
                            verticalAlignment: Text.AlignVCenter
                            clip: true
                            // A block hit is already rendered from the scan; a page name is a plain name.
                            text: model.title
                            textFormat: model.kind === "block" ? Text.RichText : Text.PlainText
                            color: theme.text
                            font.pixelSize: root.scaled(14)
                            elide: Text.ElideRight
                        }

                        Label {
                            id: hitWhere
                            anchors.verticalCenter: parent.verticalCenter
                            anchors.right: parent.right
                            anchors.rightMargin: 14
                            text: model.kind === "page" ? qsTr("page") : root.searchWhere(model)
                            color: theme.textFaint
                            font.pixelSize: root.scaled(12)
                        }

                        MouseArea {
                            anchors.fill: parent
                            hoverEnabled: true
                            onEntered: root.searchSelected = index
                            onClicked: root.searchActivate(index)
                        }
                    }
                }
            }

            Label {
                visible: root.searchMessage !== ""
                width: parent.width - 28
                x: 14
                topPadding: root.dvalue(10)
                bottomPadding: root.dvalue(12)
                text: root.searchMessage
                color: theme.dangerText
                font.pixelSize: root.scaled(13)
                wrapMode: Text.WrapAtWordBoundaryOrAnywhere
            }

            Label {
                visible: root.searchMessage === "" && searchModel.count > 0
                width: parent.width - 28
                x: 14
                topPadding: root.dvalue(8)
                bottomPadding: root.dvalue(10)
                text: qsTr("↑↓ to move · Enter to open · Esc to close")
                color: theme.textGhost
                font.pixelSize: root.scaled(11)
            }
        }
    }

    // The theme picker, anchored above the sidebar foot it opens from: a filter, the themes with
    // a preview of their own colours in the font picker's style, and New theme. Opened from the
    // footer button, Settings' Theme row, and Ctrl+Shift+T alike.
    Rectangle {
        id: themePickerPanel
        objectName: "themePickerPanel"
        visible: root.themePickerOpen
        z: 40
        x: 10
        y: Math.max(56, sidebar.y + sidebarFooter.y - height - root.dvalue(8))
        width: 340
        height: themePickerColumn.implicitHeight + root.dvalue(24)
        color: theme.page
        border.color: theme.border
        radius: root.dvalue(10)
        clip: true

        Column {
            id: themePickerColumn
            x: root.dvalue(14)
            y: root.dvalue(12)
            width: parent.width - root.dvalue(28)
            spacing: root.dvalue(10)

            Label {
                text: qsTr("Theme")
                color: theme.text
                font.pixelSize: root.scaled(15)
                font.bold: true
            }

            QuietField {
                id: themeFilter
                objectName: "themeFilter"
                width: parent.width
                placeholderText: qsTr("Search themes…")
                onTextChanged: root.fillThemes()
                onAccepted: {
                    if (themeListView.currentIndex >= 0 && themePickerModel.count > 0) {
                        journal.apply_theme(themePickerModel.get(themeListView.currentIndex).id)
                        root.themePickerOpen = false
                    }
                }
                Keys.onDownPressed: {
                    if (themePickerModel.count > 0) {
                        themeListView.currentIndex = Math.min(themeListView.currentIndex + 1,
                                                              themePickerModel.count - 1)
                    }
                }
                Keys.onUpPressed: {
                    if (themePickerModel.count > 0) {
                        themeListView.currentIndex = Math.max(themeListView.currentIndex - 1, 0)
                    }
                }
                Keys.onEscapePressed: root.themePickerOpen = false
            }

            Rectangle {
                width: parent.width
                height: Math.max(root.dvalue(46), Math.min(root.dvalue(300),
                        themePickerModel.count * root.dvalue(46)))
                color: theme.page
                border.color: theme.rule
                radius: root.dvalue(8)
                clip: true

                ListView {
                    id: themeListView
                    objectName: "themeListView"
                    anchors.fill: parent
                    anchors.margins: root.dvalue(4)
                    clip: true
                    model: themePickerModel
                    ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
                    currentIndex: -1

                    delegate: Item {
                        id: delegateItem
                        objectName: "themeRow"
                        width: themeListView.width
                        height: root.dvalue(46)
                        property bool hovered: false
                        readonly property string themeId: model.id

                        HoverHandler {
                            onHoveredChanged: parent.hovered = hovered
                        }

                        Rectangle {
                            anchors.fill: parent
                            color: model.id === journal.theme || parent.hovered
                                   ? theme.hover : "transparent"
                            radius: root.dvalue(6)
                        }

                        Rectangle {
                            width: root.dvalue(3)
                            height: parent.height - root.dvalue(12)
                            anchors.left: parent.left
                            anchors.verticalCenter: parent.verticalCenter
                            radius: root.dvalue(1)
                            color: model.id === journal.theme ? theme.accent : "transparent"
                        }

                        Rectangle {
                            objectName: "themeRowPreview"
                            x: root.dvalue(12)
                            anchors.verticalCenter: parent.verticalCenter
                            width: root.dvalue(44)
                            height: root.dvalue(28)
                            color: model.page
                            border.color: model.border
                            radius: root.dvalue(6)
                            clip: true

                            Rectangle {
                                anchors.top: parent.top
                                anchors.right: parent.right
                                anchors.bottom: parent.bottom
                                width: parent.width * 0.42
                                color: model.panel
                            }

                            Rectangle {
                                anchors.left: parent.left
                                anchors.bottom: parent.bottom
                                width: parent.width
                                height: root.dvalue(4)
                                color: model.accent
                            }

                            Label {
                                anchors.centerIn: parent
                                text: qsTr("Aa")
                                color: model.text
                                font.pixelSize: root.scaled(12)
                                font.bold: true
                            }
                        }

                        Column {
                            anchors.left: parent.left
                            anchors.leftMargin: root.dvalue(66)
                            anchors.right: editThemeButton.visible ? editThemeButton.left : parent.right
                            anchors.rightMargin: root.dvalue(10)
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: root.dvalue(1)

                            Label {
                                objectName: "themeRowName"
                                width: parent.width
                                text: model.name
                                color: theme.text
                                font.pixelSize: root.scaled(13)
                                elide: Text.ElideRight
                            }

                            Label {
                                width: parent.width
                                text: model.detail
                                color: theme.textFaint
                                font.pixelSize: root.scaled(10)
                                elide: Text.ElideRight
                            }
                        }

                        MouseArea {
                            anchors.fill: parent
                            onClicked: {
                                themeListView.currentIndex = index
                                journal.apply_theme(model.id)
                                root.themePickerOpen = false
                            }
                        }

                        QuietButton {
                            id: editThemeButton
                            objectName: "themeEditButton"
                            visible: !model.builtin
                            anchors.right: parent.right
                            anchors.rightMargin: root.dvalue(8)
                            anchors.verticalCenter: parent.verticalCenter
                            text: qsTr("Edit")
                            onClicked: root.openThemeEditor(delegateItem.themeId)
                        }
                    }

                    Label {
                        anchors.centerIn: parent
                        visible: themePickerModel.count === 0
                        text: qsTr("No themes match.")
                        color: theme.textFaint
                        font.pixelSize: root.scaled(12)
                    }
                }
            }

            Item {
                width: parent.width
                height: root.dvalue(32)

                QuietButton {
                    objectName: "newThemeButton"
                    anchors.left: parent.left
                    text: qsTr("New theme")
                    onClicked: root.openThemeEditorNew()
                }

                QuietButton {
                    objectName: "closeThemePicker"
                    anchors.right: parent.right
                    text: qsTr("Done")
                    onClicked: root.themePickerOpen = false
                }
            }
        }
    }

    ListModel {
        id: themePickerModel
    }

    Rectangle {
        id: pageHeader
        objectName: "pageHeader"
        visible: root.namedPageHeaderVisible
        anchors.top: topBar.bottom
        anchors.left: root.sidebarOpen ? sidebar.right : parent.left
        anchors.right: parent.right
        anchors.leftMargin: 28
        anchors.rightMargin: 28
        height: 44
        color: "transparent"

        Label {
            id: pageHeading
            objectName: "pageHeading"
            anchors.left: parent.left
            anchors.right: favouriteStar.left
            anchors.verticalCenter: parent.verticalCenter
            text: journal.page_name
            color: theme.text
            font.family: root.noteFont
            font.pixelSize: root.scaled(22)
            font.bold: true
            elide: Text.ElideRight
        }

        Item {
            id: favouriteStar
            objectName: "favouriteStar"
            width: 32
            height: 32
            anchors.right: pageMenuButton.left
            anchors.verticalCenter: parent.verticalCenter

            Label {
                anchors.centerIn: parent
                text: journal.page_favourite ? "\u2605" : "\u2606"
                color: journal.page_favourite ? theme.warning : theme.textGhost
                font.pixelSize: root.scaled(18)
            }

            MouseArea {
                anchors.fill: parent
                cursorShape: Qt.PointingHandCursor
                onClicked: journal.toggle_favourite(journal.page_name, !journal.page_favourite)
            }
        }

        QuietButton {
            id: pageMenuButton
            objectName: "pageMenuButton"
            text: qsTr("…")
            height: 28
            anchors.right: viewSwitch.left
            anchors.rightMargin: 10
            anchors.verticalCenter: parent.verticalCenter
            onClicked: {
                root.pageActionName = journal.page_name
                pageMenu.open()
            }
        }

        Row {
            id: viewSwitch
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            spacing: root.dvalue(6)

            QuietButton {
                objectName: "outlineButton"
                text: qsTr("Outline")
                height: 28
                variant: journal.view === "board" ? "default" : "active"
                onClicked: {
                    if (journal.view !== "page") journal.show_outline(journal.page_name)
                }
            }

            QuietButton {
                objectName: "boardButton"
                text: qsTr("Board")
                height: 28
                variant: journal.view === "board" ? "active" : "default"
                onClicked: {
                    if (journal.view !== "board") journal.open_board(journal.page_name)
                }
            }

            QuietButton {
                objectName: "boardBlockButton"
                text: qsTr("Block +")
                height: 28
                visible: journal.view === "board"
                onClicked: journal.board_begin_pick()
            }
        }
    }

    Popup {
        id: pageMenu
        parent: pageMenuButton
        x: -width + pageMenuButton.width
        y: pageMenuButton.height + 4
        width: 160
        modal: true
        focus: true
        closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
        padding: 6

        background: Rectangle {
            color: theme.page
            border.color: theme.border
            radius: root.dvalue(6)
        }

        contentItem: Column {
            width: 148
            spacing: root.dvalue(2)

            QuietButton {
                objectName: "renamePageMenuItem"
                width: parent.width
                text: qsTr("Rename")
                onClicked: {
                    pageMenu.close()
                    renamePageDialog.open()
                }
            }

            QuietButton {
                objectName: "deletePageMenuItem"
                width: parent.width
                text: qsTr("Delete")
                onClicked: {
                    pageMenu.close()
                    deletePageDialog.open()
                }
            }
        }
    }

    Rectangle {
        id: remoteStrip
        objectName: "remoteStrip"
        visible: journal.ready && journal.error === "" && journal.view === "journal"
                 && !root.settingsOpen
        anchors.top: topBar.bottom
        anchors.topMargin: 20
        anchors.left: root.sidebarOpen ? sidebar.right : parent.left
        anchors.leftMargin: 28
        anchors.right: parent.right
        anchors.rightMargin: 28
        height: 22
        color: "transparent"

        readonly property var current: root.remoteValue(journal.remote_current)

        Row {
            anchors.left: parent.left
            anchors.verticalCenter: parent.verticalCenter
            spacing: root.dvalue(10)

            Label {
                objectName: "remoteStripLabel"
                text: remoteStrip.current ? remoteStrip.current.label : ""
                color: theme.textMuted
                font.pixelSize: root.scaled(12)
                font.bold: true
            }

            Label {
                objectName: "remoteStripPercent"
                text: remoteStrip.current
                      ? (remoteStrip.current.percent
                         ? remoteStrip.current.percent + "%"
                         : qsTr("no written days"))
                      : ""
                color: theme.text
                font.pixelSize: root.scaled(12)
            }

            Label {
                objectName: "remoteStripCounts"
                text: remoteStrip.current
                      ? qsTr("%1 of %2 written days")
                        .arg(remoteStrip.current.remote)
                        .arg(remoteStrip.current.written)
                      : ""
                color: theme.textGhost
                font.pixelSize: root.scaled(12)
            }
        }
    }

    ListView {
        id: list
        objectName: "column"
        anchors.top: root.namedPageHeaderVisible ? pageHeader.bottom
                      : (remoteStrip.visible ? remoteStrip.bottom : topBar.bottom)
        anchors.topMargin: root.namedPageHeaderVisible ? 10 : 28
        anchors.bottom: parent.bottom
        anchors.left: root.sidebarOpen ? sidebar.right : parent.left
        anchors.right: parent.right
        anchors.margins: 28
        model: journal
        spacing: root.dvalue(3)
        clip: true
        // The results view has no editor to hold the caret, so the list takes the focus while it is
        // showing and Esc leaves from here. A window shortcut would need the window to be active.
        focus: journal.view === "search"
        Keys.onPressed: (event) => {
            if (event.key === Qt.Key_Escape && journal.view === "search") {
                journal.back()
                event.accepted = true
            }
        }
        // No off-screen delegate cache: every save rebuilds the model, and a cached delegate from before
        // the rebuild lingers in the tree — invisible on screen, visible to anything that walks it.
        cacheBuffer: 0
        boundsBehavior: Flickable.StopAtBounds
        visible: journal.ready && journal.error === "" && journal.view !== "board"

        ScrollBar.vertical: ScrollBar {}

        // Days load lazily backwards: reaching the end of what is loaded pulls in a chunk older.
        onAtYEndChanged: {
            if (atYEnd && count > 0) {
                journal.load_more()
            }
        }

        delegate: Item {
            id: rowItem
            objectName: "blockRow"
            width: list.width
            height: rowItem.isCollapsedMention
                    || (root.namedPageHeaderVisible && kind === "page-header" && model.date === "")
                    ? 0
                    : (rowItem.isHeading
                       ? sectionHeading.implicitHeight + 22
                       : blockRow.height + rowItem.diagramSpace)

            property alias blockEditor: editor
            property bool isBlock: kind === "block" || kind === "placeholder"
            property int rowDepth: model.depth
            property string rowDate: model.date
            property bool rowRemote: model.remote
            property int guideCount: isBlock ? rowDepth : 0
            property bool isHeading: kind === "heading" || kind === "agenda-header"
                    || kind === "page-header" || kind === "reference-header"
                    || kind === "unlinked-header"
            property bool isAgenda: kind === "agenda-row"
            property bool isReference: kind === "reference-row" || kind === "unlinked-row"
            property bool isResultPage: kind === "search-page"
            property bool isCollapsedMention: kind === "unlinked-row" && !root.unlinkedExpanded
            property bool hovered: false
            property bool isBlockRow: isBlock
            property bool editing: root.editingRow === index
            // A block's diagram is drawn under its line, so the row has to grow to hold it.
            property real diagramSpace: diagramArea.visible ? diagramArea.implicitHeight + 8 : 0

            HoverHandler {
                onHoveredChanged: rowItem.hovered = hovered
            }

            // A date heading, or the "Scheduled" section heading.
            Rectangle {
                visible: rowItem.isHeading && index > 0
                anchors.top: parent.top
                anchors.topMargin: 6
                width: parent.width
                height: 1
                color: theme.rule
            }

            Label {
                id: sectionHeading
                objectName: model.kind === "page-header" && model.date !== "" ? "pageHeading"
                           : (model.kind === "unlinked-header" ? "unlinkedToggle" : "")
                visible: rowItem.isHeading
                         && !(root.namedPageHeaderVisible && model.kind === "page-header"
                              && model.date === "")
                anchors.left: parent.left
                anchors.bottom: parent.bottom
                anchors.bottomMargin: 4
                anchors.right: root.offersDayRemote(model.kind, model.date)
                               ? remoteToggle.left : parent.right
                anchors.rightMargin: root.offersDayRemote(model.kind, model.date) ? 8 : 0
                text: (model.kind === "heading" || (model.kind === "page-header" && model.date !== ""))
                      ? Qt.formatDate(new Date(model.date + "T12:00:00"), "dddd, MMMM d, yyyy")
                      : (model.kind === "unlinked-header"
                         ? (root.unlinkedExpanded ? "▾ " : "▸ ") + model.text
                         : model.text)
                color: model.kind === "page-header" ? theme.text : theme.textMuted
                font.family: root.noteFont
                font.pixelSize: root.scaled(model.kind === "heading" ? 15 : (model.kind === "page-header" ? 22 : 12))
                font.bold: true
                font.capitalization: (model.kind === "heading" || model.kind === "page-header")
                                     ? Font.MixedCase : Font.AllUppercase

                // The mentions group is the one heading you can click.
                MouseArea {
                    anchors.fill: parent
                    enabled: model.kind === "unlinked-header"
                    cursorShape: model.kind === "unlinked-header" ? Qt.PointingHandCursor : Qt.ArrowCursor
                    onClicked: root.unlinkedExpanded = !root.unlinkedExpanded
                }
            }

            QuietButton {
                id: remoteToggle
                objectName: "remoteToggle"
                visible: root.offersDayRemote(model.kind, model.date)
                text: qsTr("Remote")
                height: 24
                leftPadding: root.dvalue(9)
                rightPadding: root.dvalue(9)
                topPadding: root.dvalue(3)
                bottomPadding: root.dvalue(3)
                variant: model.remote ? "active" : "default"
                anchors.right: parent.right
                anchors.bottom: sectionHeading.bottom
                anchors.bottomMargin: -4
                onClicked: {
                    root.rebuilding = true
                    journal.set_remote(model.date, !model.remote)
                }
            }

            // Anchored layout rather than a Row: an editor whose width is computed from its own
            // x inside a Row is a binding loop, and Qt resolves it by collapsing the width to 0.
            Item {
                id: blockRow
                visible: !rowItem.isHeading && !rowItem.isCollapsedMention
                width: parent.width
                height: Math.max(editor.visible ? editor.implicitHeight
                                                : (rendered.visible ? rendered.implicitHeight : 0), 24)

                Item {
                    id: indentSpacer
                    width: 24 + model.depth * 24
                    height: 1
                }

                Repeater {
                    model: rowItem.guideCount
                    delegate: Rectangle {
                        objectName: "indentGuide"
                        x: (index + 1) * 24 + 10
                        y: -2
                        width: 1
                        height: blockRow.height + 4
                        color: theme.rule
                    }
                }

                Item {
                    id: foldButton
                    objectName: "foldButton"
                    visible: rowItem.isBlock && model.foldable
                    x: model.depth * 24
                    width: 14
                    height: 20
                    anchors.verticalCenter: parent.verticalCenter

                    Label {
                        anchors.centerIn: parent
                        text: model.collapsed ? "▸" : "▾"
                        color: theme.textGhost
                        font.pixelSize: root.scaled(12)
                    }

                    MouseArea {
                        anchors.fill: parent
                        cursorShape: Qt.PointingHandCursor
                        onClicked: root.toggleFold(index, model.depth, model.collapsed)
                    }
                }

                Rectangle {
                    visible: rowItem.isBlock && model.marker === "" && !rowItem.hovered && !editor.activeFocus
                    x: indentSpacer.width + 8.5
                    width: 5
                    height: 5
                    radius: root.dvalue(2.5)
                    anchors.verticalCenter: parent.verticalCenter
                    color: model.collapsed ? theme.accent : theme.textGhost
                }

                // The marker box is both the affordance and the state.
                Rectangle {
                    id: markerBox
                    objectName: rowItem.isAgenda ? "agendaCheck" : "blockCheck"
                    // Only worth drawing when it says something, or when the pointer is near it.
                    visible: model.marker !== "" || rowItem.hovered || editor.activeFocus
                    x: indentSpacer.width + 4
                    width: 14
                    height: 14
                    radius: root.dvalue(3)
                    anchors.verticalCenter: parent.verticalCenter
                    color: model.marker === "" ? "transparent" : root.markerColour(model.marker)
                    border.color: root.markerColour(model.marker)
                    border.width: 1

                    Label {
                        anchors.centerIn: parent
                        visible: model.marker === "DONE"
                        text: "\u2713"
                        color: theme.page
                        font.pixelSize: root.scaled(10)
                        font.bold: true
                    }

                    MouseArea {
                        anchors.fill: parent
                        acceptedButtons: Qt.LeftButton
                        cursorShape: Qt.PointingHandCursor
                        onClicked: {
                            root.rebuilding = true
                            if (rowItem.isAgenda) {
                                // Checking something off means "done", not "next marker along".
                                journal.set_marker(index, "DONE")
                            } else {
                                journal.cycle_marker(index)
                            }
                        }
                    }
                }

                Rectangle {
                    id: markerBadge
                    visible: model.marker !== ""
                    x: markerBox.x + markerBox.width + 5
                    width: markerLabel.implicitWidth + 10
                    height: 18
                    radius: root.dvalue(4)
                    anchors.verticalCenter: parent.verticalCenter
                    color: model.marker === "TODO"
                           ? theme.warningBg
                           : (model.marker === "DOING" ? theme.accentBg : theme.successBg)

                    Label {
                        id: markerLabel
                        anchors.centerIn: parent
                        text: model.marker
                        color: root.markerColour(model.marker)
                        font.pixelSize: root.scaled(10)
                        font.bold: true
                    }
                }

                Rectangle {
                    id: scheduledChipBox
                    visible: !rowItem.isAgenda && model.scheduled !== ""
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    width: scheduledChip.implicitWidth + 12
                    height: 20
                    radius: root.dvalue(4)
                    color: model.overdue ? theme.dangerBg : theme.chipBg

                    Label {
                        id: scheduledChip
                        anchors.centerIn: parent
                        text: formatDay(model.scheduled)
                        color: model.overdue ? theme.danger : theme.textFaint
                        font.pixelSize: root.scaled(11)
                    }
                }

                TextEdit {
                    id: editor
                    objectName: "blockEditor"
                    visible: rowItem.isBlock && (rowItem.editing || model.text === "")
                    anchors.left: markerBadge.visible ? markerBadge.right : markerBox.right
                    anchors.leftMargin: 8
                    anchors.right: scheduledChipBox.visible ? scheduledChipBox.left : parent.right
                    anchors.rightMargin: 8
                    anchors.verticalCenter: parent.verticalCenter
                    text: model.text
                    color: model.marker === "DONE" ? theme.textFaint : theme.text
                    font.family: root.noteFont
                    font.pixelSize: root.scaled(16)
                    font.strikeout: model.marker === "DONE"
                    wrapMode: TextEdit.Wrap
                    selectByMouse: true
                    activeFocusOnPress: true

                    // A block is always in edit mode, so a plain click has to keep meaning "put the
                    // caret here": only Ctrl+click navigates.
                    TapHandler {
                        acceptedModifiers: Qt.ControlModifier
                        onSingleTapped: (event) => {
                            const position = editor.positionAt(event.position.x, event.position.y)
                            root.openLink(journal.link_at(editor.text, position))
                        }
                    }

                    // Restores the caret when the model rebuild hands focus back, and flushes a
                    // pending debounced save when the block is left.
                    onActiveFocusChanged: {
                        journal.set_agent_busy(activeFocus)
                        if (activeFocus) {
                            root.editingRow = index
                            if (root.wantsFocus) {
                                cursorPosition = Math.min(root.focusCursor, length)
                            }
                        } else if (!root.rebuilding && root.editingRow === index) {
                            // The block goes back to its rendered form once the caret has left it.
                            root.editingRow = -1
                        }
                        if (!activeFocus && debounce.running && !root.rebuilding) {
                            debounce.stop()
                            root.rebuilding = true
                            journal.edit(index, editor.text)
                        }
                    }

                    // Typing is debounced; structural keys flush immediately.
                    Timer {
                        id: debounce
                        interval: 250
                        onTriggered: {
                            root.rebuilding = true
                            journal.edit(index, editor.text)
                        }
                    }

                    // The text and the caret decide whether the command menu is up. A token under the
                    // caret opens it and takes saving out of the debounce's hands — saving would rebuild
                    // the model, destroy this editor, and with it the caret rectangle the menu hangs
                    // from. Anything else closes the menu and gives saving back.
                    function syncSlash() {
                        const token = root.slashTokenAt(editor.text, editor.cursorPosition)
                        if (token !== null && root.slashMatches(token.query).length > 0) {
                            debounce.stop()
                            root.openSlash(index, token, editor.text, model.text,
                                           root.caretAnchor(editor))
                            return
                        }
                        if (root.slashRow === index) {
                            root.dropSlash()
                        }
                        // Only text that differs from the stored one needs saving: a caret that merely
                        // moved inside a block would otherwise queue a save, rebuild the model and put
                        // the caret back where it was.
                        if (!editor.inputMethodComposing && editor.text !== model.text) {
                            debounce.restart()
                        }
                    }

                    onTextChanged: {
                        if (root.rebuilding || (!activeFocus && editor.text === model.text)) {
                            return
                        }
                        root.focusRow = index
                        root.focusCursor = cursorPosition
                        root.wantsFocus = true
                        root.unsaved = Object.assign({}, root.unsaved, { [index]: editor.text })
                        syncSlash()
                        root.syncLink(index, editor, debounce)
                    }

                    // Moving the caret off the token — or back over it with Backspace — is the menu
                    // losing its subject, not a command being cancelled.
                    onCursorPositionChanged: {
                        if (root.rebuilding || (root.slashRow !== index && root.slashRow !== -1)) {
                            return
                        }
                        syncSlash()
                        root.syncLink(index, editor, debounce)
                    }

                    onInputMethodComposingChanged: {
                        if (!inputMethodComposing) {
                            debounce.restart()
                        }
                    }

                    Keys.onPressed: (event) => {
                        // The completion list owns the navigation keys while it is up, just like the
                        // slash menu below it.
                        if (root.linkRow === index) {
                            const count = root.linkItems.length
                            if (event.key === Qt.Key_Down) {
                                if (count > 0) {
                                    root.linkSelected = root.linkSelected < 0
                                        ? 0 : (root.linkSelected + 1) % count
                                }
                                event.accepted = true
                                return
                            } else if (event.key === Qt.Key_Up) {
                                if (count > 0) {
                                    root.linkSelected = root.linkSelected < 0
                                        ? count - 1
                                        : (root.linkSelected + count - 1) % count
                                }
                                event.accepted = true
                                return
                            } else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                                const picked = count > 0 && root.linkSelected >= 0
                                    ? root.linkItems[root.linkSelected] : undefined
                                root.commitLink(picked)
                                event.accepted = true
                                return
                            } else if (event.key === Qt.Key_Escape) {
                                root.closeLinkMenu()
                                event.accepted = true
                                return
                            }
                        }
                        // The menu is open under this block, so it owns the navigation keys before the
                        // block does: Enter picks a command instead of splitting, Up/Down move the
                        // highlight instead of the caret, Esc leaves the token as ordinary text.
                        if (root.slashRow === index && root.slashItems.length > 0) {
                            const count = root.slashItems.length
                            if (event.key === Qt.Key_Down) {
                                root.slashSelected = (root.slashSelected + 1) % count
                                event.accepted = true
                                return
                            } else if (event.key === Qt.Key_Up) {
                                root.slashSelected = (root.slashSelected + count - 1) % count
                                event.accepted = true
                                return
                            } else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                                debounce.stop()
                                root.pickSlash(root.slashSelected)
                                event.accepted = true
                                return
                            } else if (event.key === Qt.Key_Escape) {
                                root.dropSlash()
                                if (!editor.inputMethodComposing) {
                                    debounce.restart()
                                }
                                event.accepted = true
                                return
                            }
                        } else if ((event.key === Qt.Key_Up || event.key === Qt.Key_Down)
                                   && (event.modifiers
                                       & (Qt.ControlModifier | Qt.AltModifier | Qt.ShiftModifier)) === 0
                                   && editor.selectedText.length === 0) {
                            const up = event.key === Qt.Key_Up
                            const onEdge = up
                                ? editor.text.lastIndexOf("\n", editor.cursorPosition - 1) < 0
                                : editor.text.indexOf("\n", editor.cursorPosition) < 0
                            if (onEdge) {
                                const target = root.editableRowFrom(index, up ? -1 : 1)
                                if (target >= 0) {
                                    root.focusCursor = up ? 1000000 : 0
                                    root.wantsFocus = true
                                    if (!root.focusBlock(target)) {
                                        Qt.callLater(root.focusBlock, target)
                                    }
                                    event.accepted = true
                                }
                            }
                        } else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                            debounce.stop()
                            if ((event.modifiers & Qt.ShiftModifier)
                                    || journal.in_fence(editor.text, cursorPosition)) {
                                // A line break inside the block: a fence or a diagram needs one, while
                                // plain Enter must keep meaning "new block". Inside an open fence, Enter
                                // continues it — typing ``` should be all it takes.
                                editor.insert(editor.cursorPosition, "\n")
                                root.focusRow = index
                                root.focusCursor = editor.cursorPosition
                                root.wantsFocus = true
                                root.unsaved = Object.assign({}, root.unsaved, { [index]: editor.text })
                                debounce.restart()
                            } else {
                                root.rebuilding = true
                                if (event.modifiers & Qt.ControlModifier) {
                                    // Ctrl+Enter marks the block; plain Enter splits it.
                                    journal.cycle_marker(index)
                                } else {
                                    root.focusRow = index + 1
                                    root.focusCursor = 0
                                    root.wantsFocus = true
                                    journal.submit_block(index, cursorPosition, text)
                                }
                            }
                            event.accepted = true
                        } else if (event.key === Qt.Key_B
                                   && (event.modifiers & Qt.ControlModifier)) {
                            // TextEdit binds Ctrl+B to bold: take the key and do the thing here, where
                            // the key is certain to arrive, rather than relying on a window shortcut.
                            root.sidebarOpen = !root.sidebarOpen
                            event.accepted = true
                        } else if (event.key === Qt.Key_K
                                   && (event.modifiers & Qt.ControlModifier)) {
                            // TextEdit binds Ctrl+K to delete-to-end-of-line, which would delete the
                            // block text instead of searching.
                            root.focusSearch()
                            event.accepted = true
                        } else if (event.key === Qt.Key_S
                                   && (event.modifiers & Qt.ControlModifier)
                                   && (event.modifiers & Qt.ShiftModifier)) {
                            datePopup.openFor(index)
                            event.accepted = true
                        } else if (event.key === Qt.Key_T
                                   && (event.modifiers & Qt.ControlModifier)
                                   && (event.modifiers & Qt.ShiftModifier)) {
                            // Claimed here like Ctrl+K and Ctrl+B: the key is certain to arrive
                            // in the delegate, and the editor does nothing with it.
                            root.toggleThemePicker()
                            event.accepted = true
                        } else if (event.key === Qt.Key_R
                                   && (event.modifiers & Qt.ControlModifier)
                                   && (event.modifiers & Qt.ShiftModifier)) {
                            // The day of this block, or the day page it sits on. A board has no editor,
                            // so this never reaches one there.
                            root.rebuilding = true
                            if (journal.view === "journal") {
                                journal.set_remote(rowItem.rowDate, !rowItem.rowRemote)
                            } else if (journal.view === "page"
                                       && root.isDateName(journal.page_name)) {
                                journal.set_remote(journal.page_name, !journal.page_remote)
                            }
                            event.accepted = true
                        } else if (event.key === Qt.Key_Tab) {
                            debounce.stop()
                            root.rebuilding = true
                            journal.edit(index, text)
                            journal.indent(index)
                            event.accepted = true
                        } else if (event.key === Qt.Key_Backtab) {
                            debounce.stop()
                            root.rebuilding = true
                            journal.edit(index, text)
                            journal.outdent(index)
                            event.accepted = true
                        } else if (event.key === Qt.Key_Backspace && text.length === 0) {
                            // Backspace on an empty block removes it; on a day's first block the
                            // core refuses to merge across days, so nothing is lost.
                            debounce.stop()
                            if (!model.placeholder) {
                                root.rebuilding = true
                                journal.remove(index)
                            }
                            event.accepted = true
                        } else if (event.key === Qt.Key_Z && (event.modifiers & Qt.ControlModifier)) {
                            // TextEdit would swallow Ctrl+Z for its own per-widget undo, which knows
                            // nothing about block creation, indentation, or other days.
                            debounce.stop()
                            root.rebuilding = true
                            if (text !== model.text) {
                                journal.edit(index, text)
                            }
                            if (event.modifiers & Qt.ShiftModifier) {
                                journal.redo()
                            } else {
                                journal.undo()
                            }
                            event.accepted = true
                        } else if (event.key === Qt.Key_Up) {
                            root.focusCursor = 0
                            root.focusBlock(index - 1)
                            event.accepted = true
                        } else if (event.key === Qt.Key_Down) {
                            root.focusCursor = 0
                            root.focusBlock(index + 1)
                            event.accepted = true
                        }
                    }
                }

                // The same block, read rather than edited: marks gone, links still links. Clicking it
                // swaps in the editor and puts the caret where the click landed.
                TextEdit {
                    id: rendered
                    objectName: "blockRendered"
                    visible: rowItem.isBlock && !rowItem.editing && model.text !== ""
                    textFormat: TextEdit.RichText
                    text: model.html
                    readOnly: true
                    selectByMouse: false
                    anchors.left: markerBadge.visible ? markerBadge.right : markerBox.right
                    anchors.leftMargin: 8
                    anchors.right: scheduledChipBox.visible ? scheduledChipBox.left : parent.right
                    anchors.rightMargin: 8
                    anchors.verticalCenter: parent.verticalCenter
                    color: model.marker === "DONE" ? theme.textFaint : theme.text
                    font.family: root.noteFont
                    font.pixelSize: root.scaled(16)
                    font.strikeout: model.marker === "DONE"
                    wrapMode: TextEdit.Wrap

                    // The pointer turns into a hand over a link and stays an I-beam elsewhere.
                    onLinkHovered: (link) => rendered.cursorShape =
                                    link === "" ? Qt.IBeamCursor : Qt.PointingHandCursor

                    // A click on a link follows it; a click anywhere else starts editing there. The tap
                    // handler takes the press, so the read-only view never gets to emit `linkActivated`
                    // and the link is resolved here, with the same hit test the view uses.
                    TapHandler {
                        onSingleTapped: (event) => {
                            const link = rendered.linkAt(event.position.x, event.position.y)
                            if (link !== "") {
                                root.openLink(link)
                                return
                            }
                            const shown = rendered.positionAt(event.position.x, event.position.y)
                            root.beginEdit(index, journal.raw_position(model.text, shown))
                        }
                    }
                }

                // An agenda row is the same block seen from today: read it, or check it off here.
                Label {
                    id: agendaText
                    objectName: "summaryRow"
                    visible: rowItem.isAgenda || rowItem.isReference || rowItem.isResultPage
                    anchors.left: markerBadge.visible ? markerBadge.right : markerBox.right
                    anchors.leftMargin: 8
                    anchors.right: sourceLabel.visible ? sourceLabel.left : parent.right
                    anchors.rightMargin: sourceLabel.visible ? 10 : 8
                    anchors.verticalCenter: parent.verticalCenter
                    height: parent.height
                    verticalAlignment: Text.AlignVCenter
                    clip: true
                    // Summary rows are not edited, so they show the finished text: marks dropped and
                    // links live.
                    text: model.html === "" ? qsTr("(empty block)") : model.html
                    textFormat: Text.RichText
                    onLinkActivated: (link) => root.openLink(link)
                    color: model.overdue ? theme.danger : theme.text
                    font.family: root.noteFont
                    font.pixelSize: root.scaled(16)
                    elide: Text.ElideRight
                }

                // A page found by name opens with one click: this row is a result, not an editor.
                MouseArea {
                    anchors.fill: agendaText
                    enabled: rowItem.isResultPage
                    cursorShape: Qt.PointingHandCursor
                    onClicked: root.openPage(model.text)
                }

                Label {
                    id: sourceLabel
                    objectName: "sourceLabel"
                    visible: rowItem.isAgenda || rowItem.isReference
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    leftPadding: root.dvalue(6)
                    rightPadding: root.dvalue(6)
                    topPadding: root.dvalue(2)
                    bottomPadding: root.dvalue(2)
                    background: Rectangle {
                        radius: root.dvalue(4)
                        color: model.overdue ? theme.dangerBg : theme.chipBg
                    }
                    text: {
                        if (rowItem.isReference) {
                            const isDate = /^\d{4}-\d{2}-\d{2}$/.test(model.source)
                            return isDate ? "from " + formatDay(model.source) : "from " + model.source
                        }
                        if (!rowItem.isAgenda) {
                            return ""
                        }
                        const day = formatDay(model.scheduled)
                        const isDate = /^\d{4}-\d{2}-\d{2}$/.test(model.source)
                        if (model.source === "" || model.source === model.scheduled) {
                            return day
                        }
                        return day + " · from " + (isDate ? formatDay(model.source) : model.source)
                    }
                    color: model.overdue ? theme.danger : theme.textFaint
                    font.pixelSize: root.scaled(11)

                }

                // Only the "from …" label navigates, and the target sits over the label rather than
                // inside it: a MouseArea nested in a Label is not reliably hit.
                MouseArea {
                    anchors.fill: sourceLabel
                    anchors.margins: -4
                    enabled: rowItem.isReference
                    cursorShape: Qt.PointingHandCursor
                    onClicked: root.openSource(model.blockId, model.source)
                }
            }

            // A ```mermaid fence draws its diagram here, under the fence itself. A failed diagram keeps
            // the fence as code and says why in one quiet line.
            Column {
                id: diagramArea
                visible: (model.diagram !== "" || model.diagramError !== "")
                         && !rowItem.isHeading && !rowItem.isCollapsedMention
                anchors.top: blockRow.bottom
                anchors.topMargin: 8
                // A sibling, not the editor: an anchor target has to be a parent or a sibling.
                anchors.left: blockRow.left
                anchors.leftMargin: editor.x
                anchors.right: blockRow.right
                spacing: root.dvalue(6)

                Rectangle {
                    visible: model.diagram !== ""
                    width: Math.min(diagramImg.implicitWidth + 16, diagramArea.width)
                    height: diagramImg.height + 16
                    color: theme.panel
                    border.color: theme.rule
                    radius: root.dvalue(6)

                    Image {
                        id: diagramImg
                        objectName: "diagram"
                        visible: model.diagram !== ""
                        anchors.centerIn: parent
                        source: model.diagram
                        width: Math.min(implicitWidth, Math.max(0, diagramArea.width - 16))
                        height: implicitWidth > 0
                                ? Math.min(width * implicitHeight / implicitWidth, 420)
                                : 0
                        fillMode: Image.PreserveAspectFit
                        asynchronous: true
                    }
                }

                Label {
                    objectName: "diagramError"
                    visible: model.diagramError !== ""
                    text: model.diagramError
                    color: theme.danger
                    font.pixelSize: root.scaled(12)
                    width: parent.width
                    leftPadding: root.dvalue(10)
                    rightPadding: root.dvalue(10)
                    topPadding: root.dvalue(6)
                    bottomPadding: root.dvalue(6)
                    wrapMode: Text.WrapAtWordBoundaryOrAnywhere
                    background: Rectangle {
                        color: theme.dangerBg
                        border.color: theme.danger
                        radius: root.dvalue(6)
                    }
                }
            }
        }
    }

    // The canvas is Excalidraw in a local, offline bundle. The journal object is the only bridge: the
    // page asks for blocks and saves the document, and QML pushes the answers back in.
    WebChannel {
        id: blockChannel
    }

    WebEngineView {
        id: blockWeb
        objectName: "boardView"
        anchors.top: root.namedPageHeaderVisible ? pageHeader.bottom : topBar.bottom
        anchors.bottom: parent.bottom
        anchors.left: root.sidebarOpen ? sidebar.right : parent.left
        anchors.right: parent.right
        anchors.margins: 12
        visible: journal.ready && journal.error === "" && journal.view === "board"
        url: journal.board_web_url()
        webChannel: blockChannel
        settings.localContentCanAccessFileUrls: true
        settings.localContentCanAccessRemoteUrls: false
        settings.javascriptCanOpenWindows: false
        settings.fullScreenSupportEnabled: false

        property bool loaded: false
        property bool initialized: false

        onLoadingChanged: function(loadRequest) {
            if (loadRequest.status === WebEngineView.LoadSucceededStatus) {
                loaded = true
                root.loadBoardDocument()
            } else if (loadRequest.status === WebEngineView.LoadFailedStatus) {
                loaded = false
            }
        }

        Connections {
            target: journal

            function onBoard_blocksChanged() {
                if (blockWeb.loaded) {
                    blockWeb.runJavaScript("window.lognotesBlocks(" + JSON.stringify(journal.board_blocks) + ")")
                }
            }

            function onThemeChanged() {
                root.pushBoardTheme()
            }

            function onThemesChanged() {
                root.pushBoardTheme()
            }

            function onBoardChanged() {
                if (blockWeb.loaded) {
                    root.loadBoardDocument()
                }
            }

            function onBoard_pickChanged() {
                root.openBlockPicker(journal.board_pick)
            }
        }
    }

    Rectangle {
        id: errorPane
        anchors.fill: parent
        color: theme.page
        visible: !journal.ready && journal.error !== ""

        Column {
            anchors.centerIn: parent
            spacing: root.dvalue(14)
            width: Math.min(parent.width - 80, 620)

            Label {
                text: qsTr("LogNotes could not open its database.")
                color: theme.text
                font.pixelSize: root.scaled(18)
                font.bold: true
            }

            Label {
                width: parent.width
                text: journal.error
                wrapMode: Text.WrapAtWordBoundaryOrAnywhere
                color: theme.dangerText
            }

            Label {
                width: parent.width
                text: qsTr("Your notes are still on disk; LogNotes just cannot open them right now.")
                wrapMode: Text.WrapAtWordBoundaryOrAnywhere
                color: theme.textMuted
            }

            Row {
                spacing: root.dvalue(10)

                QuietButton {
                    objectName: "restoreBackupFromError"
                    visible: journal.can_restore
                    text: qsTr("Restore a backup…")
                    onClicked: root.restoreBackupFile.open()
                }

                QuietButton {
                    text: qsTr("Retry")
                    onClicked: journal.start()
                }

                QuietButton {
                    text: qsTr("Quit")
                    onClicked: Qt.quit()
                }
            }
        }
    }

    Label {
        visible: journal.ready && journal.error !== ""
        anchors.bottom: parent.bottom
        anchors.right: parent.right
        anchors.margins: 12
        text: journal.error
        color: theme.dangerText
    }

    Label {
        objectName: "journalNote"
        visible: journal.ready && journal.error === "" && journal.note !== "" && !root.settingsOpen
        anchors.bottom: parent.bottom
        anchors.right: parent.right
        anchors.margins: 14
        leftPadding: root.dvalue(12)
        rightPadding: root.dvalue(12)
        topPadding: root.dvalue(8)
        bottomPadding: root.dvalue(8)
        text: journal.note
        color: theme.textMuted
        font.pixelSize: root.scaled(12)
        wrapMode: Text.WordWrap
        background: Rectangle {
            color: theme.panel
            border.color: theme.border
            radius: root.dvalue(6)
        }
    }

    ThemedDialog {
        id: newBoardDialog
        objectName: "newBoardDialog"
        title: qsTr("New board")
        modal: true
        width: 400

        contentItem: Column {
            width: 360
            spacing: root.dvalue(10)

            Label {
                width: parent.width
                text: qsTr("A board is a named page with a canvas. Its own notes stay editable in the outline.")
                color: theme.textMuted
                font.pixelSize: root.scaled(12)
                wrapMode: Text.WordWrap
            }

            QuietField {
                id: boardNameField
                objectName: "boardNameField"
                width: parent.width
                placeholderText: qsTr("Board name")
                onAccepted: {
                    if (text.trim() !== "") {
                        journal.create_board(text.trim())
                        newBoardDialog.close()
                    }
                }
            }

            Row {
                spacing: root.dvalue(8)
                anchors.right: parent.right

                QuietButton {
                    objectName: "cancelNewBoard"
                    text: qsTr("Cancel")
                    onClicked: newBoardDialog.close()
                }

                QuietButton {
                    text: qsTr("Create")
                    variant: "primary"
                    onClicked: {
                        if (boardNameField.text.trim() !== "") {
                            journal.create_board(boardNameField.text.trim())
                            newBoardDialog.close()
                        }
                    }
                }
            }
        }

        onOpened: boardNameField.forceActiveFocus()
    }

    // The block picker: search the graph, then add a card or relink a missing one.
    Dialog {
        id: blockPicker
        objectName: "blockPicker"
        title: root.pickerMode === "relink" ? qsTr("Relink block") : qsTr("Add a block")
        modal: true
        anchors.centerIn: parent
        width: 420
        padding: 18

        onClosed: journal.board_clear_pick()

        contentItem: Column {
            spacing: root.dvalue(12)

            TextField {
                id: pickerField
                objectName: "pickerField"
                width: parent.width
                placeholderText: qsTr("Search blocks")
                onTextChanged: pickerSearch.restart()
                onAccepted: {
                    if (pickerModel.count > 0) {
                        root.choosePickerBlock(pickerModel.get(0).blockId)
                    }
                }
            }

            ListView {
                width: parent.width
                height: 260
                clip: true
                model: pickerModel
                delegate: ItemDelegate {
                    objectName: "pickerHit"
                    width: ListView.view.width
                    text: model.title
                    onClicked: root.choosePickerBlock(model.blockId)
                }
            }
        }

        Timer {
            id: pickerSearch
            interval: 120
            onTriggered: {
                const query = pickerField.text.trim()
                if (query !== "") {
                    journal.search(query)
                } else {
                    pickerModel.clear()
                }
            }
        }
    }

    // ---- the settings page ----------------------------------------------------------------
    Rectangle {
        id: settingsPage
        objectName: "settingsPage"
        anchors.top: topBar.bottom
        anchors.bottom: parent.bottom
        anchors.left: root.sidebarOpen ? sidebar.right : parent.left
        anchors.right: parent.right
        color: theme.page
        visible: root.settingsOpen
        focus: root.settingsOpen

        Keys.onPressed: (event) => {
            if (event.key === Qt.Key_Escape) {
                if (root.themeEditorOpen) {
                    root.requestCloseThemeEditor()
                } else {
                    root.closeSettings()
                }
                event.accepted = true
            }
        }

        Flickable {
            id: settingsFlickable
            objectName: "settingsFlickable"
            anchors.fill: parent
            anchors.margins: 28
            contentHeight: root.themeEditorOpen ? themeEditor.height : settingsColumn.height
            clip: true
            boundsBehavior: Flickable.StopAtBounds

            Column {
                id: settingsColumn
                visible: !root.themeEditorOpen
                width: parent.width
                spacing: root.dvalue(18)

                Label {
                    text: qsTr("Settings")
                    color: theme.text
                    font.pixelSize: root.scaled(22)
                    font.bold: true
                }

                // ---- the note font
                Column {
                    width: parent.width
                    spacing: root.dvalue(8)

                    Label {
                        text: qsTr("APPEARANCE")
                        color: theme.textGhost
                        font.pixelSize: root.scaled(10)
                        font.letterSpacing: 1.2
                        font.bold: true
                    }

                    Row {
                        width: parent.width
                        spacing: root.dvalue(12)

                        Label {
                            objectName: "themeNameLabel"
                            width: parent.width - themeChangeButton.width
                                   - newThemeSettingsButton.width - root.dvalue(24)
                            text: qsTr("Theme: %1").arg(root.activeTheme.name || qsTr("Light"))
                            color: theme.text
                            font.pixelSize: root.scaled(13)
                            elide: Text.ElideRight
                        }

                        QuietButton {
                            id: themeChangeButton
                            objectName: "chooseTheme"
                            text: qsTr("Change…")
                            leftPadding: root.dvalue(14)
                            rightPadding: root.dvalue(14)
                            topPadding: root.dvalue(7)
                            bottomPadding: root.dvalue(7)
                            onClicked: root.openThemePicker()
                        }

                        QuietButton {
                            id: newThemeSettingsButton
                            objectName: "newTheme"
                            text: qsTr("New theme")
                            leftPadding: root.dvalue(14)
                            rightPadding: root.dvalue(14)
                            topPadding: root.dvalue(7)
                            bottomPadding: root.dvalue(7)
                            onClicked: root.openThemeEditorNew()
                        }
                    }

                    Label {
                        objectName: "themeDetailLabel"
                        width: parent.width
                        text: qsTr("%1 · based on %2")
                              .arg(root.densityLabel(root.activeTheme.density || "comfortable"))
                              .arg(root.activeTheme.base === "dark" ? qsTr("Dark") : qsTr("Light"))
                        color: theme.textFaint
                        font.pixelSize: root.scaled(12)
                        elide: Text.ElideRight
                    }

                    Row {
                        width: parent.width
                        spacing: root.dvalue(12)

                        Label {
                            objectName: "noteFontLabel"
                            width: parent.width - fontChangeButton.width - 12
                            text: journal.font_family === ""
                                  ? qsTr("Note font: Default")
                                  : (root.fontInstalled(journal.font_family)
                                     ? qsTr("Note font: %1").arg(journal.font_family)
                                     : qsTr("Note font: %1 (not installed)").arg(journal.font_family))
                            color: theme.text
                            font.pixelSize: root.scaled(13)
                            elide: Text.ElideRight
                        }

                        QuietButton {
                            id: fontChangeButton
                            objectName: "chooseFont"
                            text: qsTr("Change…")
                            leftPadding: root.dvalue(14)
                            rightPadding: root.dvalue(14)
                            topPadding: root.dvalue(7)
                            bottomPadding: root.dvalue(7)
                            onClicked: fontDialog.open()
                        }
                    }

                    Label {
                        width: parent.width
                        text: qsTr("Applies to the note editor and rendered notes.")
                        color: theme.textFaint
                        font.pixelSize: root.scaled(12)
                        wrapMode: Text.WordWrap
                    }
                }

                Rectangle { width: parent.width; height: 1; color: theme.rule }

                // ---- where everything is
                Column {
                    width: parent.width
                    spacing: root.dvalue(8)

                    Label {
                        text: qsTr("DATA")
                        color: theme.textGhost
                        font.pixelSize: root.scaled(10)
                        font.letterSpacing: 1.2
                        font.bold: true
                    }

                    Row {
                        width: parent.width
                        spacing: root.dvalue(12)

                        Label {
                            width: parent.width - 140
                            text: journal.data_path
                            color: theme.text
                            font.pixelSize: root.scaled(13)
                            elide: Text.ElideMiddle
                        }

                        QuietButton {
                            objectName: "openDataFolder"
                            text: qsTr("Open folder")
                            onClicked: Qt.openUrlExternally(journal.data_folder)
                        }
                    }
                }

                Rectangle { width: parent.width; height: 1; color: theme.rule }

                // ---- remote work
                Column {
                    width: parent.width
                    spacing: root.dvalue(8)

                    Label {
                        text: qsTr("REMOTE WORK")
                        color: theme.textGhost
                        font.pixelSize: root.scaled(10)
                        font.letterSpacing: 1.2
                        font.bold: true
                    }

                    Label {
                        visible: remoteHistory.count === 0
                        text: qsTr("No written days yet — mark a journal day Remote to start the log.")
                        color: theme.textFaint
                        font.pixelSize: root.scaled(12)
                        wrapMode: Text.WordWrap
                    }

                    Repeater {
                        id: remoteHistory
                        model: root.remoteValue(journal.remote_history) || []

                        Label {
                            objectName: "remoteHistoryRow"
                            width: parent.width
                            text: modelData.label + " · "
                                  + (modelData.percent
                                     ? modelData.percent + "%"
                                     : qsTr("no written days"))
                                  + " · "
                                  + qsTr("%1 of %2 written days")
                                    .arg(modelData.remote)
                                    .arg(modelData.written)
                            color: theme.textMuted
                            font.pixelSize: root.scaled(12)
                        }
                    }
                }

                Rectangle { width: parent.width; height: 1; color: theme.rule }

                // ---- the backups
                Column {
                    width: parent.width
                    spacing: root.dvalue(8)

                    Label {
                        text: qsTr("BACKUPS")
                        color: theme.textGhost
                        font.pixelSize: root.scaled(10)
                        font.letterSpacing: 1.2
                        font.bold: true
                    }

                    Row {
                        width: parent.width
                        spacing: root.dvalue(12)

                        Label {
                            width: parent.width - 240
                            text: journal.backup_path
                            color: theme.text
                            font.pixelSize: root.scaled(13)
                            elide: Text.ElideMiddle
                        }

                        QuietButton {
                            objectName: "openBackupFolder"
                            text: qsTr("Open folder")
                            onClicked: Qt.openUrlExternally(journal.backup_folder)
                        }

                        QuietButton {
                            objectName: "backupNow"
                            text: qsTr("Back up now")
                            onClicked: journal.back_up_now()
                        }
                    }

                    Label {
                        visible: backupList.count === 0
                        text: qsTr("No backups yet — one is written each time the notes are opened.")
                        color: theme.textFaint
                        font.pixelSize: root.scaled(12)
                    }

                    Repeater {
                        id: backupList
                        model: JSON.parse(journal.backups === "" ? "[]" : journal.backups)

                        Row {
                            width: settingsColumn.width
                            spacing: root.dvalue(12)

                            Label {
                                text: root.backupLabel(modelData.name)
                                color: theme.textMuted
                                font.pixelSize: root.scaled(12)
                            }

                            Label {
                                text: root.backupKindLabel(modelData.kind)
                                color: theme.textGhost
                                font.pixelSize: root.scaled(11)
                            }

                            Label {
                                text: root.sizeText(modelData.bytes)
                                color: theme.textGhost
                                font.pixelSize: root.scaled(12)
                            }

                            QuietButton {
                                objectName: "restoreBackup"
                                text: qsTr("Restore")
                                onClicked: {
                                    root.pendingRestore = modelData.path
                                    root.pendingRestoreName = modelData.name
                                    confirmRestore.open()
                                }
                            }
                        }
                    }
                }

                Rectangle { width: parent.width; height: 1; color: theme.rule }

                // ---- moving the notes in and out
                Column {
                    width: parent.width
                    spacing: root.dvalue(10)

                    Label {
                        text: qsTr("MOVE NOTES")
                        color: theme.textGhost
                        font.pixelSize: root.scaled(10)
                        font.letterSpacing: 1.2
                        font.bold: true
                    }

                    Label {
                        width: parent.width
                        text: qsTr("Export writes every page and day as Markdown, in the folders Logseq reads, and each board as boards/<name>.excalidraw. Block cards are local references: imported into a different graph they show Missing block, while shapes, arrows, and text travel in the document. Import reads such a folder back in.")
                        color: theme.textFaint
                        font.pixelSize: root.scaled(12)
                        wrapMode: Text.WordWrap
                    }

                    Row {
                        spacing: root.dvalue(12)

                        QuietButton {
                            objectName: "exportButton"
                            text: qsTr("Export to a folder…")
                            onClicked: exportFolder.open()
                        }

                        QuietButton {
                            objectName: "importButton"
                            text: qsTr("Import from a folder…")
                            onClicked: importFolder.open()
                        }
                    }

                    Label {
                        objectName: "settingsNote"
                        width: parent.width
                        visible: text !== ""
                        text: journal.note
                        color: journal.note.startsWith("could not") ? theme.dangerText : theme.textMuted
                        font.pixelSize: root.scaled(12)
                        wrapMode: Text.WordWrap
                    }
                }

                Rectangle { width: parent.width; height: 1; color: theme.rule }

                // ---- about
                Column {
                    width: parent.width
                    spacing: root.dvalue(6)

                    Label {
                        text: qsTr("ABOUT")
                        color: theme.textGhost
                        font.pixelSize: root.scaled(10)
                        font.letterSpacing: 1.2
                        font.bold: true
                    }

                    Label {
                        objectName: "aboutVersion"
                        text: qsTr("LogNotes %1").arg(journal.version)
                        color: theme.text
                        font.pixelSize: root.scaled(15)
                        font.bold: true
                    }

                    Label {
                        width: parent.width
                        text: qsTr("A journal-first outliner on a local database. MIT licensed.")
                        color: theme.textMuted
                        font.pixelSize: root.scaled(12)
                        wrapMode: Text.WordWrap
                    }

                    Label {
                        text: qsTr("Platform: %1").arg(Qt.platform.os)
                        color: theme.textFaint
                        font.pixelSize: root.scaled(12)
                    }
                }
            }

            // ---- the theme editor: a sub-view of Settings, not a dialog --------------------
            Column {
                id: themeEditor
                visible: root.themeEditorOpen
                width: parent.width
                spacing: root.dvalue(14)

                Row {
                    spacing: root.dvalue(12)

                    QuietButton {
                        objectName: "themeEditorBack"
                        text: qsTr("Back to Settings")
                        onClicked: root.requestCloseThemeEditor()
                    }
                }

                Label {
                    text: root.themeEditorIsNew ? qsTr("New theme") : qsTr("Edit theme")
                    color: theme.text
                    font.pixelSize: root.scaled(22)
                    font.bold: true
                }

                Label {
                    width: parent.width
                    text: qsTr("A duplicate of a base theme. Colours you do not change inherit from it.")
                    color: theme.textFaint
                    font.pixelSize: root.scaled(12)
                    wrapMode: Text.WordWrap
                }

                Column {
                    width: parent.width
                    spacing: root.dvalue(6)

                    Label {
                        text: qsTr("Name")
                        color: theme.textMuted
                        font.pixelSize: root.scaled(12)
                    }

                    QuietField {
                        id: themeNameField
                        objectName: "themeNameField"
                        width: parent.width
                        placeholderText: qsTr("Theme name")
                    }
                }

                Column {
                    width: parent.width
                    spacing: root.dvalue(6)

                    Label {
                        text: qsTr("Based on")
                        color: theme.textMuted
                        font.pixelSize: root.scaled(12)
                    }

                    Row {
                        spacing: root.dvalue(8)

                        QuietButton {
                            objectName: "themeBaseLight"
                            text: qsTr("Light")
                            variant: root.themeEditorBase === "light" ? "active" : "default"
                            onClicked: {
                                root.themeEditorBase = "light"
                                root.refreshTokenRows()
                            }
                        }

                        QuietButton {
                            objectName: "themeBaseDark"
                            text: qsTr("Dark")
                            variant: root.themeEditorBase === "dark" ? "active" : "default"
                            onClicked: {
                                root.themeEditorBase = "dark"
                                root.refreshTokenRows()
                            }
                        }
                    }
                }

                Column {
                    width: parent.width
                    spacing: root.dvalue(6)

                    Label {
                        text: qsTr("Density")
                        color: theme.textMuted
                        font.pixelSize: root.scaled(12)
                    }

                    Row {
                        spacing: root.dvalue(8)

                        QuietButton {
                            objectName: "themeDensityCompact"
                            text: qsTr("Compact")
                            variant: root.themeEditorDensity === "compact" ? "active" : "default"
                            onClicked: root.themeEditorDensity = "compact"
                        }

                        QuietButton {
                            objectName: "themeDensityComfortable"
                            text: qsTr("Comfortable")
                            variant: root.themeEditorDensity === "comfortable" ? "active" : "default"
                            onClicked: root.themeEditorDensity = "comfortable"
                        }

                        QuietButton {
                            objectName: "themeDensitySpacious"
                            text: qsTr("Spacious")
                            variant: root.themeEditorDensity === "spacious" ? "active" : "default"
                            onClicked: root.themeEditorDensity = "spacious"
                        }
                    }
                }

                Row {
                    width: parent.width
                    spacing: root.dvalue(12)

                    Label {
                        objectName: "themeEditorFontLabel"
                        width: parent.width - themeFontChangeButton.width
                               - (themeFontInheritButton.visible ? themeFontInheritButton.width + root.dvalue(12) : 0)
                        text: root.themeFontLabel()
                        color: theme.text
                        font.pixelSize: root.scaled(13)
                        elide: Text.ElideRight
                    }

                    QuietButton {
                        id: themeFontChangeButton
                        objectName: "themeFontChange"
                        text: qsTr("Change…")
                        onClicked: {
                            root.fontPickForTheme = true
                            fontDialog.open()
                        }
                    }

                    QuietButton {
                        id: themeFontInheritButton
                        objectName: "themeFontInherit"
                        visible: root.themeEditorFont !== null
                        text: qsTr("Inherit")
                        onClicked: root.themeEditorFont = null
                    }
                }

                Repeater {
                    model: root.themeTokenGroups

                    Column {
                        width: parent.width
                        spacing: root.dvalue(6)

                        Label {
                            text: modelData.group
                            color: theme.textGhost
                            font.pixelSize: root.scaled(10)
                            font.letterSpacing: 1.2
                            font.bold: true
                        }

                        Repeater {
                            model: root.editorRowsFor(modelData.group)

                            Row {
                                width: parent.width
                                spacing: root.dvalue(8)

                                Rectangle {
                                    objectName: "themeTokenSwatch"
                                    width: root.dvalue(26)
                                    height: root.dvalue(26)
                                    radius: root.dvalue(6)
                                    color: modelData.value
                                    border.color: theme.border

                                    MouseArea {
                                        anchors.fill: parent
                                        cursorShape: Qt.PointingHandCursor
                                        onClicked: {
                                            themeColorDialog.tokenKey = modelData.key
                                            themeColorDialog.color = modelData.value
                                            themeColorDialog.open()
                                        }
                                    }
                                }

                                Label {
                                    width: root.dvalue(150)
                                    anchors.verticalCenter: parent.verticalCenter
                                    text: modelData.label
                                    color: theme.text
                                    font.pixelSize: root.scaled(13)
                                    elide: Text.ElideRight
                                }

                                QuietField {
                                    objectName: "themeTokenHex"
                                    width: root.dvalue(110)
                                    text: modelData.value
                                    font.pixelSize: root.scaled(13)
                                    onEditingFinished: root.commitTokenHex(modelData.key, text)
                                    onAccepted: root.commitTokenHex(modelData.key, text)
                                }

                                Label {
                                    objectName: "themeTokenInherited"
                                    visible: !modelData.overridden
                                    anchors.verticalCenter: parent.verticalCenter
                                    text: qsTr("inherited")
                                    color: theme.textFaint
                                    font.pixelSize: root.scaled(11)
                                }

                                QuietButton {
                                    objectName: "themeTokenReset"
                                    visible: modelData.overridden
                                    text: qsTr("Reset")
                                    onClicked: root.resetToken(modelData.key)
                                }
                            }
                        }
                    }
                }

                Label {
                    width: parent.width
                    visible: root.themeEditorError !== ""
                    text: root.themeEditorError
                    color: theme.dangerText
                    font.pixelSize: root.scaled(12)
                    wrapMode: Text.WordWrap
                }

                Rectangle {
                    objectName: "themePreview"
                    width: parent.width
                    height: themePreviewColumn.implicitHeight + root.dvalue(28)
                    color: root.draftToken("page")
                    border.color: root.draftToken("border")
                    radius: root.dvalue(8)
                    clip: true

                    Column {
                        id: themePreviewColumn
                        x: root.dvalue(14)
                        y: root.dvalue(14)
                        width: parent.width - root.dvalue(28)
                        spacing: root.dvalue(8)

                        Label {
                            objectName: "themePreviewHeading"
                            width: parent.width
                            text: qsTr("A heading to read by")
                            color: root.draftToken("text")
                            font.family: (root.themeEditorFont ? root.themeEditorFont : root.noteFont)
                            font.pixelSize: root.scaledFor(22, root.editorDensityFactor())
                            font.bold: true
                            elide: Text.ElideRight
                        }

                        Label {
                            objectName: "themePreviewBody"
                            width: parent.width
                            text: root.previewBodyHtml()
                            textFormat: Text.RichText
                            color: root.draftToken("text")
                            font.family: (root.themeEditorFont ? root.themeEditorFont : root.noteFont)
                            font.pixelSize: root.scaledFor(16, root.editorDensityFactor())
                            wrapMode: Text.WordWrap
                        }

                        Row {
                            spacing: root.dvalue(8)

                            Rectangle {
                                width: todoChip.implicitWidth + root.dvalue(12)
                                height: root.dvalue(20)
                                radius: root.dvalue(4)
                                color: root.draftToken("warningBg")

                                Label {
                                    id: todoChip
                                    anchors.centerIn: parent
                                    text: qsTr("TODO")
                                    color: root.draftToken("warning")
                                    font.pixelSize: root.scaledFor(10, root.editorDensityFactor())
                                    font.bold: true
                                }
                            }

                            Rectangle {
                                width: doingChip.implicitWidth + root.dvalue(12)
                                height: root.dvalue(20)
                                radius: root.dvalue(4)
                                color: root.draftToken("accentBg")

                                Label {
                                    id: doingChip
                                    anchors.centerIn: parent
                                    text: qsTr("DOING")
                                    color: root.draftToken("accent")
                                    font.pixelSize: root.scaledFor(10, root.editorDensityFactor())
                                    font.bold: true
                                }
                            }

                            Rectangle {
                                width: doneChip.implicitWidth + root.dvalue(12)
                                height: root.dvalue(20)
                                radius: root.dvalue(4)
                                color: root.draftToken("successBg")

                                Label {
                                    id: doneChip
                                    anchors.centerIn: parent
                                    text: qsTr("DONE")
                                    color: root.draftToken("success")
                                    font.pixelSize: root.scaledFor(10, root.editorDensityFactor())
                                    font.bold: true
                                }
                            }
                        }

                        Rectangle {
                            width: parent.width
                            height: codePreview.implicitHeight + root.dvalue(16)
                            color: root.draftToken("panel")
                            radius: root.dvalue(6)

                            Label {
                                id: codePreview
                                x: root.dvalue(10)
                                y: root.dvalue(8)
                                width: parent.width - root.dvalue(20)
                                text: root.previewCodeHtml()
                                textFormat: Text.RichText
                                color: root.draftToken("text")
                                font.pixelSize: root.scaledFor(14, root.editorDensityFactor())
                            }
                        }
                    }
                }

                Label {
                    objectName: "themeContrastWarning"
                    width: parent.width
                    visible: root.editorContrast().warnings.length > 0
                    text: root.editorContrast().warnings.join("\n")
                    color: theme.warning
                    font.pixelSize: root.scaled(12)
                    wrapMode: Text.WordWrap
                }

                Label {
                    objectName: "themeContrastBlocked"
                    width: parent.width
                    visible: root.editorContrast().blocked
                    text: qsTr("Text is too weak on the page or the panel to save (contrast below 2.0).")
                    color: theme.dangerText
                    font.pixelSize: root.scaled(12)
                    wrapMode: Text.WordWrap
                }

                Row {
                    width: parent.width
                    spacing: root.dvalue(8)

                    QuietButton {
                        objectName: "themeEditorCancel"
                        text: qsTr("Cancel")
                        onClicked: root.requestCloseThemeEditor()
                    }

                    QuietButton {
                        objectName: "themeEditorDelete"
                        visible: !root.themeEditorIsNew
                        text: qsTr("Delete theme")
                        variant: "danger"
                        onClicked: {
                            journal.delete_custom_theme(root.themeEditorId)
                            root.closeThemeEditor()
                        }
                    }

                    QuietButton {
                        objectName: "themeEditorSave"
                        text: qsTr("Save theme")
                        variant: "primary"
                        enabled: !root.editorContrast().blocked && themeNameField.text.trim() !== ""
                        onClicked: root.saveThemeEditor()
                    }
                }
            }
        }
    }

    ThemedDialog {
        id: themeDiscardDialog
        objectName: "themeDiscardDialog"
        width: 408
        title: qsTr("Discard changes?")

        contentItem: Column {
            width: 380
            spacing: root.dvalue(12)

            Label {
                width: parent.width
                text: qsTr("This theme has unsaved changes. Discard them and go back?")
                color: theme.text
                font.pixelSize: root.scaled(13)
                wrapMode: Text.WordWrap
            }

            Item {
                width: parent.width
                height: root.dvalue(32)

                Row {
                    anchors.right: parent.right
                    spacing: root.dvalue(8)

                    QuietButton {
                        objectName: "themeDiscardCancel"
                        text: qsTr("Keep editing")
                        onClicked: themeDiscardDialog.close()
                    }

                    QuietButton {
                        objectName: "themeDiscardConfirm"
                        text: qsTr("Discard")
                        variant: "danger"
                        onClicked: {
                            themeDiscardDialog.close()
                            root.closeThemeEditor()
                        }
                    }
                }
            }
        }
    }

    ColorDialog {
        id: themeColorDialog
        property string tokenKey: ""
        onAccepted: root.setToken(tokenKey, root.colorToHex(color))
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

    ThemedDialog {
        id: importModeChooser
        objectName: "importModeChooser"
        width: 440
        title: qsTr("How should this folder be imported?")

        contentItem: Column {
            width: 412
            spacing: root.dvalue(12)

            Label {
                width: parent.width
                text: qsTr("Merge replaces the pages and days this folder names and leaves the rest alone. Replace all clears every block first, so pages the folder does not name become empty.")
                color: theme.text
                font.pixelSize: root.scaled(13)
                wrapMode: Text.WordWrap
            }

            Rectangle {
                width: parent.width
                height: 1
                color: theme.rule
            }

            Item {
                width: parent.width
                height: 32

                Row {
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: root.dvalue(8)

                    QuietButton {
                        objectName: "importCancel"
                        text: qsTr("Cancel")
                        onClicked: importModeChooser.close()
                    }

                    QuietButton {
                        objectName: "importReplaceAll"
                        text: qsTr("Replace all")
                        variant: "danger"
                        onClicked: {
                            importModeChooser.close()
                            journal.import_replace_all(root.pendingImport)
                        }
                    }

                    QuietButton {
                        objectName: "importMerge"
                        text: qsTr("Merge")
                        variant: "primary"
                        onClicked: {
                            importModeChooser.close()
                            journal.import_from(root.pendingImport)
                        }
                    }
                }
            }
        }
    }

    FileDialog {
        id: restoreBackupFile
        title: qsTr("Restore a backup…")
        currentFolder: journal.backup_folder
        nameFilters: [qsTr("LogNotes backups (*.db)"), qsTr("All files (*)")]
        onAccepted: {
            root.pendingRestore = root.localPath(selectedFile)
            const parts = selectedFile.toString().split("/")
            root.pendingRestoreName = parts[parts.length - 1]
            confirmRestore.open()
        }
    }

    ListModel {
        id: fontModel
    }

    ThemedDialog {
        id: fontDialog
        objectName: "fontDialog"
        width: 560
        title: qsTr("Note font")
        property string selectedFamily: ""
        property string previewFamily: ""

        onOpened: {
            fontFilter.text = ""
            root.fillFonts()
            const current = root.fontIndex(root.fontPickForTheme
                                           ? (root.themeEditorFont || "")
                                           : journal.font_family)
            fontList.currentIndex = current >= 0 ? current : 0
            fontDialog.selectedFamily = fontList.currentIndex >= 0
                                        ? fontModel.get(fontList.currentIndex).name : ""
            fontDialog.previewFamily = fontDialog.selectedFamily
            fontFilter.forceActiveFocus()
        }

        contentItem: Column {
            width: 536
            spacing: root.dvalue(12)

            Label {
                width: parent.width
                text: qsTr("Used for the notes only. The rest of the window keeps the app font.")
                color: theme.textMuted
                font.pixelSize: root.scaled(12)
                wrapMode: Text.WordWrap
            }

            QuietField {
                id: fontFilter
                objectName: "fontFilter"
                width: parent.width
                placeholderText: qsTr("Search installed fonts…")
                onTextChanged: root.fillFonts()
                onAccepted: {
                    if (fontList.currentIndex >= 0) {
                        root.applyFont()
                    }
                }
                Keys.onDownPressed: {
                    if (fontList.count > 0) {
                        fontList.currentIndex = Math.min(fontList.currentIndex + 1,
                                                         fontList.count - 1)
                    }
                }
                Keys.onUpPressed: {
                    if (fontList.count > 0) {
                        fontList.currentIndex = Math.max(fontList.currentIndex - 1, 0)
                    }
                }
            }

            Rectangle {
                width: parent.width
                height: 104
                color: theme.panel
                border.color: theme.rule
                radius: root.dvalue(8)

                Column {
                    anchors.fill: parent
                    anchors.margins: 14
                    spacing: root.dvalue(6)

                    Label {
                        text: qsTr("PREVIEW")
                        color: theme.textGhost
                        font.pixelSize: root.scaled(10)
                        font.letterSpacing: 1.2
                        font.bold: true
                    }

                    Label {
                        objectName: "fontPreview"
                        width: parent.width
                        text: qsTr("The quick brown fox jumps over the lazy dog.")
                        color: theme.text
                        font.family: fontDialog.previewFamily
                        font.pixelSize: root.scaled(18)
                        elide: Text.ElideRight
                    }

                    Label {
                        width: parent.width
                        text: fontDialog.selectedFamily === ""
                              ? qsTr("Default (%1)").arg(Qt.application.font.family)
                              : fontDialog.selectedFamily
                        color: theme.textFaint
                        font.pixelSize: root.scaled(11)
                        elide: Text.ElideRight
                    }
                }
            }

            Rectangle {
                width: parent.width
                height: Math.min(300, Math.max(120, root.height - 340))
                color: theme.page
                border.color: theme.rule
                radius: root.dvalue(8)
                clip: true

                ListView {
                    id: fontList
                    objectName: "fontList"
                    anchors.fill: parent
                    anchors.margins: 4
                    clip: true
                    model: fontModel
                    ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                    onCurrentIndexChanged: {
                        if (currentIndex >= 0 && fontModel.count > 0) {
                            fontDialog.selectedFamily = fontModel.get(currentIndex).name
                            fontDialog.previewFamily = fontDialog.selectedFamily
                        }
                    }

                    delegate: Item {
                        width: fontList.width
                        height: model.detail === "" ? 34 : 42
                        property bool hovered: false

                        HoverHandler {
                            onHoveredChanged: parent.hovered = hovered
                        }

                        Rectangle {
                            anchors.fill: parent
                            color: fontDialog.selectedFamily === model.name || parent.hovered
                                   ? theme.hover : "transparent"
                            radius: root.dvalue(6)
                        }

                        Rectangle {
                            width: 2
                            height: parent.height - 12
                            anchors.left: parent.left
                            anchors.verticalCenter: parent.verticalCenter
                            radius: root.dvalue(1)
                            color: fontDialog.selectedFamily === model.name
                                   ? theme.accent : "transparent"
                        }

                        Column {
                            anchors.left: parent.left
                            anchors.leftMargin: 14
                            anchors.right: parent.right
                            anchors.rightMargin: 10
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: root.dvalue(1)

                            Label {
                                objectName: "fontFamilyItem"
                                width: parent.width
                                text: model.label
                                color: theme.text
                                font.pixelSize: root.scaled(13)
                                elide: Text.ElideRight
                            }

                            Label {
                                width: parent.width
                                visible: model.detail !== ""
                                text: model.detail
                                color: theme.textFaint
                                font.pixelSize: root.scaled(10)
                                elide: Text.ElideRight
                            }
                        }

                        MouseArea {
                            anchors.fill: parent
                            onClicked: fontList.currentIndex = index
                        }
                    }
                }

                Label {
                    anchors.centerIn: parent
                    visible: fontModel.count === 0
                    text: qsTr("No fonts match.")
                    color: theme.textFaint
                    font.pixelSize: root.scaled(12)
                }
            }

            Rectangle {
                width: parent.width
                height: 1
                color: theme.rule
            }

            Item {
                width: parent.width
                height: 32

                Label {
                    anchors.left: parent.left
                    anchors.verticalCenter: parent.verticalCenter
                    text: qsTr("Enter applies. Esc cancels.")
                    color: theme.textGhost
                    font.pixelSize: root.scaled(11)
                }

                Row {
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: root.dvalue(8)

                    QuietButton {
                        objectName: "cancelFont"
                        text: qsTr("Cancel")
                        onClicked: fontDialog.close()
                    }

                    QuietButton {
                        objectName: "applyFont"
                        text: qsTr("Apply")
                        variant: "primary"
                        enabled: fontList.currentIndex >= 0
                        onClicked: root.applyFont()
                    }
                }
            }
        }
    }

    ThemedDialog {
        id: renamePageDialog
        width: 408
        title: qsTr("Rename page")

        function submit() {
            close()
            journal.rename_page(renamePageField.text.trim())
        }

        onOpened: {
            renamePageField.text = root.pageActionName
            renamePageField.forceActiveFocus()
            renamePageField.selectAll()
        }

        contentItem: Column {
            width: 380
            spacing: root.dvalue(12)

            QuietField {
                id: renamePageField
                objectName: "renamePageField"
                width: parent.width
                selectByMouse: true
                onAccepted: renamePageDialog.submit()
                Keys.onEscapePressed: renamePageDialog.close()
            }

            Rectangle {
                width: parent.width
                height: 1
                color: theme.rule
            }

            Item {
                width: parent.width
                height: 32

                Label {
                    anchors.left: parent.left
                    anchors.verticalCenter: parent.verticalCenter
                    text: qsTr("Enter renames. Esc cancels.")
                    color: theme.textGhost
                    font.pixelSize: root.scaled(11)
                }

                Row {
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: root.dvalue(8)

                    QuietButton {
                        objectName: "cancelRenamePage"
                        text: qsTr("Cancel")
                        onClicked: renamePageDialog.close()
                    }

                    QuietButton {
                        objectName: "confirmRenamePage"
                        text: qsTr("Rename")
                        variant: "primary"
                        onClicked: renamePageDialog.submit()
                    }
                }
            }
        }
    }

    ThemedDialog {
        id: deletePageDialog
        objectName: "deletePageDialog"
        width: 428
        title: qsTr("Delete page?")

        contentItem: Column {
            width: 400
            spacing: root.dvalue(12)

            Label {
                width: parent.width
                text: journal.page_linked > 0
                      ? qsTr("This page still has %1 linked references. Remove them before deleting it.")
                        .arg(journal.page_linked)
                      : qsTr("Delete %1 and its blocks? This can be undone.")
                        .arg(root.pageActionName)
                color: theme.text
                font.pixelSize: root.scaled(13)
                wrapMode: Text.WordWrap
            }

            Rectangle {
                width: parent.width
                height: 1
                color: theme.rule
            }

            Item {
                width: parent.width
                height: 32

                Row {
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: root.dvalue(8)

                    QuietButton {
                        objectName: "cancelDeletePage"
                        text: qsTr("Cancel")
                        onClicked: deletePageDialog.close()
                    }

                    QuietButton {
                        objectName: "confirmDeletePage"
                        text: qsTr("Delete")
                        variant: "danger"
                        enabled: journal.page_linked === 0
                        onClicked: {
                            deletePageDialog.close()
                            journal.delete_page()
                        }
                    }
                }
            }
        }
    }

    ThemedDialog {
        id: confirmRestore
        objectName: "confirmRestore"
        width: 408
        title: qsTr("Restore this backup?")

        contentItem: Column {
            width: 380
            spacing: root.dvalue(12)

            Label {
                width: parent.width
                text: qsTr("The notes now open will be replaced by %1. The current database is kept in the backups folder first.")
                      .arg(root.pendingRestoreName)
                color: theme.text
                font.pixelSize: root.scaled(13)
                wrapMode: Text.WordWrap
            }

            Rectangle {
                width: parent.width
                height: 1
                color: theme.rule
            }

            Item {
                width: parent.width
                height: 32

                Row {
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: root.dvalue(8)

                    QuietButton {
                        objectName: "cancelRestore"
                        text: qsTr("Cancel")
                        onClicked: confirmRestore.close()
                    }

                    QuietButton {
                        objectName: "confirmRestore"
                        text: qsTr("Restore")
                        variant: "danger"
                        onClicked: {
                            confirmRestore.close()
                            journal.restore_backup(root.pendingRestore)
                        }
                    }
                }
            }
        }
    }

    ThemedDialog {
        id: confirmReplace
        objectName: "confirmReplace"
        width: 408
        title: qsTr("Replace notes in that folder?")

        contentItem: Column {
            width: 380
            spacing: root.dvalue(12)

            Label {
                width: parent.width
                text: qsTr("That folder already holds notes with the same kind of names. Exporting will replace them. Board cards are local references and may show Missing block when imported into a different graph; the drawing itself travels in boards/.")
                color: theme.text
                font.pixelSize: root.scaled(13)
                wrapMode: Text.WordWrap
            }

            Rectangle {
                width: parent.width
                height: 1
                color: theme.rule
            }

            Item {
                width: parent.width
                height: 32

                Row {
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: root.dvalue(8)

                    QuietButton {
                        objectName: "cancelExport"
                        text: qsTr("Cancel")
                        onClicked: confirmReplace.close()
                    }

                    QuietButton {
                        objectName: "confirmExport"
                        text: qsTr("Export anyway")
                        variant: "primary"
                        onClicked: {
                            confirmReplace.close()
                            journal.export_to(root.pendingExport)
                        }
                    }
                }
            }
        }
    }
}
