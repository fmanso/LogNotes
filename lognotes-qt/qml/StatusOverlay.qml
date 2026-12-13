import QtQuick
import QtQuick.Controls

// The unreadable-store pane and the two note lines.
Item {
    id: statusOverlay
    property var host
    property var journal
    property Theme theme
    anchors.fill: parent


    component QuietButton: QuietButtonBase {
        host: statusOverlay.host
        theme: statusOverlay.theme
    }

Rectangle {
    id: errorPane
    anchors.fill: parent
    color: theme.page
    visible: !journal.ready && journal.error !== ""

    Column {
        anchors.centerIn: parent
        spacing: theme.dvalue(14)
        width: Math.min(parent.width - 80, 620)

        Label {
            text: qsTr("LogNotes could not open its database.")
            color: theme.text
            font.pixelSize: theme.scaled(18)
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
            spacing: theme.dvalue(10)

            QuietButton {
                objectName: "restoreBackupFromError"
                visible: journal.can_restore
                text: qsTr("Restore a backup…")
                onClicked: host.openRestoreFileDialog()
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
    visible: journal.ready && journal.error === "" && journal.note !== "" && !host.settingsOpen
             && !host.remoteStatsOpen
    anchors.bottom: parent.bottom
    anchors.right: parent.right
    anchors.margins: 14
    leftPadding: theme.dvalue(12)
    rightPadding: theme.dvalue(12)
    topPadding: theme.dvalue(8)
    bottomPadding: theme.dvalue(8)
    text: journal.note
    color: theme.textMuted
    font.pixelSize: theme.scaled(12)
    wrapMode: Text.WordWrap
    background: Rectangle {
        color: theme.panel
        border.color: theme.border
        radius: theme.dvalue(6)
    }
}
}
