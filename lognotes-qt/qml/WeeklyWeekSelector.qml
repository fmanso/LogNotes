import QtQuick
import QtQuick.Controls

// Weekly review wiring: the Week segmented choice shown above the shared confirm line.
Item {
    id: selector
    property var host
    property Theme theme
    property string weekChoice: "current"

    readonly property real rowHeight: theme.dvalue(32)
    width: parent ? parent.width : 0
    height: rowHeight

    component QuietButton: QuietButtonBase {
        host: selector.host
        theme: selector.theme
    }

    Row {
        anchors.left: parent.left
        anchors.verticalCenter: parent.verticalCenter
        spacing: theme.dvalue(8)

        Label {
            text: qsTr("Week")
            color: theme.textMuted
            font.pixelSize: theme.scaled(12)
            anchors.verticalCenter: parent.verticalCenter
        }

        QuietButton {
            id: currentButton
            objectName: "weeklyWeekCurrent"
            text: qsTr("This week")
            height: theme.dvalue(28)
            variant: selector.weekChoice === "current" ? "active" : "default"
            Accessible.name: qsTr("This week")
            onClicked: selector.host.selectWeeklyWeek("current")
        }

        QuietButton {
            id: lastButton
            objectName: "weeklyWeekLast"
            text: qsTr("Last complete week")
            height: theme.dvalue(28)
            variant: selector.weekChoice === "last_complete" ? "active" : "default"
            Accessible.name: qsTr("Last complete week")
            onClicked: selector.host.selectWeeklyWeek("last_complete")
        }
    }
}
