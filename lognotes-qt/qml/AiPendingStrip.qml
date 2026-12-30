import QtQuick
import QtQuick.Controls

// The thin AI row under RemoteStrip in the journal view: pending results on the left and the
// Weekly review entry point on the right. Hidden when neither is available.
Rectangle {
    id: aiPendingStrip
    property var host
    property var journal
    property Theme theme
    objectName: "aiPendingStrip"
    readonly property var runs: host.aiState && host.aiState.pending_runs
                             ? host.aiState.pending_runs : []
    readonly property bool weeklyAvailable: host.weeklyReviewAvailable
                                            ? host.weeklyReviewAvailable() : false
    visible: journal.ready && journal.error === "" && journal.view === "journal"
             && !host.settingsOpen && !host.remoteStatsOpen
             && (runs.length > 0 || weeklyAvailable)
    height: theme.dvalue(28)
    color: "transparent"

    readonly property string stripText: runs.length === 1
        ? qsTr("AI · %1 is ready to review").arg(runs[0].title)
        : qsTr("AI · %1 results are ready to review").arg(runs.length)

    component QuietButton: QuietButtonBase {
        host: aiPendingStrip.host
        theme: aiPendingStrip.theme
    }

    Item {
        id: pendingArea
        anchors.left: parent.left
        anchors.top: parent.top
        anchors.bottom: parent.bottom
        width: weeklyButton.visible
               ? parent.width - weeklyButton.width - theme.dvalue(8)
               : parent.width
        visible: runs.length > 0

        Accessible.role: Accessible.Button
        Accessible.name: aiPendingStrip.stripText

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
            onClicked: aiPendingStrip.host.openAiPendingFromStrip()
        }
    }

    QuietButton {
        id: weeklyButton
        objectName: "weeklyReviewButton"
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        height: theme.dvalue(28)
        activeFocusOnTab: true
        visible: aiPendingStrip.weeklyAvailable
        text: qsTr("Weekly review")
        Accessible.name: qsTr("Weekly review")
        Accessible.description: qsTr("With AI. Reviews a week of your journal in a sheet.")
        onClicked: aiPendingStrip.host.startWeeklyReview(weeklyButton)
    }
}
