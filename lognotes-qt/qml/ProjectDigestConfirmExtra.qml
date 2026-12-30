import QtQuick
import QtQuick.Controls

// Project digest's confirm extra area: deferred notice, full re-synthesis warning and the in-place
// Full re-synthesis… switch.
Column {
    id: extra
    property var host
    property Theme theme
    readonly property var sheet: host.aiSheet
    width: parent ? parent.width : 0
    spacing: theme.dvalue(8)

    component QuietButton: QuietButtonBase {
        host: extra.host
        theme: extra.theme
    }

    Label {
        objectName: "digestConfirmDeferred"
        width: parent.width
        visible: extra.sheet && extra.sheet.deferred_notice
                 && extra.sheet.deferred_notice !== ""
        text: extra.sheet ? (extra.sheet.deferred_notice || "") : ""
        color: theme.warning
        font.pixelSize: theme.scaled(12)
        wrapMode: Text.WordWrap
        Accessible.name: text
    }

    Row {
        width: parent.width
        spacing: theme.dvalue(6)
        visible: extra.sheet && extra.sheet.full === true
                 && extra.sheet.full_warning && extra.sheet.full_warning !== ""

        Label {
            text: "\u26A0"
            color: theme.warning
            font.pixelSize: theme.scaled(12)
            Accessible.ignored: true
        }

        Label {
            objectName: "digestFullWarning"
            width: parent.width - theme.dvalue(18)
            text: extra.sheet ? (extra.sheet.full_warning || "") : ""
            color: theme.warning
            font.pixelSize: theme.scaled(12)
            wrapMode: Text.WordWrap
            Accessible.name: text
        }
    }

    QuietButton {
        objectName: "digestFullButton"
        visible: extra.sheet && extra.sheet.mode === "confirm"
                 && extra.sheet.full !== true
        text: qsTr("Full re-synthesis…")
        height: theme.dvalue(28)
        Accessible.name: qsTr("Full re-synthesis…")
        onClicked: extra.host.projectDigestFull()
    }
}
