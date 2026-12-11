import QtQuick

// Every glyph is a rectangle: a font glyph can resolve through the colour emoji font and arrive in
// someone else's colour.
Item {
    id: control
    property var window
    property Theme theme
    property string kind: "minimize"
    property bool hovered: false
    signal clicked()

    width: 44
    height: 48
    activeFocusOnTab: true
    readonly property color focusRing: activeFocus ? theme.accent : "transparent"
    onActiveFocusChanged: if (activeFocus) window.shellFocusTaken()
    Accessible.role: Accessible.Button
    Accessible.name: control.kind === "close" ? qsTr("Close")
                    : (control.kind === "restore" ? qsTr("Restore")
                    : (control.kind === "maximize" ? qsTr("Maximize") : qsTr("Minimize")))
    Keys.onPressed: (event) => {
        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter
                || event.key === Qt.Key_Space) {
            control.clicked()
            event.accepted = true
        }
    }

    Rectangle {
        anchors.fill: parent
        color: control.kind === "close" && control.hovered
               ? theme.danger
               : (control.hovered ? theme.hover : "transparent")
    }

    // The same 2 DIP accent ring the star and QuietButton paint, so Tab cannot land on a window
    // control invisibly. Windows-only in practice; the ring is inside the control's bounds.
    Rectangle {
        anchors.fill: parent
        color: "transparent"
        border.width: control.activeFocus ? 2 : 0
        border.color: theme.accent
    }

    Item {
        id: glyph
        anchors.centerIn: parent
        width: 12
        height: 12

        readonly property color stroke: control.kind === "close" && control.hovered
                                        ? theme.page : theme.text

        Rectangle {
            anchors.centerIn: parent
            visible: control.kind === "minimize"
            width: 10
            height: 1
            color: glyph.stroke
        }

        Rectangle {
            anchors.centerIn: parent
            visible: control.kind === "maximize"
            width: 10
            height: 10
            color: "transparent"
            border.color: glyph.stroke
            border.width: 1
        }

        Rectangle {
            x: 3
            y: 0
            visible: control.kind === "restore"
            width: 9
            height: 9
            color: "transparent"
            border.color: glyph.stroke
            border.width: 1
        }

        // Filled, not transparent: the back square's corner would show through.
        Rectangle {
            x: 0
            y: 3
            visible: control.kind === "restore"
            width: 9
            height: 9
            color: control.hovered ? theme.hover : theme.panel
            border.color: glyph.stroke
            border.width: 1
        }

        Rectangle {
            anchors.centerIn: parent
            visible: control.kind === "close"
            width: 11
            height: 1
            color: glyph.stroke
            rotation: 45
        }

        Rectangle {
            anchors.centerIn: parent
            visible: control.kind === "close"
            width: 11
            height: 1
            color: glyph.stroke
            rotation: -45
        }
    }

    MouseArea {
        anchors.fill: parent
        hoverEnabled: true
        onEntered: control.hovered = true
        onExited: control.hovered = false
        onClicked: control.clicked()
    }
}
