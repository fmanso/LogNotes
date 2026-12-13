import QtQuick
import QtQuick.Controls

// The segmented Remote | Office control one day gets — in a journal heading, on a day page, and
// beside each of the statistics page's next fourteen days. Two pills for a binary toggle over the
// saved mode: the effective mode is office unless the saved mode is remote, so the Office pill is
// active by default when no mode is saved. Clicking the active Remote pill sets explicit office;
// clicking the active Office pill makes office explicit when no mode is saved, and is a no-op when
// office is already saved. A pill's width is fixed and its check has space reserved whether it
// shows or not, so becoming active (bold text included) never grows it.
Item {
    id: control
    property var host
    property var journal
    property Theme theme
    // The ISO date this control marks, and its saved mode: "", "remote", or "office".
    property string dayDate: ""
    property string mode: ""
    // The one effective-mode rule: office unless a saved remote mode exists.
    readonly property string effectiveMode: mode === "remote" ? "remote" : "office"
    property string remoteName: "dayModeRemote"
    property string officeName: "dayModeOffice"

    implicitWidth: remotePill.width + officePill.width + theme.dvalue(6)
    implicitHeight: theme.dvalue(24)

    component DayPill: Item {
        property string pillMode: ""
        property string pillName: ""
        property string pillText: ""
        property bool pillActive: false

        objectName: pillName
        width: pillMode === "remote" ? theme.dvalue(98) : theme.dvalue(90)
        height: theme.dvalue(24)
        activeFocusOnTab: true
        onActiveFocusChanged: if (activeFocus) host.shellFocusTaken()

        Accessible.role: Accessible.Button
        Accessible.checkable: true
        Accessible.checked: pillActive
        Accessible.name: pillActive
                         ? (pillMode === "remote"
                            ? qsTr("Remote selected for %1").arg(control.dayDate)
                            : control.mode === ""
                              ? qsTr("Office selected (default) for %1").arg(control.dayDate)
                              : qsTr("Office selected for %1").arg(control.dayDate))
                         : (pillMode === "remote"
                            ? qsTr("Remote not selected for %1").arg(control.dayDate)
                            : qsTr("Office not selected for %1").arg(control.dayDate))

        function activate() {
            const target = pillActive && pillMode === "remote" ? "office" : pillMode
            if (target === control.mode) {
                return
            }
            host.rebuilding = true
            journal.set_day_mode(control.dayDate, target)
        }

        Keys.onPressed: (event) => {
            if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter
                    || event.key === Qt.Key_Space) {
                activate()
                event.accepted = true
            }
        }

        HoverHandler {
            id: pillHover
        }

        Rectangle {
            anchors.fill: parent
            radius: theme.dvalue(12)
            color: pillActive ? theme.accentBg
                              : (pillHover.hovered ? theme.hover : "transparent")
            border.color: pillActive || activeFocus ? theme.accent
                          : (pillHover.hovered ? theme.border : "transparent")
            border.width: activeFocus ? 2 : 1
        }

        Row {
            anchors.centerIn: parent
            spacing: theme.dvalue(2)

            Label {
                width: theme.dvalue(14)
                text: "\u2713"
                opacity: pillActive ? 1 : 0
                color: theme.accent
                font.pixelSize: theme.scaled(12)
                font.bold: true
                horizontalAlignment: Text.AlignHCenter
                anchors.verticalCenter: parent.verticalCenter
            }

            Label {
                text: pillText
                color: pillActive ? theme.text
                       : (pillHover.hovered || activeFocus ? theme.text : theme.textMuted)
                font.pixelSize: theme.scaled(12)
                font.bold: pillActive
                anchors.verticalCenter: parent.verticalCenter
            }
        }

        MouseArea {
            anchors.fill: parent
            cursorShape: Qt.PointingHandCursor
            onClicked: {
                parent.forceActiveFocus()
                parent.activate()
            }
        }
    }

    DayPill {
        id: remotePill
        pillMode: "remote"
        pillName: control.remoteName
        pillText: qsTr("Remote")
        pillActive: control.effectiveMode === pillMode
    }

    DayPill {
        id: officePill
        x: remotePill.width + theme.dvalue(6)
        pillMode: "office"
        pillName: control.officeName
        pillText: qsTr("Office")
        pillActive: control.effectiveMode === pillMode
    }
}
