import QtQuick
import QtQuick.Controls
import QtQuick.Dialogs

// ---- the settings page ----------------------------------------------------------------
Rectangle {
    id: settingsPage
    property var host
    property var journal
    property Theme theme

    component QuietButton: QuietButtonBase {
        host: settingsPage.host
        theme: settingsPage.theme
    }
    component QuietField: QuietFieldBase {
        theme: settingsPage.theme
    }
    objectName: "settingsPage"
    color: theme.page
    visible: host.settingsOpen
    focus: host.settingsOpen

    Keys.onPressed: (event) => {
        if (event.key === Qt.Key_Escape) {
            if (themeEditorOpen) {
                requestCloseEditor()
            } else {
                host.closeSettings()
            }
            event.accepted = true
        }
    }

    function scrollToBottom() {
        settingsScroll.contentY = Math.max(0, settingsScroll.contentHeight
                                              - settingsScroll.height)
    }

    // Storage figures are read off the GUI thread. While a read is pending show an ellipsis, never
    // a temporary zero; an unreadable value is "unavailable", never 0 B.
    function storageSize(bytes) {
        if (journal.storage_loading) {
            return "\u2026"
        }
        if (bytes < 0) {
            return qsTr("unavailable")
        }
        return host.sizeText(bytes)
    }

    function imagesStorageText() {
        if (journal.storage_loading) {
            return "\u2026"
        }
        if (journal.image_count < 0 || journal.image_bytes < 0) {
            return qsTr("unavailable")
        }
        if (journal.image_count === 0) {
            return "0"
        }
        return journal.image_count + " \u00b7 " + host.sizeText(journal.image_bytes)
    }

    function backupsStorageText() {
        if (journal.storage_loading) {
            return "\u2026"
        }
        if (journal.backup_count < 0 || journal.backup_bytes < 0) {
            return qsTr("unavailable")
        }
        const copies = journal.backup_count === 1
                       ? qsTr("%1 copy").arg(journal.backup_count)
                       : qsTr("%1 copies").arg(journal.backup_count)
        return copies + " \u00b7 " + host.sizeText(journal.backup_bytes)
    }

    // ---- the theme editor (sub-view) ------------------------------------------------------
    property bool themeEditorOpen: false
    property bool themeEditorIsNew: true
    property string themeEditorId: ""
    property string themeEditorBase: "light"
    property string themeEditorDensity: "comfortable"
    property var themeEditorTokens: ({})
    property var themeTokenRows: []
    property string themeEditorSnapshot: ""
    property string themeEditorError: ""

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

function themeById(id) {
    for (let index = 0; index < host.themeList.length; index++) {
        if (host.themeList[index].id === id) return host.themeList[index]
    }
    return null
}

function builtinTokens(base) {
    const entry = themeById(base)
    return entry ? entry.tokens : {}
}

function validBuiltinBase(id) {
    const entry = id ? themeById(id) : null
    return entry && entry.builtin ? id : "light"
}

function draftTokens() {
    return Object.assign({}, builtinTokens(themeEditorBase), themeEditorTokens)
}

function draftToken(key) {
    return draftTokens()[key] || "transparent"
}

function editorDensityFactor() {
    if (themeEditorDensity === "compact") return 0.85
    if (themeEditorDensity === "spacious") return 1.15
    return 1
}

function refreshTokenRows() {
    const resolved = draftTokens()
    const rows = []
    for (let g = 0; g < themeTokenGroups.length; g++) {
        const group = themeTokenGroups[g]
        for (let i = 0; i < group.tokens.length; i++) {
            const key = group.tokens[i][0]
            rows.push({
                "group": group.group,
                "key": key,
                "label": group.tokens[i][1],
                "value": resolved[key] || "",
                "overridden": key in themeEditorTokens
            })
        }
    }
    themeTokenRows = rows
}

function editorRowsFor(group) {
    return themeTokenRows.filter(function (row) { return row.group === group })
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
    const normalized = normalizeHex(hex)
    if (normalized === "") {
        themeEditorError = qsTr("Enter a six-digit hex colour like #1a2b3c.")
        return
    }
    themeEditorError = ""
    const tokens = Object.assign({}, themeEditorTokens)
    if (normalized === builtinTokens(themeEditorBase)[key]) {
        delete tokens[key]
    } else {
        tokens[key] = normalized
    }
    themeEditorTokens = tokens
    refreshTokenRows()
}

function resetToken(key) {
    const tokens = Object.assign({}, themeEditorTokens)
    delete tokens[key]
    themeEditorTokens = tokens
    refreshTokenRows()
}

function commitTokenHex(key, text) {
    setToken(key, text)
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
    const first = relativeLuminance(a)
    const second = relativeLuminance(b)
    const hi = Math.max(first, second)
    const lo = Math.min(first, second)
    return (hi + 0.05) / (lo + 0.05)
}

// Live contrast: weak pairs warn; saving blocks only when the text itself falls below 2.0 on
// the page or the panel. The bridge re-checks the blocking rule on save.
function editorContrast() {
    const tokens = draftTokens()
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
        const ratio = contrastRatio(tokens[pairs[i][0]], tokens[pairs[i][1]])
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
    if (host.themeEditorFont === null) {
        return qsTr("Font: inherited from the legacy setting")
    }
    if (host.themeEditorFont === "") {
        return qsTr("Font: Default")
    }
    return host.fontInstalled(host.themeEditorFont)
           ? qsTr("Font: %1").arg(host.themeEditorFont)
           : qsTr("Font: %1 (not installed)").arg(host.themeEditorFont)
}

function previewBodyHtml() {
    const tokens = draftTokens()
    return qsTr("Body text with <a href=\"page:Preview\" style=\"color:%1\">a link</a> and "
                + "<span style=\"background-color:%2\">highlighted words</span>.")
           .arg(tokens.accent).arg(tokens.highlight)
}

function previewCodeHtml() {
    const tokens = draftTokens()
    return "<span style=\"color:" + tokens.codeKeyword + "\">fn</span> "
           + "<span style=\"color:" + tokens.codeString + "\">\"warm\"</span> "
           + "<span style=\"color:" + tokens.codeComment + "\">// a note</span> "
           + "<span style=\"color:" + tokens.codeNumber + "\">42</span>"
}

function draftSnapshot() {
    return JSON.stringify({
        "name": themeNameField ? themeNameField.text : "",
        "base": themeEditorBase,
        "density": themeEditorDensity,
        "font": host.themeEditorFont,
        "tokens": themeEditorTokens
    })
}

function editorDirty() {
    return themeEditorOpen && draftSnapshot() !== themeEditorSnapshot
}

function beginEditor() {
    settingsScroll.contentY = 0
    host.themePickerOpen = false
    themeEditorError = ""
    refreshTokenRows()
    themeEditorOpen = true
    themeEditorSnapshot = draftSnapshot()
    if (!host.settingsOpen) {
        host.openSettings()
    }
}

function openEditor(id) {
    const entry = themeById(id)
    if (!entry || entry.builtin) {
        return
    }
    themeEditorIsNew = false
    themeEditorId = entry.id
    themeEditorBase = validBuiltinBase(entry.base)
    themeEditorDensity = entry.density || "comfortable"
    host.themeEditorFont = entry.fontFamily === undefined ? null : entry.fontFamily
    themeEditorTokens = Object.assign({}, entry.overrides || {})
    themeNameField.text = entry.name
    beginEditor()
}

function openEditorNew() {
    themeEditorIsNew = true
    themeEditorId = "custom-" + Date.now().toString(36)
    // Propose the active built-in, or the active custom theme's base, as the new theme's base.
    // A built-in's base is itself, so one field covers both.
    themeEditorBase = validBuiltinBase(host.activeTheme.base || host.activeTheme.id)
    themeEditorDensity = "comfortable"
    host.themeEditorFont = null
    themeEditorTokens = {}
    themeNameField.text = qsTr("My theme")
    beginEditor()
}

function closeEditor() {
    themeEditorOpen = false
    host.fontPickForTheme = false
}

function requestCloseEditor() {
    if (editorDirty()) {
        themeDiscardDialog.open()
    } else {
        closeEditor()
    }
}

function saveEditor() {
    const name = themeNameField.text.trim()
    if (name === "") {
        return
    }
    const draft = {
        "id": themeEditorId,
        "name": name,
        "base": themeEditorBase,
        "tokens": themeEditorTokens,
        "fontFamily": host.themeEditorFont,
        "density": themeEditorDensity
    }
    journal.save_custom_theme(JSON.stringify(draft))
    journal.apply_theme(themeEditorId)
    closeEditor()
}



    Flickable {
        id: settingsScroll
        objectName: "settingsFlickable"
        anchors.fill: parent
        anchors.margins: 28
        contentHeight: themeEditorOpen ? themeEditor.height : settingsColumn.height
        clip: true
        boundsBehavior: Flickable.StopAtBounds

        Column {
            id: settingsColumn
            visible: !themeEditorOpen
            width: parent.width
            spacing: theme.dvalue(18)

            Label {
                text: qsTr("Settings")
                color: theme.text
                font.pixelSize: theme.scaled(22)
                font.bold: true
            }

            // ---- the note font
            Column {
                width: parent.width
                spacing: theme.dvalue(8)

                Label {
                    text: qsTr("APPEARANCE")
                    color: theme.textGhost
                    font.pixelSize: theme.scaled(10)
                    font.letterSpacing: 1.2
                    font.bold: true
                }

                Row {
                    width: parent.width
                    spacing: theme.dvalue(12)

                    Label {
                        objectName: "themeNameLabel"
                        width: parent.width - themeChangeButton.width
                               - newThemeSettingsButton.width - theme.dvalue(24)
                        text: qsTr("Theme: %1").arg(host.activeTheme.name || qsTr("Light"))
                        color: theme.text
                        font.pixelSize: theme.scaled(13)
                        elide: Text.ElideRight
                    }

                    QuietButton {
                        id: themeChangeButton
                        objectName: "chooseTheme"
                        text: qsTr("Change\u2026")
                        leftPadding: theme.dvalue(14)
                        rightPadding: theme.dvalue(14)
                        topPadding: theme.dvalue(7)
                        bottomPadding: theme.dvalue(7)
                        Accessible.name: qsTr("Change the theme")
                        onClicked: host.openThemePicker()
                    }

                    QuietButton {
                        id: newThemeSettingsButton
                        objectName: "newTheme"
                        text: qsTr("New theme")
                        leftPadding: theme.dvalue(14)
                        rightPadding: theme.dvalue(14)
                        topPadding: theme.dvalue(7)
                        bottomPadding: theme.dvalue(7)
                        Accessible.name: qsTr("New theme")
                        onClicked: host.openThemeEditorNew()
                    }
                }

                Label {
                    objectName: "themeDetailLabel"
                    width: parent.width
                    text: qsTr("%1 \u00b7 based on %2")
                          .arg(host.densityLabel(host.activeTheme.density || "comfortable"))
                          .arg(themeById(host.activeTheme.base)
                               ? themeById(host.activeTheme.base).name : qsTr("Light"))
                    color: theme.textFaint
                    font.pixelSize: theme.scaled(12)
                    elide: Text.ElideRight
                }

                Row {
                    width: parent.width
                    spacing: theme.dvalue(12)

                    Label {
                        objectName: "noteFontLabel"
                        width: parent.width - fontChangeButton.width - 12
                        text: journal.font_family === ""
                              ? qsTr("Note font: Default")
                              : (host.fontInstalled(journal.font_family)
                                 ? qsTr("Note font: %1").arg(journal.font_family)
                                 : qsTr("Note font: %1 (not installed)").arg(journal.font_family))
                        color: theme.text
                        font.pixelSize: theme.scaled(13)
                        elide: Text.ElideRight
                    }

                    QuietButton {
                        id: fontChangeButton
                        objectName: "chooseFont"
                        text: qsTr("Change…")
                        leftPadding: theme.dvalue(14)
                        rightPadding: theme.dvalue(14)
                        topPadding: theme.dvalue(7)
                        bottomPadding: theme.dvalue(7)
                        Accessible.name: qsTr("Change the note font")
                        onClicked: host.openFontDialog()
                    }
                }

                Row {
                    width: parent.width
                    spacing: theme.dvalue(8)

                    Label {
                        width: parent.width - 108
                        text: qsTr("Note text size")
                        color: theme.text
                        font.pixelSize: theme.scaled(13)
                        elide: Text.ElideRight
                    }

                    QuietButton {
                        id: noteSizeDown
                        objectName: "noteSizeDown"
                        width: 28
                        height: 28
                        leftPadding: theme.dvalue(0)
                        rightPadding: theme.dvalue(0)
                        text: "\u2212"
                        enabled: journal.note_size > 12
                        Accessible.name: qsTr("Smaller note text")
                        onClicked: journal.apply_note_size(journal.note_size - 1)
                    }

                    Label {
                        id: noteSizeValue
                        objectName: "noteSizeValue"
                        width: 28
                        text: journal.note_size
                        color: theme.text
                        font.pixelSize: theme.scaled(13)
                        horizontalAlignment: Text.AlignHCenter
                        anchors.verticalCenter: noteSizeDown.verticalCenter
                        Accessible.name: qsTr("Note text size: %1").arg(journal.note_size)
                    }

                    QuietButton {
                        id: noteSizeUp
                        objectName: "noteSizeUp"
                        width: 28
                        height: 28
                        leftPadding: theme.dvalue(0)
                        rightPadding: theme.dvalue(0)
                        text: "+"
                        enabled: journal.note_size < 24
                        Accessible.name: qsTr("Larger note text")
                        onClicked: journal.apply_note_size(journal.note_size + 1)
                    }
                }

                Label {
                    width: parent.width
                    text: qsTr("Applies to the note editor and rendered notes.")
                    color: theme.textFaint
                    font.pixelSize: theme.scaled(12)
                    wrapMode: Text.WordWrap
                }
            }

            Rectangle { width: parent.width; height: 1; color: theme.rule }

            // ---- where everything is
            Column {
                width: parent.width
                spacing: theme.dvalue(8)

                Label {
                    text: qsTr("DATA")
                    color: theme.textGhost
                    font.pixelSize: theme.scaled(10)
                    font.letterSpacing: 1.2
                    font.bold: true
                }

                Row {
                    width: parent.width
                    spacing: theme.dvalue(12)

                    Label {
                        width: parent.width - 140
                        text: journal.data_path
                        color: theme.text
                        font.pixelSize: theme.scaled(13)
                        elide: Text.ElideMiddle
                    }

                    QuietButton {
                        objectName: "openDataFolder"
                        text: qsTr("Open folder")
                        onClicked: Qt.openUrlExternally(journal.data_folder)
                    }
                }

                Item {
                    width: parent.width
                    height: imagesUsageLabel.implicitHeight

                    Label {
                        id: imagesUsageLabel
                        objectName: "imagesUsageLabel"
                        anchors.left: parent.left
                        text: qsTr("Images")
                        color: theme.textMuted
                        font.pixelSize: theme.scaled(12)
                    }

                    Label {
                        objectName: "imagesUsage"
                        anchors.right: parent.right
                        text: settingsPage.imagesStorageText()
                        color: theme.textMuted
                        font.pixelSize: theme.scaled(12)
                        horizontalAlignment: Text.AlignRight
                    }
                }

                Item {
                    width: parent.width
                    height: cacheUsageLabel.implicitHeight

                    Label {
                        id: cacheUsageLabel
                        objectName: "cacheUsageLabel"
                        anchors.left: parent.left
                        text: qsTr("Cache")
                        color: theme.textMuted
                        font.pixelSize: theme.scaled(12)
                    }

                    Label {
                        objectName: "cacheUsage"
                        anchors.right: parent.right
                        text: settingsPage.storageSize(journal.cache_bytes)
                        color: theme.textMuted
                        font.pixelSize: theme.scaled(12)
                        horizontalAlignment: Text.AlignRight
                    }
                }

                Label {
                    objectName: "cacheHint"
                    width: parent.width
                    text: qsTr("Copies of images for preview; rebuilt when needed.")
                    color: theme.textFaint
                    font.pixelSize: theme.scaled(12)
                    wrapMode: Text.WordWrap
                }
            }

            Rectangle { width: parent.width; height: 1; color: theme.rule }

            // ---- remote work
            Column {
                width: parent.width
                spacing: theme.dvalue(8)

                Label {
                    text: qsTr("REMOTE WORK")
                    color: theme.textGhost
                    font.pixelSize: theme.scaled(10)
                    font.letterSpacing: 1.2
                    font.bold: true
                }

                Label {
                    objectName: "remoteSettingsCurrent"
                    width: parent.width
                    text: {
                        const current = host.remoteValue(journal.remote_current)
                        if (!current) {
                            return ""
                        }
                        const share = current.percent ? current.percent + "%"
                                                      : qsTr("no written days")
                        return current.label + " \u00b7 " + share + " \u00b7 "
                               + qsTr("%1 remote, %2 office of %3 written days")
                                 .arg(current.remote).arg(current.office)
                                 .arg(current.written)
                    }
                    color: theme.textMuted
                    font.pixelSize: theme.scaled(12)
                    wrapMode: Text.WordWrap
                }

                QuietButton {
                    id: remoteStatsButtonItem
                    objectName: "remoteStatsButton"
                    text: qsTr("Remote work statistics")
                    Accessible.name: qsTr("Remote work statistics")
                    onClicked: host.openRemoteStats(remoteStatsButtonItem)
                }
            }

            Rectangle { width: parent.width; height: 1; color: theme.rule }

            // ---- the backups
            Column {
                width: parent.width
                spacing: theme.dvalue(8)

                property var checkWarning: journal.backup_warning === ""
                                           ? null : JSON.parse(journal.backup_warning)

                Label {
                    text: qsTr("BACKUPS")
                    color: theme.textGhost
                    font.pixelSize: theme.scaled(10)
                    font.letterSpacing: 1.2
                    font.bold: true
                }

                Label {
                    objectName: "backupRetentionHint"
                    width: parent.width
                    text: qsTr("Keeps 7 daily copies and 1 weekly copy for each of the last 3 weeks (30 days), 7 manual copies, and 3 of each safety copy. Above 4 GB, only daily and weekly copies are removed, oldest first; manual and safety copies are kept.")
                    color: theme.textFaint
                    font.pixelSize: theme.scaled(12)
                    wrapMode: Text.WordWrap
                }

                Rectangle {
                    id: backupWarningBlock
                    objectName: "backupWarning"
                    visible: parent.checkWarning !== null
                    width: parent.width
                    color: theme.dangerBg
                    border.color: theme.danger
                    border.width: 1
                    radius: theme.dvalue(6)
                    height: warningColumn.height + theme.dvalue(24)

                    Column {
                        id: warningColumn
                        x: theme.dvalue(12)
                        y: theme.dvalue(12)
                        width: parent.width - theme.dvalue(24)
                        spacing: theme.dvalue(8)

                        Row {
                            spacing: theme.dvalue(8)

                            Label {
                                objectName: "backupWarningIcon"
                                text: "⚠"
                                color: theme.dangerText
                                font.pixelSize: theme.scaled(14)
                                font.bold: true
                            }

                            Label {
                                objectName: "backupWarningTitle"
                                text: qsTr("A backup copy failed its check")
                                color: theme.dangerText
                                font.pixelSize: theme.scaled(13)
                                font.bold: true
                            }
                        }

                        Label {
                            objectName: "backupWarningBody"
                            width: parent.width
                            text: {
                                const warning = backupWarningBlock.parent.checkWarning
                                if (!warning) return ""
                                const good = warning.lastGood
                                return qsTr("The copy from %1 (%2) did not pass its check, so LogNotes has stopped deleting older backups. Your notes keep working as before.%3")
                                       .arg(host.backupLabel(warning.failed))
                                       .arg(host.backupKindLabel(warning.failedKind))
                                       .arg(good ? " " + qsTr("The newest copy that passed is from %1.").arg(host.backupLabel(good)) : "")
                            }
                            color: theme.text
                            font.pixelSize: theme.scaled(12)
                            wrapMode: Text.WordWrap
                        }

                        Label {
                            objectName: "backupWarningCeiling"
                            visible: backupWarningBlock.parent.checkWarning !== null
                                     && backupWarningBlock.parent.checkWarning.ceilingExceeded
                            width: parent.width
                            text: qsTr("Older backups are kept until a new copy passes its check.")
                            color: theme.dangerText
                            font.pixelSize: theme.scaled(12)
                            wrapMode: Text.WordWrap
                        }

                        Row {
                            spacing: theme.dvalue(8)

                            QuietButton {
                                objectName: "backupWarningBackUp"
                                text: qsTr("Back up now")
                                variant: "primary"
                                onClicked: journal.back_up_now()
                            }

                            QuietButton {
                                objectName: "backupWarningOpenFolder"
                                text: qsTr("Open folder")
                                onClicked: Qt.openUrlExternally(journal.backup_folder)
                            }
                        }
                    }
                }

                Row {
                    width: parent.width
                    spacing: theme.dvalue(12)

                    Label {
                        width: parent.width - 240
                        text: journal.backup_path
                        color: theme.text
                        font.pixelSize: theme.scaled(13)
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
                    objectName: "backupUsage"
                    visible: backupList.count > 0
                    width: parent.width
                    text: settingsPage.backupsStorageText()
                    color: theme.textMuted
                    font.pixelSize: theme.scaled(12)
                }

                Label {
                    visible: backupList.count === 0
                    text: qsTr("No backups yet — one is written each time the notes are opened.")
                    color: theme.textFaint
                    font.pixelSize: theme.scaled(12)
                }

                Repeater {
                    id: backupList
                    model: JSON.parse(journal.backups === "" ? "[]" : journal.backups)

                    Row {
                        width: settingsColumn.width
                        spacing: theme.dvalue(12)

                        Label {
                            text: host.backupLabel(modelData.name)
                            color: theme.textMuted
                            font.pixelSize: theme.scaled(12)
                        }

                        Label {
                            text: host.backupKindLabel(modelData.kind)
                            color: theme.textGhost
                            font.pixelSize: theme.scaled(11)
                        }

                        Label {
                            objectName: "backupFailedCheck"
                            visible: modelData.failedCheck === true
                            text: qsTr("failed check")
                            color: theme.dangerText
                            font.pixelSize: theme.scaled(11)
                        }

                        Label {
                            text: host.sizeText(modelData.bytes)
                            color: theme.textGhost
                            font.pixelSize: theme.scaled(12)
                        }

                        QuietButton {
                            objectName: "restoreBackup"
                            enabled: modelData.failedCheck !== true
                            text: qsTr("Restore")
                            ToolTip.visible: hovered && !enabled
                            ToolTip.text: qsTr("This copy failed its check and cannot be restored.")
                            onClicked: {
                                host.askRestore(modelData.path, modelData.name)
                            }
                        }
                    }
                }
            }

            Rectangle { width: parent.width; height: 1; color: theme.rule }

            // ---- moving the notes in and out
            Column {
                width: parent.width
                spacing: theme.dvalue(10)

                Label {
                    text: qsTr("MOVE NOTES")
                    color: theme.textGhost
                    font.pixelSize: theme.scaled(10)
                    font.letterSpacing: 1.2
                    font.bold: true
                }

                Label {
                    width: parent.width
                    text: qsTr("Export writes every page and day as Markdown, in the folders Logseq reads, and each board as boards/<name>.excalidraw. Block cards are local references: imported into a different graph they show Missing block, while shapes, arrows, and text travel in the document. Import reads such a folder back in.")
                    color: theme.textFaint
                    font.pixelSize: theme.scaled(12)
                    wrapMode: Text.WordWrap
                }

                Row {
                    spacing: theme.dvalue(12)

                    QuietButton {
                        objectName: "exportButton"
                        text: qsTr("Export to a folder…")
                        onClicked: host.chooseExportFolder()
                    }

                    QuietButton {
                        objectName: "importButton"
                        text: qsTr("Import from a folder…")
                        onClicked: host.chooseImportFolder()
                    }
                }

                Label {
                    objectName: "settingsNote"
                    width: parent.width
                    visible: text !== ""
                    text: journal.note
                    color: journal.note.startsWith("could not") ? theme.dangerText : theme.textMuted
                    font.pixelSize: theme.scaled(12)
                    wrapMode: Text.WordWrap
                }
            }

            Rectangle { width: parent.width; height: 1; color: theme.rule }

            // ---- about
            Column {
                width: parent.width
                spacing: theme.dvalue(6)

                Label {
                    text: qsTr("ABOUT")
                    color: theme.textGhost
                    font.pixelSize: theme.scaled(10)
                    font.letterSpacing: 1.2
                    font.bold: true
                }

                Label {
                    objectName: "aboutVersion"
                    text: qsTr("LogNotes %1").arg(journal.version)
                    color: theme.text
                    font.pixelSize: theme.scaled(15)
                    font.bold: true
                }

                Label {
                    width: parent.width
                    text: qsTr("A journal-first outliner on a local database. MIT licensed.")
                    color: theme.textMuted
                    font.pixelSize: theme.scaled(12)
                    wrapMode: Text.WordWrap
                }

                Label {
                    text: qsTr("Platform: %1").arg(Qt.platform.os)
                    color: theme.textFaint
                    font.pixelSize: theme.scaled(12)
                }
            }
        }

        // ---- the theme editor: a sub-view of Settings, not a dialog --------------------
        Column {
            id: themeEditor
            visible: themeEditorOpen
            width: parent.width
            spacing: theme.dvalue(14)

            Row {
                spacing: theme.dvalue(12)

                QuietButton {
                    objectName: "themeEditorBack"
                    text: qsTr("Back to Settings")
                    onClicked: requestCloseEditor()
                }
            }

            Label {
                text: themeEditorIsNew ? qsTr("New theme") : qsTr("Edit theme")
                color: theme.text
                font.pixelSize: theme.scaled(22)
                font.bold: true
            }

            Label {
                width: parent.width
                text: qsTr("A duplicate of a base theme. Colours you do not change inherit from it.")
                color: theme.textFaint
                font.pixelSize: theme.scaled(12)
                wrapMode: Text.WordWrap
            }

            Column {
                width: parent.width
                spacing: theme.dvalue(6)

                Label {
                    text: qsTr("Name")
                    color: theme.textMuted
                    font.pixelSize: theme.scaled(12)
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
                spacing: theme.dvalue(6)

                Label {
                    text: qsTr("Based on")
                    color: theme.textMuted
                    font.pixelSize: theme.scaled(12)
                }

                Flow {
                    width: parent.width
                    spacing: theme.dvalue(8)

                    QuietButton {
                        objectName: "themeBaseLight"
                        text: qsTr("Light")
                        variant: themeEditorBase === "light" ? "active" : "default"
                        onClicked: {
                            themeEditorBase = "light"
                            refreshTokenRows()
                        }
                    }

                    QuietButton {
                        objectName: "themeBaseDark"
                        text: qsTr("Dark")
                        variant: themeEditorBase === "dark" ? "active" : "default"
                        onClicked: {
                            themeEditorBase = "dark"
                            refreshTokenRows()
                        }
                    }

                    QuietButton {
                        objectName: "themeBaseCatppuccin"
                        text: qsTr("Catppuccin")
                        variant: themeEditorBase === "catppuccin" ? "active" : "default"
                        onClicked: {
                            themeEditorBase = "catppuccin"
                            refreshTokenRows()
                        }
                    }

                    QuietButton {
                        objectName: "themeBaseForest"
                        text: qsTr("Forest")
                        variant: themeEditorBase === "forest" ? "active" : "default"
                        onClicked: {
                            themeEditorBase = "forest"
                            refreshTokenRows()
                        }
                    }

                    QuietButton {
                        objectName: "themeBaseLeonidaSunset"
                        text: qsTr("Leonida Sunset")
                        variant: themeEditorBase === "leonida-sunset" ? "active" : "default"
                        onClicked: {
                            themeEditorBase = "leonida-sunset"
                            refreshTokenRows()
                        }
                    }

                    QuietButton {
                        objectName: "themeBaseNord"
                        text: qsTr("Nord")
                        variant: themeEditorBase === "nord" ? "active" : "default"
                        onClicked: {
                            themeEditorBase = "nord"
                            refreshTokenRows()
                        }
                    }

                    QuietButton {
                        objectName: "themeBaseRosePine"
                        text: qsTr("Rose Pine")
                        variant: themeEditorBase === "rose-pine" ? "active" : "default"
                        onClicked: {
                            themeEditorBase = "rose-pine"
                            refreshTokenRows()
                        }
                    }

                    QuietButton {
                        objectName: "themeBaseSakura"
                        text: qsTr("Sakura")
                        variant: themeEditorBase === "sakura" ? "active" : "default"
                        onClicked: {
                            themeEditorBase = "sakura"
                            refreshTokenRows()
                        }
                    }

                    QuietButton {
                        objectName: "themeBaseSepia"
                        text: qsTr("Sepia")
                        variant: themeEditorBase === "sepia" ? "active" : "default"
                        onClicked: {
                            themeEditorBase = "sepia"
                            refreshTokenRows()
                        }
                    }

                    QuietButton {
                        objectName: "themeBaseTokyoNight"
                        text: qsTr("Tokyo Night")
                        variant: themeEditorBase === "tokyo-night" ? "active" : "default"
                        onClicked: {
                            themeEditorBase = "tokyo-night"
                            refreshTokenRows()
                        }
                    }
                }
            }

            Column {
                width: parent.width
                spacing: theme.dvalue(6)

                Label {
                    text: qsTr("Density")
                    color: theme.textMuted
                    font.pixelSize: theme.scaled(12)
                }

                Row {
                    spacing: theme.dvalue(8)

                    QuietButton {
                        objectName: "themeDensityCompact"
                        text: qsTr("Compact")
                        variant: themeEditorDensity === "compact" ? "active" : "default"
                        onClicked: themeEditorDensity = "compact"
                    }

                    QuietButton {
                        objectName: "themeDensityComfortable"
                        text: qsTr("Comfortable")
                        variant: themeEditorDensity === "comfortable" ? "active" : "default"
                        onClicked: themeEditorDensity = "comfortable"
                    }

                    QuietButton {
                        objectName: "themeDensitySpacious"
                        text: qsTr("Spacious")
                        variant: themeEditorDensity === "spacious" ? "active" : "default"
                        onClicked: themeEditorDensity = "spacious"
                    }
                }
            }

            Row {
                width: parent.width
                spacing: theme.dvalue(12)

                Label {
                    objectName: "themeEditorFontLabel"
                    width: parent.width - themeFontChangeButton.width
                           - (themeFontInheritButton.visible ? themeFontInheritButton.width + theme.dvalue(12) : 0)
                    text: themeFontLabel()
                    color: theme.text
                    font.pixelSize: theme.scaled(13)
                    elide: Text.ElideRight
                }

                QuietButton {
                    id: themeFontChangeButton
                    objectName: "themeFontChange"
                    text: qsTr("Change…")
                    onClicked: {
                        host.fontPickForTheme = true
                        // visible, not open(): see openFontDialog in main.qml.
                        host.fontDialogItem.visible = true
                    }
                }

                QuietButton {
                    id: themeFontInheritButton
                    objectName: "themeFontInherit"
                    visible: host.themeEditorFont !== null
                    text: qsTr("Inherit")
                    onClicked: host.themeEditorFont = null
                }
            }

            Repeater {
                model: themeTokenGroups

                Column {
                    width: parent.width
                    spacing: theme.dvalue(6)

                    Label {
                        text: modelData.group
                        color: theme.textGhost
                        font.pixelSize: theme.scaled(10)
                        font.letterSpacing: 1.2
                        font.bold: true
                    }

                    Repeater {
                        model: editorRowsFor(modelData.group)

                        Row {
                            width: parent.width
                            spacing: theme.dvalue(8)

                            Rectangle {
                                objectName: "themeTokenSwatch"
                                width: theme.dvalue(26)
                                height: theme.dvalue(26)
                                radius: theme.dvalue(6)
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
                                width: theme.dvalue(150)
                                anchors.verticalCenter: parent.verticalCenter
                                text: modelData.label
                                color: theme.text
                                font.pixelSize: theme.scaled(13)
                                elide: Text.ElideRight
                            }

                            QuietField {
                                objectName: "themeTokenHex"
                                width: theme.dvalue(110)
                                text: modelData.value
                                font.pixelSize: theme.scaled(13)
                                onEditingFinished: commitTokenHex(modelData.key, text)
                                onAccepted: commitTokenHex(modelData.key, text)
                            }

                            Label {
                                objectName: "themeTokenInherited"
                                visible: !modelData.overridden
                                anchors.verticalCenter: parent.verticalCenter
                                text: qsTr("inherited")
                                color: theme.textFaint
                                font.pixelSize: theme.scaled(11)
                            }

                            QuietButton {
                                objectName: "themeTokenReset"
                                visible: modelData.overridden
                                text: qsTr("Reset")
                                onClicked: resetToken(modelData.key)
                            }
                        }
                    }
                }
            }

            Label {
                width: parent.width
                visible: themeEditorError !== ""
                text: themeEditorError
                color: theme.dangerText
                font.pixelSize: theme.scaled(12)
                wrapMode: Text.WordWrap
            }

            Rectangle {
                objectName: "themePreview"
                width: parent.width
                height: themePreviewColumn.implicitHeight + theme.dvalue(28)
                color: draftToken("page")
                border.color: draftToken("border")
                radius: theme.dvalue(8)
                clip: true

                Column {
                    id: themePreviewColumn
                    x: theme.dvalue(14)
                    y: theme.dvalue(14)
                    width: parent.width - theme.dvalue(28)
                    spacing: theme.dvalue(8)

                    Label {
                        objectName: "themePreviewHeading"
                        width: parent.width
                        text: qsTr("A heading to read by")
                        color: draftToken("text")
                        font.family: (host.themeEditorFont ? host.themeEditorFont : host.noteFont)
                        font.pixelSize: theme.scaledFor(22, editorDensityFactor())
                        font.bold: true
                        elide: Text.ElideRight
                    }

                    Label {
                        objectName: "themePreviewBody"
                        width: parent.width
                        text: previewBodyHtml()
                        textFormat: Text.RichText
                        color: draftToken("text")
                        font.family: (host.themeEditorFont ? host.themeEditorFont : host.noteFont)
                        font.pixelSize: theme.scaledFor(16, editorDensityFactor())
                        wrapMode: Text.WordWrap
                    }

                    Row {
                        spacing: theme.dvalue(8)

                        Rectangle {
                            objectName: "themePreviewOpenTask"
                            width: theme.dvalue(14)
                            height: theme.dvalue(14)
                            radius: theme.dvalue(3)
                            color: "transparent"
                            border.color: draftToken("warning")
                            border.width: 1
                        }

                        Rectangle {
                            objectName: "themePreviewDoneTask"
                            width: theme.dvalue(14)
                            height: theme.dvalue(14)
                            radius: theme.dvalue(3)
                            color: draftToken("success")
                            border.color: draftToken("success")
                            border.width: 1

                            Label {
                                anchors.centerIn: parent
                                text: "\u2713"
                                color: draftToken("page")
                                font.pixelSize: theme.scaledFor(10, editorDensityFactor())
                                font.bold: true
                            }
                        }
                    }

                    Rectangle {
                        width: parent.width
                        height: codePreview.implicitHeight + theme.dvalue(16)
                        color: draftToken("panel")
                        radius: theme.dvalue(6)

                        Label {
                            id: codePreview
                            x: theme.dvalue(10)
                            y: theme.dvalue(8)
                            width: parent.width - theme.dvalue(20)
                            text: previewCodeHtml()
                            textFormat: Text.RichText
                            color: draftToken("text")
                            font.pixelSize: theme.scaledFor(14, editorDensityFactor())
                        }
                    }
                }
            }

            Label {
                objectName: "themeContrastWarning"
                width: parent.width
                visible: editorContrast().warnings.length > 0
                text: editorContrast().warnings.join("\n")
                color: theme.warning
                font.pixelSize: theme.scaled(12)
                wrapMode: Text.WordWrap
            }

            Label {
                objectName: "themeContrastBlocked"
                width: parent.width
                visible: editorContrast().blocked
                text: qsTr("Text is too weak on the page or the panel to save (contrast below 2.0).")
                color: theme.dangerText
                font.pixelSize: theme.scaled(12)
                wrapMode: Text.WordWrap
            }

            Row {
                width: parent.width
                spacing: theme.dvalue(8)

                QuietButton {
                    objectName: "themeEditorCancel"
                    text: qsTr("Cancel")
                    onClicked: requestCloseEditor()
                }

                QuietButton {
                    objectName: "themeEditorDelete"
                    visible: !themeEditorIsNew
                    text: qsTr("Delete theme")
                    variant: "danger"
                    onClicked: {
                        journal.delete_custom_theme(themeEditorId)
                        closeEditor()
                    }
                }

                QuietButton {
                    objectName: "themeEditorSave"
                    text: qsTr("Save theme")
                    variant: "primary"
                    enabled: !editorContrast().blocked && themeNameField.text.trim() !== ""
                    onClicked: saveEditor()
                }
            }
        }

    }

ThemedDialogBase {
    id: themeDiscardDialog
    objectName: "themeDiscardDialog"
    theme: settingsPage.theme
    width: 408
    title: qsTr("Discard changes?")

    contentItem: Column {
        width: 380
        spacing: theme.dvalue(12)

        Label {
            width: parent.width
            text: qsTr("This theme has unsaved changes. Discard them and go back?")
            color: theme.text
            font.pixelSize: theme.scaled(13)
            wrapMode: Text.WordWrap
        }

        Item {
            width: parent.width
            height: theme.dvalue(32)

            Row {
                anchors.right: parent.right
                spacing: theme.dvalue(8)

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
                        closeEditor()
                    }
                }
            }
        }
    }
}

ColorDialog {
    id: themeColorDialog
    property string tokenKey: ""
    onAccepted: setToken(tokenKey, colorToHex(color))
}
}
