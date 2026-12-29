import QtQuick
import QtQuick.Controls

// The Close the day / Close again button and its Closed chip, shared by journal day headings and
// day page headers. Nothing is drawn when Day close is unavailable.
Item {
    id: control
    property var host
    property var journal
    property Theme theme
    property string dayDate: ""
    property bool closed: false
    readonly property bool available: host ? host.dayCloseAvailable() : false
    readonly property string longDate: Qt.formatDate(new Date(dayDate + "T12:00:00"),
                                                    "dddd, MMMM d, yyyy")
    readonly property bool focusWanted: host
                                        && host.dayCloseFocusPending === true
                                        && host.dayCloseFocusDate === dayDate
    property int focusRetries: 0

    component QuietButton: QuietButtonBase {
        host: control.host
        theme: control.theme
    }

    visible: available && dayDate !== ""
    width: visible ? row.implicitWidth : 0
    height: theme.dvalue(28)

    Row {
        id: row
        anchors.verticalCenter: parent.verticalCenter
        spacing: theme.dvalue(8)

        Rectangle {
            id: closedChip
            objectName: "dayCloseChip"
            visible: control.closed
            width: chipLabel.implicitWidth + theme.dvalue(12)
            height: theme.dvalue(20)
            radius: theme.dvalue(4)
            color: theme.chipBg
            anchors.verticalCenter: parent.verticalCenter

            Label {
                id: chipLabel
                objectName: "dayCloseChipLabel"
                anchors.centerIn: parent
                text: qsTr("Closed")
                color: theme.textMuted
                font.pixelSize: theme.scaled(11)
                Accessible.role: Accessible.StaticText
                Accessible.name: text
            }
        }

        QuietButton {
            id: closeButton
            objectName: "dayCloseButton"
            text: control.closed ? qsTr("Close again") : qsTr("Close the day")
            height: theme.dvalue(28)
            activeFocusOnTab: true
            Accessible.name: control.closed
                             ? qsTr("Close the day again for %1").arg(control.longDate)
                             : qsTr("Close the day for %1").arg(control.longDate)
            Accessible.description: qsTr("With AI. Drafts the day's close; same as /close.")
            onClicked: control.host.startDayClose(control.dayDate,
                                                  { "kind": "heading", "date": control.dayDate })
            onActiveFocusChanged: {
                if (activeFocus) {
                    control.host.shellFocusTaken()
                    control.host.dayCloseFocusDate = control.dayDate
                    if (control.host.dayCloseFocusPending) {
                        control.host.dayCloseFocusPending = false
                    }
                }
            }
        }
    }

    Timer {
        id: focusRestore
        interval: 50
        repeat: true
        onTriggered: {
            if (!control.visible || !control.host.dayCloseFocusPending
                    || control.host.dayCloseFocusDate !== control.dayDate) {
                stop()
                return
            }
            closeButton.forceActiveFocus()
            if (closeButton.activeFocus) {
                stop()
                return
            }
            control.focusRetries -= 1
            if (control.focusRetries <= 0) {
                control.host.dayCloseFocusPending = false
                stop()
            }
        }
    }

    function beginFocusRestore() {
        if (control.visible && control.focusWanted) {
            control.focusRetries = 20
            focusRestore.start()
        }
    }

    onFocusWantedChanged: beginFocusRestore()
    Component.onCompleted: beginFocusRestore()
}
