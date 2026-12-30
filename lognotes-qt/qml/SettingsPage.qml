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
            if (aiPurgeDialog.opened) {
                cancelAiPurge()
            } else if (aiOpen) {
                closeAi()
            } else if (themeEditorOpen) {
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
    // ---- the AI sub-view ------------------------------------------------------------------
    property bool aiOpen: false
    property var aiExpanded: ({})
    property string aiStatusTarget: ""
    property string aiStatusMessage: ""
    property string aiPurgeKind: ""
    property string aiPurgeFeature: ""
    property string aiPurgeTitle: ""
    property string aiPurgeBody: ""
    property int aiPurgeCount: 0
    property string aiPurgeReturnFeature: ""
    property string aiFocusFeatureId: ""
    readonly property string aiTestState: host.aiState && host.aiState.test
                                         ? (host.aiState.test.state || "idle") : "idle"
    readonly property string aiTestMessage: host.aiState && host.aiState.test
                                            ? (host.aiState.test.message || "") : ""

    onAiTestStateChanged: {
        if ((aiTestState === "ok" || aiTestState === "failed") && aiTestMessage !== "") {
            Accessible.announce(aiTestMessage)
        }
    }

    function aiFeatureById(id) {
        const list = host.aiState && host.aiState.features ? host.aiState.features : []
        for (let i = 0; i < list.length; i++) {
            if (list[i].id === id) return list[i]
        }
        return null
    }

    function aiExpandedFor(id) {
        return aiExpanded[id] === true
    }

    function toggleAiExpanded(id) {
        const next = Object.assign({}, aiExpanded)
        next[id] = !next[id]
        aiExpanded = next
    }

    function setAiSetting(key, value) {
        journal.set_ai_setting(key, value)
    }

    function setFeatureSetting(feature, key, value) {
        setAiSetting("ai.feature." + feature.id + "." + key, value)
    }

    function scheduleSpec(feature) {
        if (!feature || !feature.settings) return null
        for (let i = 0; i < feature.settings.length; i++) {
            if (feature.settings[i].type === "schedule") return feature.settings[i]
        }
        return null
    }

    function scheduleValue(feature, part) {
        const spec = scheduleSpec(feature)
        return spec && spec.value && spec.value[part] !== undefined
               ? spec.value[part] : ""
    }

    function setScheduleValue(feature, part, value) {
        setAiSetting("ai.feature." + feature.id + ".schedule." + part, value)
    }

    function openAi() {
        settingsScroll.contentY = 0
        host.themePickerOpen = false
        themeEditorOpen = false
        aiOpen = true
        aiStatusTarget = ""
        aiStatusMessage = ""
        aiExpanded = ({})
        aiFocusFeatureId = ""
        journal.clear_ai_test()
        const features = host.aiState && host.aiState.features ? host.aiState.features : []
        for (let i = 0; i < features.length; i++) {
            if (features[i].id === "project_digest"
                    && (features[i].reconciliation_removed || 0) > 0) {
                const count = features[i].reconciliation_removed
                Accessible.announce(count === 1
                    ? qsTr("1 opted-in project no longer exists and was removed")
                    : qsTr("%1 opted-in projects no longer exist and were removed").arg(count))
            }
        }
        aiBackFocusTimer.restart()
    }

    function closeAi() {
        aiOpen = false
        aiStatusTarget = ""
        aiStatusMessage = ""
        aiBackFocusTimer.stop()
        aiEntryFocusTimer.restart()
    }

    function aiProviderStatusText() {
        if (!host.aiState || !host.aiState.provider) return qsTr("No provider configured.")
        if (!host.aiState.enabled) return qsTr("Off — no AI features run and nothing is sent.")
        const provider = host.aiState.provider
        if (provider.status === "missing") return qsTr("No provider configured.")
        if (provider.status === "invalid") return qsTr("Provider file is not valid.")
        return provider.host + " · " + provider.model
    }

    function featureHistoryLine(feature) {
        return feature && feature.history && feature.history.line
               ? feature.history.line : qsTr("No runs yet.")
    }

    function featureScheduleSummary(feature) {
        return feature && feature.schedule && feature.schedule.summary
               ? feature.schedule.summary : qsTr("Runs only when you start it.")
    }

    function masterPurgeRelevant() {
        if (!host.aiState || !host.aiState.features) return false
        if ((host.aiState.pending_total || 0) <= 0) return false
        const features = host.aiState.features
        for (let i = 0; i < features.length; i++) {
            const feature = features[i]
            if (feature.badge_source !== "none" && feature.enabled === true
                    && (feature.pending_count || 0) > 0) {
                return true
            }
        }
        return false
    }

    function resultWord(count) {
        return count === 1 ? qsTr("result") : qsTr("results")
    }

    function masterPurgeCaption() {
        let text = qsTr("Off stops every feature and sends nothing anywhere. Turning it off deletes unreviewed results that are waiting.")
        const count = host.aiState ? (host.aiState.pending_total || 0) : 0
        if (count > 0) {
            text += " " + qsTr("%1 unreviewed %2 will be deleted.")
                          .arg(count).arg(resultWord(count))
        }
        return text
    }

    function featurePurgeCaption(feature) {
        if (!feature) return ""
        if (feature.badge_source === "none") {
            return qsTr("This feature keeps no results waiting; turning it off deletes nothing.")
        }
        const count = feature.pending_count || 0
        if (count > 0) {
            return qsTr("%1 unreviewed %2 will be deleted if you turn this off.")
                   .arg(count).arg(resultWord(count))
        }
        return qsTr("Turning this off deletes any unreviewed results from this feature.")
    }

    function requestMasterToggle() {
        if (!host.aiState || !host.aiState.enabled) {
            setAiSetting("ai.enabled", "true")
            return
        }
        if (masterPurgeRelevant()) {
            const count = host.aiState.pending_total || 0
            aiPurgeKind = "master"
            aiPurgeFeature = ""
            aiPurgeReturnFeature = ""
            aiPurgeCount = count
            aiPurgeTitle = qsTr("Turn off AI features?")
            aiPurgeBody = qsTr("%1 unreviewed %2 will be deleted. Your notes, accepted results and run history stay.")
                          .arg(count).arg(resultWord(count))
            aiPurgeDialog.open()
            return
        }
        setAiSetting("ai.enabled", "false")
    }

    function requestFeatureToggle(feature) {
        if (!feature) return
        if (!feature.enabled) {
            setFeatureSetting(feature, "enabled", "true")
            return
        }
        const count = feature.pending_count || 0
        if (feature.badge_source !== "none" && count > 0) {
            aiPurgeKind = "feature"
            aiPurgeFeature = feature.id
            aiPurgeReturnFeature = feature.id
            aiPurgeCount = count
            aiPurgeTitle = qsTr("Turn off %1?").arg(feature.title)
            aiPurgeBody = qsTr("%1 unreviewed %2 from %3 will be deleted. Your notes, accepted results and run history stay.")
                          .arg(count).arg(resultWord(count)).arg(feature.title)
            aiPurgeDialog.open()
            return
        }
        setFeatureSetting(feature, "enabled", "false")
    }

    function focusFeatureSwitch(featureId) {
        aiFocusFeatureId = featureId
        Qt.callLater(function () {
            if (settingsPage.aiFocusFeatureId === featureId) {
                settingsPage.aiFocusFeatureId = ""
            }
        })
    }

    function cancelAiPurge() {
        const returnFeature = aiPurgeReturnFeature
        aiPurgeReturnFeature = ""
        aiPurgeDialog.close()
        if (aiPurgeKind === "master") {
            aiFocusFeatureId = ""
            Qt.callLater(function () { aiMasterSwitch.forceActiveFocus() })
        } else if (returnFeature !== "") {
            focusFeatureSwitch(returnFeature)
        }
        aiPurgeKind = ""
    }

    function confirmAiPurge() {
        const kind = aiPurgeKind
        const featureId = aiPurgeFeature
        const count = aiPurgeCount
        aiPurgeReturnFeature = ""
        aiPurgeKind = ""
        aiPurgeDialog.close()
        if (kind === "master") {
            setAiSetting("ai.enabled", "false")
            aiStatusTarget = "master"
            aiFocusFeatureId = ""
            Qt.callLater(function () { aiMasterSwitch.forceActiveFocus() })
        } else {
            const feature = aiFeatureById(featureId)
            if (feature) {
                setFeatureSetting(feature, "enabled", "false")
            }
            aiStatusTarget = featureId
            focusFeatureSwitch(featureId)
        }
        aiStatusMessage = qsTr("Off. %1 unreviewed %2 deleted.")
                          .arg(count).arg(resultWord(count))
        Accessible.announce(aiStatusMessage)
    }

    function aiStatusFor(target) {
        return aiStatusTarget === target ? aiStatusMessage : ""
    }

    function storedScheduleTime(feature) {
        return scheduleValue(feature, "time") || "08:00"
    }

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
        contentHeight: themeEditorOpen ? themeEditor.height
                                        : (aiOpen ? aiColumn.height : settingsColumn.height)
        clip: true
        boundsBehavior: Flickable.StopAtBounds

        Column {
            id: settingsColumn
            visible: !themeEditorOpen && !aiOpen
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

            // ---- AI
            Column {
                width: parent.width
                spacing: theme.dvalue(8)

                Label {
                    text: qsTr("AI")
                    color: theme.textGhost
                    font.pixelSize: theme.scaled(10)
                    font.letterSpacing: 1.2
                    font.bold: true
                    Accessible.name: qsTr("AI")
                }

                Label {
                    objectName: "aiSettingsStatus"
                    width: parent.width
                    text: settingsPage.aiProviderStatusText()
                    color: theme.textMuted
                    font.pixelSize: theme.scaled(12)
                    wrapMode: Text.WordWrap
                }

                QuietButton {
                    id: aiFeaturesButton
                    objectName: "aiFeaturesButton"
                    text: qsTr("AI features")
                    Accessible.name: qsTr("AI features")
                    onClicked: settingsPage.openAi()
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

        // ---- the AI sub-view ------------------------------------------------------------
        Column {
            id: aiColumn
            visible: aiOpen
            width: parent.width
            spacing: theme.dvalue(18)

            Row {
                spacing: theme.dvalue(12)

                QuietButton {
                    id: aiBackButton
                    objectName: "aiBackButton"
                    text: qsTr("Back to Settings")
                    Accessible.name: qsTr("Back to Settings")
                    onClicked: settingsPage.closeAi()
                }
            }

            Label {
                text: qsTr("AI")
                color: theme.text
                font.pixelSize: theme.scaled(22)
                font.bold: true
                Accessible.name: qsTr("AI")
            }

            Label {
                width: parent.width
                text: qsTr("Optional features that use a model configured in lognotes-ai.json. Nothing is sent until you turn a feature on, press Send, or let an enabled schedule run.")
                color: theme.textFaint
                font.pixelSize: theme.scaled(12)
                wrapMode: Text.WordWrap
            }

            // ---- PROVIDER -----------------------------------------------------------------
            Column {
                width: parent.width
                spacing: theme.dvalue(8)

                Label {
                    text: qsTr("PROVIDER")
                    color: theme.textGhost
                    font.pixelSize: theme.scaled(10)
                    font.letterSpacing: 1.2
                    font.bold: true
                    Accessible.name: qsTr("Provider section")
                }

                Label {
                    objectName: "aiProviderMissing"
                    width: parent.width
                    visible: host.aiState.provider
                             && host.aiState.provider.status === "missing"
                    text: qsTr("No provider configured")
                    color: theme.text
                    font.pixelSize: theme.scaled(13)
                }

                Label {
                    objectName: "aiProviderError"
                    width: parent.width
                    visible: host.aiState.provider
                             && host.aiState.provider.status === "invalid"
                    text: host.aiState.provider ? (host.aiState.provider.error || "") : ""
                    color: theme.dangerText
                    font.pixelSize: theme.scaled(13)
                    wrapMode: Text.WordWrap
                }

                Label {
                    objectName: "aiProviderLine"
                    width: parent.width
                    visible: host.aiState.provider
                             && host.aiState.provider.status === "valid"
                    text: host.aiState.provider
                          ? qsTr("Provider: %1 · %2")
                            .arg(host.aiState.provider.host)
                            .arg(host.aiState.provider.model)
                          : ""
                    color: theme.text
                    font.pixelSize: theme.scaled(13)
                    wrapMode: Text.WordWrap
                }

                Row {
                    width: parent.width
                    spacing: theme.dvalue(12)
                    visible: host.aiState.provider
                             && (host.aiState.provider.status === "missing"
                                 || host.aiState.provider.status === "invalid"
                                 || host.aiState.provider.status === "valid")

                    Label {
                        objectName: "aiProviderPath"
                        width: parent.width - providerOpenFolder.width - theme.dvalue(12)
                        text: host.aiState.provider ? (host.aiState.provider.path || "") : ""
                        color: theme.text
                        font.pixelSize: theme.scaled(13)
                        elide: Text.ElideMiddle
                    }

                    QuietButton {
                        id: providerOpenFolder
                        objectName: "aiProviderOpenFolder"
                        text: qsTr("Open folder")
                        Accessible.name: qsTr("Open the AI settings folder")
                        onClicked: Qt.openUrlExternally(journal.data_folder)
                    }
                }

                Label {
                    width: parent.width
                    visible: host.aiState.provider
                             && host.aiState.provider.status === "missing"
                    text: qsTr("Everything here stays off until you add this file.")
                    color: theme.textFaint
                    font.pixelSize: theme.scaled(12)
                    wrapMode: Text.WordWrap
                }

                Column {
                    width: parent.width
                    spacing: theme.dvalue(6)
                    visible: host.aiState.provider
                             && host.aiState.provider.status === "valid"

                    Row {
                        width: parent.width
                        height: theme.dvalue(32)

                        QuietButton {
                            id: aiTestConnection
                            objectName: "aiTestConnection"
                            anchors.verticalCenter: parent.verticalCenter
                            text: host.aiState.test && host.aiState.test.state === "testing"
                                  ? qsTr("Testing…") : qsTr("Test connection")
                            enabled: host.aiState && host.aiState.enabled === true
                                     && !(host.aiState.test
                                          && host.aiState.test.state === "testing")
                            Accessible.name: text
                            onClicked: journal.test_ai_connection()
                        }

                        Label {
                            objectName: "aiTestStatus"
                            anchors.verticalCenter: parent.verticalCenter
                            x: aiTestConnection.width + theme.dvalue(10)
                            width: parent.width - x
                            text: host.aiState.test && host.aiState.test.message
                                  ? host.aiState.test.message : ""
                            color: host.aiState.test && host.aiState.test.state === "failed"
                                   ? theme.dangerText
                                   : (host.aiState.test && host.aiState.test.state === "ok"
                                      ? theme.success : theme.textMuted)
                            font.pixelSize: theme.scaled(12)
                            wrapMode: Text.WordWrap
                        }
                    }

                    Label {
                        width: parent.width
                        text: qsTr("Sends a tiny test message, never your notes.")
                        color: theme.textFaint
                        font.pixelSize: theme.scaled(12)
                        wrapMode: Text.WordWrap
                    }
                }
            }

            Rectangle { width: parent.width; height: 1; color: theme.rule }

            // ---- GENERAL ------------------------------------------------------------------
            Column {
                width: parent.width
                spacing: theme.dvalue(8)

                Label {
                    text: qsTr("GENERAL")
                    color: theme.textGhost
                    font.pixelSize: theme.scaled(10)
                    font.letterSpacing: 1.2
                    font.bold: true
                    Accessible.name: qsTr("General section")
                }

                Row {
                    width: parent.width
                    spacing: theme.dvalue(10)

                    Label {
                        width: parent.width - aiMasterSwitch.width - theme.dvalue(10)
                        text: qsTr("Use AI features")
                        color: theme.text
                        font.pixelSize: theme.scaled(13)
                        anchors.verticalCenter: parent.verticalCenter
                    }

                    AiSwitch {
                        id: aiMasterSwitch
                        objectName: "aiMasterSwitch"
                        theme: settingsPage.theme
                        checked: host.aiState ? host.aiState.enabled === true : false
                        switchEnabled: true
                        switchName: qsTr("Use AI features")
                        onToggled: settingsPage.requestMasterToggle()
                    }
                }

                Label {
                    objectName: "aiMasterCaption"
                    width: parent.width
                    text: settingsPage.masterPurgeCaption()
                    color: theme.textFaint
                    font.pixelSize: theme.scaled(12)
                    wrapMode: Text.WordWrap
                }

                Label {
                    objectName: "aiMasterStatus"
                    width: parent.width
                    visible: aiStatusFor("master") !== ""
                    text: aiStatusFor("master")
                    color: theme.textMuted
                    font.pixelSize: theme.scaled(12)
                    wrapMode: Text.WordWrap
                }

                Column {
                    width: parent.width
                    spacing: theme.dvalue(4)

                    Label {
                        text: qsTr("Language")
                        color: theme.text
                        font.pixelSize: theme.scaled(12)
                    }

                    Row {
                        spacing: theme.dvalue(8)

                        QuietButton {
                            objectName: "aiLanguageAuto"
                            text: qsTr("Same as the note")
                            variant: host.aiState && host.aiState.language === "auto"
                                     ? "active" : "default"
                            onClicked: settingsPage.setAiSetting("ai.language", "auto")
                        }

                        QuietButton {
                            objectName: "aiLanguageEs"
                            text: qsTr("Español")
                            variant: host.aiState && host.aiState.language === "es"
                                     ? "active" : "default"
                            onClicked: settingsPage.setAiSetting("ai.language", "es")
                        }

                        QuietButton {
                            objectName: "aiLanguageEn"
                            text: qsTr("English")
                            variant: host.aiState && host.aiState.language === "en"
                                     ? "active" : "default"
                            onClicked: settingsPage.setAiSetting("ai.language", "en")
                        }
                    }

                    Label {
                        width: parent.width
                        text: qsTr("Language the AI writes in. Same as the note follows what it reads.")
                        color: theme.textFaint
                        font.pixelSize: theme.scaled(12)
                        wrapMode: Text.WordWrap
                    }
                }

                Row {
                    width: parent.width
                    spacing: theme.dvalue(10)

                    Label {
                        width: parent.width - aiConfirmSwitch.width - theme.dvalue(10)
                        text: qsTr("Confirm before sending")
                        color: theme.text
                        font.pixelSize: theme.scaled(13)
                        anchors.verticalCenter: parent.verticalCenter
                    }

                    AiSwitch {
                        id: aiConfirmSwitch
                        objectName: "aiConfirmSwitch"
                        theme: settingsPage.theme
                        checked: host.aiState
                                 ? host.aiState.confirm_before_send === true : true
                        switchEnabled: true
                        switchName: qsTr("Confirm before sending")
                        onToggled: settingsPage.setAiSetting(
                                       "ai.confirm_before_send",
                                       checked ? "false" : "true")
                    }
                }

                Label {
                    width: parent.width
                    text: qsTr("New features show what will be sent and wait for Send. /dump keeps its one-step sheet in this version.\nScheduled runs never ask: turning a schedule on is the permission.")
                    color: theme.textFaint
                    font.pixelSize: theme.scaled(12)
                    wrapMode: Text.WordWrap
                }
            }

            // ---- WAITING FOR REVIEW -------------------------------------------------------
            Column {
                width: parent.width
                spacing: theme.dvalue(8)
                visible: host.aiState.pending_runs
                         && host.aiState.pending_runs.length > 0

                Rectangle { width: parent.width; height: 1; color: theme.rule }

                Label {
                    text: qsTr("WAITING FOR REVIEW")
                    color: theme.textGhost
                    font.pixelSize: theme.scaled(10)
                    font.letterSpacing: 1.2
                    font.bold: true
                    Accessible.name: qsTr("Waiting for review section")
                }

                Repeater {
                    model: host.aiState.pending_runs || []

                    Column {
                        width: parent.width
                        spacing: theme.dvalue(4)

                        Row {
                            width: parent.width
                            spacing: theme.dvalue(10)

                            Label {
                                objectName: "aiWaitingLabel"
                                width: parent.width - waitingReviewButton.width - theme.dvalue(10)
                                text: modelData.label
                                color: theme.text
                                font.pixelSize: theme.scaled(13)
                                font.bold: true
                                elide: Text.ElideRight
                                anchors.verticalCenter: parent.verticalCenter
                            }

                            QuietButton {
                                id: waitingReviewButton
                                objectName: "aiWaitingReview"
                                text: qsTr("Review")
                                Accessible.name: qsTr("Review %1").arg(modelData.label)
                                onClicked: host.openAiPending(modelData.id, waitingReviewButton)
                            }
                        }

                        Label {
                            width: parent.width
                            text: (modelData.ready_label || "") + " · "
                                  + (modelData.expires_label || "")
                            color: theme.textMuted
                            font.pixelSize: theme.scaled(12)
                        }
                    }
                }
            }

            Rectangle { width: parent.width; height: 1; color: theme.rule }

            // ---- FEATURES -----------------------------------------------------------------
            Column {
                width: parent.width
                spacing: theme.dvalue(18)

                Label {
                    text: qsTr("FEATURES")
                    color: theme.textGhost
                    font.pixelSize: theme.scaled(10)
                    font.letterSpacing: 1.2
                    font.bold: true
                    Accessible.name: qsTr("Features section")
                }

                Label {
                    objectName: "aiMasterOffHint"
                    width: parent.width
                    visible: host.aiState && host.aiState.enabled !== true
                    text: qsTr("Turn on Use AI features to change these.")
                    color: theme.textMuted
                    font.pixelSize: theme.scaled(12)
                    wrapMode: Text.WordWrap
                }

                Repeater {
                    model: host.aiState.features || []

                    Column {
                        id: featureRow
                        property var featureData: modelData
                        width: parent.width
                        spacing: theme.dvalue(6)

                        Row {
                            width: parent.width
                            spacing: theme.dvalue(10)

                            Label {
                                width: parent.width - featureSwitch.width - theme.dvalue(10)
                                text: featureData ? featureData.title : ""
                                color: theme.text
                                font.pixelSize: theme.scaled(13)
                                font.bold: true
                                wrapMode: Text.WordWrap
                            }

                            AiSwitch {
                                id: featureSwitch
                                objectName: featureData
                                            ? "aiFeatureSwitch_" + featureData.id : ""
                                theme: settingsPage.theme
                                checked: featureData ? featureData.enabled === true : false
                                switchEnabled: host.aiState && host.aiState.enabled === true
                                switchName: featureData ? featureData.title : ""
                                focusRequested: featureData
                                                 && settingsPage.aiFocusFeatureId === featureData.id
                                Component.onCompleted: if (focusRequested) forceActiveFocus()
                                onToggled: settingsPage.requestFeatureToggle(featureData)
                            }
                        }

                        Label {
                            width: parent.width
                            text: featureData ? featureData.blurb : ""
                            color: theme.textMuted
                            font.pixelSize: theme.scaled(12)
                            wrapMode: Text.WordWrap
                        }

                        Label {
                            objectName: featureData ? "aiFeaturePrivacy_" + featureData.id : ""
                            width: parent.width
                            text: featureData
                                  ? "<b>" + qsTr("What leaves the machine:") + "</b> "
                                    + featureData.leaves_the_machine
                                  : ""
                            textFormat: Text.RichText
                            color: theme.textMuted
                            font.pixelSize: theme.scaled(12)
                            wrapMode: Text.WordWrap
                        }

                        Label {
                            objectName: featureData ? "aiFeaturePurgeCaption_" + featureData.id : ""
                            width: parent.width
                            text: settingsPage.featurePurgeCaption(featureData)
                            color: theme.textFaint
                            font.pixelSize: theme.scaled(12)
                            wrapMode: Text.WordWrap
                        }

                        Column {
                            id: projectDigestRow
                            width: parent.width
                            spacing: theme.dvalue(8)
                            visible: featureData && featureData.id === "project_digest"

                            readonly property var opted: featureData
                                                          && featureData.opted_in_projects
                                                          ? featureData.opted_in_projects : []
                            readonly property bool available: host.projectDigestAvailable
                                                              ? host.projectDigestAvailable() : false

                            QuietButton {
                                id: digestRefreshAllButton
                                objectName: "aiProjectDigestRefreshAll"
                                height: theme.dvalue(28)
                                text: qsTr("Refresh all opted-in projects")
                                visible: projectDigestRow.available
                                enabled: projectDigestRow.opted.length > 0
                                Accessible.name: qsTr("Refresh all opted-in projects")
                                Accessible.description: enabled
                                    ? qsTr("With AI. One request per opted-in project; each project is reviewed on its own.")
                                    : qsTr("No projects are opted in. Opt a project in from its Refresh digest menu.")
                                onClicked: host.startRefreshAllDigest()
                            }

                            Column {
                                width: parent.width
                                spacing: theme.dvalue(5)

                                Row {
                                    width: parent.width
                                    spacing: theme.dvalue(6)
                                    visible: featureData
                                             && (featureData.reconciliation_removed || 0) > 0

                                    Label {
                                        text: "\u26A0"
                                        color: theme.warning
                                        font.pixelSize: theme.scaled(12)
                                        Accessible.ignored: true
                                    }

                                    Label {
                                        objectName: "digestReconciliationNotice"
                                        width: parent.width - digestReconciliationDismiss.width
                                                 - theme.dvalue(30)
                                        text: {
                                            const count = featureData
                                                          ? (featureData.reconciliation_removed || 0) : 0
                                            return count === 1
                                                ? qsTr("1 opted-in project no longer exists and was removed")
                                                : qsTr("%1 opted-in projects no longer exist and were removed").arg(count)
                                        }
                                        color: theme.warning
                                        font.pixelSize: theme.scaled(12)
                                        wrapMode: Text.WordWrap
                                        Accessible.name: text
                                    }

                                    QuietButton {
                                        id: digestReconciliationDismiss
                                        objectName: "digestReconciliationDismiss"
                                        height: theme.dvalue(24)
                                        text: qsTr("Dismiss")
                                        Accessible.name: qsTr("Dismiss")
                                        onClicked: host.dismissDigestReconciliation()
                                    }
                                }

                                Label {
                                    text: qsTr("Opted-in projects")
                                    color: theme.text
                                    font.pixelSize: theme.scaled(12)
                                    font.bold: true
                                }

                                Label {
                                    objectName: "digestNoOptedProjects"
                                    width: parent.width
                                    visible: projectDigestRow.opted.length === 0
                                    text: qsTr("No projects opted in. Opt a project in from its Refresh digest menu.")
                                    color: theme.textFaint
                                    font.pixelSize: theme.scaled(12)
                                    wrapMode: Text.WordWrap
                                }

                                Repeater {
                                    model: projectDigestRow.opted

                                    Column {
                                        width: parent.width
                                        spacing: theme.dvalue(3)

                                        Label {
                                            objectName: "digestOptedName"
                                            width: parent.width
                                            text: modelData.name
                                            color: theme.text
                                            font.pixelSize: theme.scaled(13)
                                            font.bold: true
                                            elide: Text.ElideRight
                                        }

                                        Label {
                                            objectName: "digestOptedHistory"
                                            width: parent.width
                                            text: modelData.history || qsTr("No refreshes yet.")
                                            color: theme.textMuted
                                            font.pixelSize: theme.scaled(12)
                                            wrapMode: Text.WordWrap
                                        }

                                        Row {
                                            spacing: theme.dvalue(6)

                                            QuietButton {
                                                objectName: "digestOptedRefresh"
                                                height: theme.dvalue(26)
                                                text: qsTr("Refresh")
                                                enabled: projectDigestRow.available
                                                Accessible.name: qsTr("Refresh %1").arg(modelData.name)
                                                Accessible.description: enabled ? ""
                                                    : qsTr("Turn on Project digest and configure a provider to refresh.")
                                                onClicked: host.startProjectDigest(modelData.name, false, digestOptedRefresh)
                                            }

                                            QuietButton {
                                                objectName: "digestOptedFull"
                                                height: theme.dvalue(26)
                                                text: qsTr("Full re-synthesis…")
                                                enabled: projectDigestRow.available
                                                Accessible.name: qsTr("Full re-synthesis for %1").arg(modelData.name)
                                                Accessible.description: enabled ? ""
                                                    : qsTr("Turn on Project digest and configure a provider to refresh.")
                                                onClicked: host.startProjectDigest(modelData.name, true, digestOptedFull)
                                            }

                                            QuietButton {
                                                objectName: "digestOptedRemove"
                                                height: theme.dvalue(26)
                                                text: qsTr("Remove")
                                                Accessible.name: qsTr("Remove %1").arg(modelData.name)
                                                onClicked: journal.digest_remove_opt_in(modelData.id)
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        QuietButton {
                            id: weeklyReviewFeatureButton
                            objectName: "aiWeeklyReviewButton"
                            visible: featureData && featureData.id === "weekly_review"
                                     && host.weeklyReviewAvailable()
                            text: qsTr("Weekly review")
                            height: theme.dvalue(28)
                            Accessible.name: qsTr("Weekly review")
                            Accessible.description: qsTr("With AI. Reviews a week of your journal in a sheet.")
                            onClicked: host.startWeeklyReview(weeklyReviewFeatureButton)
                        }

                        Label {
                            objectName: featureData ? "aiFeatureStatus_" + featureData.id : ""
                            width: parent.width
                            visible: featureData
                                     && settingsPage.aiStatusTarget === featureData.id
                                     && settingsPage.aiStatusMessage !== ""
                            text: featureData
                                  ? settingsPage.aiStatusFor(featureData.id) : ""
                            color: theme.textMuted
                            font.pixelSize: theme.scaled(12)
                            wrapMode: Text.WordWrap
                        }

                        QuietButton {
                            objectName: featureData
                                        ? "aiFeatureSettings_" + featureData.id : ""
                            text: qsTr("Settings %1").arg(
                                      settingsPage.aiExpandedFor(featureData ? featureData.id : "")
                                      ? "▾" : "▸")
                            Accessible.name: featureData
                                             ? qsTr("Settings for %1").arg(featureData.title) : ""
                            Accessible.description: featureData
                                                    && settingsPage.aiExpandedFor(featureData.id)
                                                    ? qsTr("Expanded") : qsTr("Collapsed")
                            onClicked: settingsPage.toggleAiExpanded(
                                           featureData ? featureData.id : "")
                        }

                        Row {
                            width: parent.width
                            spacing: theme.dvalue(8)
                            visible: featureData
                                     && settingsPage.aiExpandedFor(featureData.id)

                            Rectangle {
                                width: 1
                                height: featureControls.height
                                color: theme.rule
                            }

                            Column {
                                id: featureControls
                                width: parent.width - theme.dvalue(9)
                                spacing: theme.dvalue(10)

                                Repeater {
                                    model: featureData ? featureData.settings : []

                                    AiSettingControl {
                                        width: parent.width
                                        host: settingsPage.host
                                        journal: settingsPage.journal
                                        feature: featureRow.featureData
                                        spec: modelData
                                        theme: settingsPage.theme
                                        controlsEnabled: host.aiState
                                                         && host.aiState.enabled === true
                                    }
                                }

                                // Session ID: inert static line without a session block.
                                Column {
                                    width: parent.width
                                    spacing: theme.dvalue(4)
                                    visible: !(host.aiState.provider
                                               && host.aiState.provider.session_configured)

                                    Label {
                                        width: parent.width
                                        objectName: featureData
                                                    ? "aiSessionInert_" + featureData.id : ""
                                        text: qsTr("No session header configured in lognotes-ai.json — this setting has no effect")
                                        color: theme.textMuted
                                        font.pixelSize: theme.scaled(12)
                                        wrapMode: Text.WordWrap
                                        Accessible.name: text
                                    }
                                }

                                Column {
                                    width: parent.width
                                    spacing: theme.dvalue(4)
                                    visible: host.aiState.provider
                                             && host.aiState.provider.session_configured

                                    Label {
                                        text: qsTr("Session ID")
                                        color: theme.text
                                        font.pixelSize: theme.scaled(12)
                                    }

                                    QuietField {
                                        objectName: featureData
                                                    ? "aiSessionField_" + featureData.id : ""
                                        width: parent.width
                                        enabled: host.aiState
                                                 && host.aiState.enabled === true
                                        text: featureData ? (featureData.session_id || "") : ""
                                        placeholderText: qsTr("Shared session")
                                        onEditingFinished: if (featureData) {
                                            settingsPage.setFeatureSetting(
                                                featureData, "session_id", text.trim())
                                        }
                                        onAccepted: if (featureData) {
                                            settingsPage.setFeatureSetting(
                                                featureData, "session_id", text.trim())
                                        }
                                    }
                                }

                                // Model override is the last control.
                                Column {
                                    width: parent.width
                                    spacing: theme.dvalue(4)

                                    Label {
                                        text: qsTr("Model")
                                        color: theme.text
                                        font.pixelSize: theme.scaled(12)
                                    }

                                    QuietField {
                                        objectName: featureData
                                                    ? "aiModel_" + featureData.id : ""
                                        width: parent.width
                                        enabled: host.aiState
                                                 && host.aiState.enabled === true
                                        text: featureData ? (featureData.model || "") : ""
                                        placeholderText: host.aiState.provider
                                                         ? (host.aiState.provider.model || "")
                                                         : ""
                                        onEditingFinished: if (featureData) {
                                            settingsPage.setFeatureSetting(
                                                featureData, "model", text.trim())
                                        }
                                        onAccepted: if (featureData) {
                                            settingsPage.setFeatureSetting(
                                                featureData, "model", text.trim())
                                        }
                                    }

                                    Label {
                                        width: parent.width
                                        text: qsTr("Leave empty to use %1 from lognotes-ai.json.")
                                              .arg(host.aiState.provider
                                                   && host.aiState.provider.model !== ""
                                                   ? host.aiState.provider.model
                                                   : qsTr("the model"))
                                        color: theme.textFaint
                                        font.pixelSize: theme.scaled(11)
                                        wrapMode: Text.WordWrap
                                    }
                                }
                            }
                        }

                        Label {
                            objectName: featureData
                                        ? "aiFeatureHistory_" + featureData.id : ""
                            width: parent.width
                            visible: featureData && featureData.id !== "project_digest"
                            text: settingsPage.featureHistoryLine(featureData)
                            color: theme.textMuted
                            font.pixelSize: theme.scaled(12)
                            wrapMode: Text.WordWrap
                        }

                        Label {
                            objectName: featureData
                                        ? "aiFeatureScheduleSummary_" + featureData.id : ""
                            width: parent.width
                            visible: featureData && featureData.schedulable === true
                            text: settingsPage.featureScheduleSummary(featureData)
                            color: theme.textFaint
                            font.pixelSize: theme.scaled(12)
                            wrapMode: Text.WordWrap
                        }
                    }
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

    Timer {
        id: aiBackFocusTimer
        interval: 50
        repeat: false
        onTriggered: if (aiBackButton) aiBackButton.forceActiveFocus()
    }

    Timer {
        id: aiEntryFocusTimer
        interval: 50
        repeat: false
        onTriggered: if (aiFeaturesButton) aiFeaturesButton.forceActiveFocus()
    }

    Timer {
        id: aiPurgeFocusTimer
        interval: 50
        repeat: false
        onTriggered: if (aiPurgeDialog.opened) aiPurgeCancel.forceActiveFocus()
    }

    ThemedDialogBase {
        id: aiPurgeDialog
        objectName: "aiPurgeDialog"
        theme: settingsPage.theme
        width: 420
        title: aiPurgeTitle
        onOpened: aiPurgeFocusTimer.restart()

        contentItem: Column {
            objectName: "aiPurgeContent"
            property string dialogTitle: aiPurgeDialog.title
            width: 388
            spacing: theme.dvalue(12)
            focus: true

            Keys.onEscapePressed: (event) => {
                settingsPage.cancelAiPurge()
                event.accepted = true
            }

            Label {
                objectName: "aiPurgeBody"
                width: parent.width
                text: aiPurgeBody
                color: theme.text
                font.pixelSize: theme.scaled(13)
                wrapMode: Text.WordWrap
            }

            Item {
                width: parent.width
                height: theme.dvalue(32)

                Row {
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: theme.dvalue(8)

                    QuietButton {
                        id: aiPurgeCancel
                        objectName: "aiPurgeCancel"
                        text: qsTr("Cancel")
                        onClicked: settingsPage.cancelAiPurge()
                    }

                    QuietButton {
                        objectName: "aiPurgeConfirm"
                        text: qsTr("Turn off and delete")
                        variant: "danger"
                        onClicked: settingsPage.confirmAiPurge()
                    }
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
