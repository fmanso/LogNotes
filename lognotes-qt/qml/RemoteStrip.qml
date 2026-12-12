import QtQuick
import QtQuick.Controls

Rectangle {
    id: remoteStrip
    property var host
    property var journal
    property Theme theme
    objectName: "remoteStrip"
    visible: journal.ready && journal.error === "" && journal.view === "journal"
             && !host.settingsOpen
    height: 22
    color: "transparent"

    readonly property var current: host.remoteValue(journal.remote_current)

    Row {
        anchors.left: parent.left
        anchors.verticalCenter: parent.verticalCenter
        spacing: theme.dvalue(10)

        Label {
            objectName: "remoteStripLabel"
            text: remoteStrip.current ? remoteStrip.current.label : ""
            color: theme.textMuted
            font.pixelSize: theme.scaled(12)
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
            font.pixelSize: theme.scaled(12)
        }

        Label {
            objectName: "remoteStripCounts"
            text: remoteStrip.current
                  ? qsTr("%1 of %2 written days")
                    .arg(remoteStrip.current.remote)
                    .arg(remoteStrip.current.written)
                  : ""
            color: theme.textGhost
            font.pixelSize: theme.scaled(12)
        }
    }
}
