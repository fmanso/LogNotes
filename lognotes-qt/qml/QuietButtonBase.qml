import QtQuick
import QtQuick.Controls

// Every button in the window: an outlined, quiet control in the app's own palette, instead of the
// control style's default dark chrome (which read as a different application on a cream page).
Button {
    id: control
    property var host
    property Theme theme
    property string variant: "default"
    // Read by the driver in the focus-ring check: the ring is drawn only while this button holds
    // keyboard focus, and from the same accent either theme uses.
    readonly property color focusRing: control.activeFocus ? theme.accent : "transparent"
    activeFocusOnTab: true
    onActiveFocusChanged: if (activeFocus) host.shellFocusTaken()
    // Qt Quick's Button does not use Space for text? It activates on Space natively, but not on
    // Enter, so both keys reach the same action here. Space is left to the control.
    Keys.onPressed: (event) => {
        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
            control.clicked()
            event.accepted = true
        }
    }
    Accessible.name: control.text
    opacity: enabled ? 1 : 0.45
    leftPadding: theme.dvalue(12)
    rightPadding: theme.dvalue(12)
    topPadding: theme.dvalue(6)
    bottomPadding: theme.dvalue(6)
    implicitHeight: Math.max(28, contentItem.implicitHeight + topPadding + bottomPadding)
    background: Rectangle {
        color: control.variant === "primary"
               ? (control.hovered ? Qt.darker(theme.accent, 1.08) : theme.accent)
               : (control.variant === "danger"
                  ? (control.hovered ? theme.danger : theme.dangerBg)
                  : (control.variant === "active"
                     ? theme.hover
                     : (control.hovered ? theme.hover : "transparent")))
        border.color: control.activeFocus
                      ? theme.accent
                      : (control.variant === "primary" || control.variant === "active"
                         ? theme.accent
                         : (control.variant === "danger" ? theme.danger : theme.border))
        border.width: control.activeFocus ? 2 : 1
        radius: theme.dvalue(6)
    }
    contentItem: Label {
        text: control.text
        color: control.variant === "primary"
               ? theme.page
               : (control.variant === "danger"
                  ? (control.hovered ? theme.page : theme.danger)
                  : theme.text)
        font.pixelSize: theme.scaled(13)
        font.bold: control.variant === "primary" || control.variant === "danger" || control.variant === "active"
        horizontalAlignment: Text.AlignHCenter
        verticalAlignment: Text.AlignVCenter
    }
}
