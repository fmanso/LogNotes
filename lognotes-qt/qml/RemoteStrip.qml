import QtQuick
import QtQuick.Controls

Rectangle {
    id: remoteStrip
    property var host
    property var journal
    property Theme theme
    objectName: "remoteStrip"
    visible: journal.ready && journal.error === "" && journal.view === "journal"
             && !host.settingsOpen && !host.remoteStatsOpen
    height: 22
    color: "transparent"

    readonly property var current: host.remoteValue(journal.remote_current)
    readonly property var forecast: host.remoteValue(journal.remote_forecast)
    readonly property real factFraction: current && current.percent
        ? Math.min(1, Math.max(0, parseFloat(current.percent) / 100)) : 0
    readonly property int plannedRemote: forecast ? forecast.plannedRemote : 0
    readonly property int plannedOffice: forecast ? forecast.plannedOffice : 0

    Accessible.role: Accessible.Button
    Accessible.name: qsTr("Remote work statistics")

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

        Rectangle {
            objectName: "remoteStripBar"
            width: theme.dvalue(110)
            height: theme.dvalue(6)
            radius: theme.dvalue(3)
            color: theme.hover
            anchors.verticalCenter: parent.verticalCenter

            Rectangle {
                width: parent.width * remoteStrip.factFraction
                height: parent.height
                radius: theme.dvalue(3)
                color: theme.accent
            }
        }

        Label {
            objectName: "remoteStripPlanned"
            visible: remoteStrip.plannedRemote > 0 || remoteStrip.plannedOffice > 0
            text: {
                if (remoteStrip.plannedRemote > 0 && remoteStrip.plannedOffice > 0) {
                    return qsTr("+%1 remote planned \u00b7 +%2 office planned")
                        .arg(remoteStrip.plannedRemote).arg(remoteStrip.plannedOffice)
                }
                if (remoteStrip.plannedRemote > 0) {
                    return qsTr("+%1 remote planned").arg(remoteStrip.plannedRemote)
                }
                return qsTr("+%1 office planned").arg(remoteStrip.plannedOffice)
            }
            color: theme.textGhost
            font.pixelSize: theme.scaled(12)
        }
    }

    // The whole strip is the way into the statistics page: a quiet line, not a button.
    MouseArea {
        anchors.fill: parent
        cursorShape: Qt.PointingHandCursor
        onClicked: host.openRemoteStats()
    }
}
