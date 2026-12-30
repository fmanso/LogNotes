import QtQuick
import QtQuick.Controls

// Weekly review wiring: the manager/1:1 update draft panel shown under the shared frame body.
Column {
    id: panel
    property var host
    property Theme theme
    property var draft: null
    property bool copied: false
    property bool copiedRaw: false
    property bool staleSeen: false

    readonly property bool stale: draft !== null && draft !== undefined && draft.stale === true
    readonly property string draftText: draft !== null && draft !== undefined && draft.text
                                          ? draft.text : ""
    readonly property bool hasText: draftText !== ""
    readonly property string errorText: draft !== null && draft !== undefined && draft.error
                                       ? draft.error : ""
    readonly property string rawText: draft !== null && draft !== undefined && draft.raw
                                     ? draft.raw : ""

    width: parent ? parent.width : 0
    spacing: theme.dvalue(8)

    objectName: "weeklyDraftPanel"

    function checkStale() {
        if (stale && !staleSeen) {
            staleSeen = true
            Accessible.announce(
                qsTr("The update draft is out of date. Draft it again before including it."))
        } else if (!stale) {
            staleSeen = false
        }
    }

    onDraftChanged: checkStale()
    Component.onCompleted: checkStale()

    component QuietButton: QuietButtonBase {
        host: panel.host
        theme: panel.theme
    }

    Timer {
        id: copyTimer
        interval: 2000
        repeat: false
        onTriggered: panel.copied = false
    }

    Timer {
        id: rawCopyTimer
        interval: 2000
        repeat: false
        onTriggered: panel.copiedRaw = false
    }

    Label {
        objectName: "weeklyDraftTitle"
        width: parent.width
        text: panel.stale ? qsTr("Manager update · draft (out of date)")
                          : qsTr("Manager update · draft")
        color: theme.text
        font.pixelSize: theme.scaled(12)
        font.bold: true
    }

    // ---- draft call error ---------------------------------------------------------------
    Column {
        width: parent.width
        spacing: theme.dvalue(6)
        visible: panel.errorText !== ""

        Label {
            objectName: "weeklyDraftError"
            width: parent.width
            text: panel.errorText
            color: theme.dangerText
            font.pixelSize: theme.scaled(12)
            wrapMode: Text.WordWrap
        }

        Row {
            width: parent.width
            spacing: theme.dvalue(8)
            visible: panel.rawText !== ""

            Flickable {
                width: parent.width - rawCopyButton.width - theme.dvalue(8)
                height: theme.dvalue(48)
                contentHeight: draftRawEdit.contentHeight
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                TextEdit {
                    id: draftRawEdit
                    objectName: "weeklyDraftRaw"
                    width: parent.width
                    readOnly: true
                    selectByMouse: true
                    text: panel.rawText
                    color: theme.textMuted
                    font.pixelSize: theme.scaled(12)
                    wrapMode: TextEdit.Wrap
                }
            }

            QuietButton {
                id: rawCopyButton
                objectName: "weeklyDraftRawCopy"
                text: panel.copiedRaw ? qsTr("Copied") : qsTr("Copy")
                height: theme.dvalue(28)
                Accessible.name: qsTr("Copy raw reply")
                onClicked: {
                    panel.host.copyPlainText(panel.rawText, qsTr("Copied"))
                    panel.copiedRaw = true
                    rawCopyTimer.restart()
                }
            }
        }

        QuietButton {
            objectName: "weeklyDraftRetry"
            text: qsTr("Try again")
            height: theme.dvalue(28)
            onClicked: panel.host.retryWeeklyDraft()
        }
    }

    // ---- stale warning ------------------------------------------------------------------
    Row {
        width: parent.width
        spacing: theme.dvalue(6)
        visible: panel.stale

        Label {
            text: "\u26A0"
            color: theme.warning
            font.pixelSize: theme.scaled(12)
            Accessible.ignored: true
        }

        Label {
            objectName: "weeklyDraftStale"
            width: parent.width - theme.dvalue(18)
            text: qsTr("You changed the selected lines. Draft it again before including it.")
            color: theme.warning
            font.pixelSize: theme.scaled(12)
            wrapMode: Text.WordWrap
            Accessible.name: text
        }
    }

    // ---- draft text ---------------------------------------------------------------------
    Flickable {
        width: parent.width
        height: Math.min(draftEdit.contentHeight, theme.dvalue(180))
        contentHeight: draftEdit.contentHeight
        clip: true
        visible: panel.hasText
        boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

        TextEdit {
            id: draftEdit
            objectName: "weeklyDraftText"
            width: parent.width
            readOnly: true
            selectByMouse: true
            text: panel.draftText
            color: theme.text
            font.pixelSize: theme.scaled(13)
            wrapMode: TextEdit.Wrap
            Accessible.name: qsTr("Manager update draft")
        }
    }

    Row {
        width: parent.width
        spacing: theme.dvalue(10)
        visible: panel.hasText

        QuietButton {
            id: copyButton
            objectName: "weeklyDraftCopy"
            text: panel.copied ? qsTr("Copied") : qsTr("Copy")
            height: theme.dvalue(28)
            Accessible.name: qsTr("Copy manager update")
            onClicked: {
                panel.host.copyPlainText(panel.draftText, qsTr("Copied"))
                panel.copied = true
                copyTimer.restart()
            }
        }

        CheckBox {
            id: includeBox
            objectName: "weeklyDraftInclude"
            text: qsTr("Include in the review")
            checked: panel.host.weeklyIncludeDraft === true && enabled
            enabled: panel.hasText && !panel.stale
            Accessible.name: qsTr("Include in the review")
            onToggled: panel.host.weeklyIncludeDraft = checked
        }
    }

    Label {
        objectName: "weeklyDraftReminder"
        width: parent.width
        visible: panel.hasText || panel.stale
        text: qsTr("Check names and figures before you paste this anywhere.")
        color: theme.textFaint
        font.pixelSize: theme.scaled(12)
        wrapMode: Text.WordWrap
    }
}
