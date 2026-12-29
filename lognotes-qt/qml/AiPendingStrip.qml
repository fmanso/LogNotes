import QtQuick
import QtQuick.Controls

Rectangle {
    id: aiPendingStrip
    property var host
    property var journal
    property Theme theme
    objectName: "aiPendingStrip"
    readonly property var runs: host.aiState && host.aiState.pending_runs
                             ? host.aiState.pending_runs : []
    visible: journal.ready && journal.error === "" && journal.view === "journal"
             && !host.settingsOpen && !host.remoteStatsOpen && runs.length > 0
    height: theme.dvalue(22)
    color: "transparent"

    readonly property string stripText: runs.length === 1
        ? qsTr("AI · %1 is ready to review").arg(runs[0].title)
        : qsTr("AI · %1 results are ready to review").arg(runs.length)

    Accessible.role: Accessible.Button
    Accessible.name: stripText

    Label {
        objectName: "aiPendingStripLabel"
        anchors.left: parent.left
        anchors.verticalCenter: parent.verticalCenter
        text: aiPendingStrip.stripText
        color: theme.textMuted
        font.pixelSize: theme.scaled(12)
        font.bold: true
    }

    MouseArea {
        anchors.fill: parent
        cursorShape: Qt.PointingHandCursor
        onClicked: host.openAiPendingFromStrip()
    }
}
