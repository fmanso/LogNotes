import QtQuick
import QtQuick.Controls

// The AI switch: 34x18 track, accent fill on, 12 thumb, focus ring, switch role.
Item {
    id: sw
    property Theme theme
    property bool checked: false
    property bool switchEnabled: true
    property string switchName: ""
    property bool focusRequested: false
    signal toggled()

    width: theme.dvalue(34)
    height: theme.dvalue(18)
    activeFocusOnTab: true
    enabled: switchEnabled
    opacity: switchEnabled ? 1 : 0.45

    Accessible.role: Accessible.CheckBox
    Accessible.checkable: true
    Accessible.checked: checked
    Accessible.name: switchName

    onFocusRequestedChanged: if (focusRequested) sw.forceActiveFocus()

    Keys.onSpacePressed: (event) => {
        if (sw.switchEnabled) sw.toggled()
        event.accepted = true
    }
    Keys.onReturnPressed: (event) => {
        if (sw.switchEnabled) sw.toggled()
        event.accepted = true
    }
    Keys.onEnterPressed: (event) => {
        if (sw.switchEnabled) sw.toggled()
        event.accepted = true
    }

    Rectangle {
        id: track
        anchors.fill: parent
        radius: height / 2
        color: sw.checked ? theme.accent : theme.hover
        border.color: sw.activeFocus ? theme.accent : (sw.checked ? theme.accent : theme.border)
        border.width: sw.activeFocus ? 2 : 1

        Rectangle {
            id: thumb
            width: theme.dvalue(12)
            height: width
            radius: width / 2
            y: (parent.height - height) / 2
            x: sw.checked ? parent.width - width - theme.dvalue(3) : theme.dvalue(3)
            color: sw.checked ? theme.page : theme.textMuted
        }
    }

    MouseArea {
        anchors.fill: parent
        cursorShape: sw.switchEnabled ? Qt.PointingHandCursor : Qt.ArrowCursor
        onClicked: if (sw.switchEnabled) sw.toggled()
    }
}
