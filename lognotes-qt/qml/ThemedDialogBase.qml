import QtQuick
import QtQuick.Controls

// Every in-app dialog: the app's page surface and hairline border, a themed title, and a dimming
// overlay from the same palette. The control style's own dialog takes its panel and header from the
// system palette, which is not the app theme, and its stock chrome read as a different application.
Dialog {
    id: control
    // Required, not merely declared: every dialog is given the window's palette at its call site, and
    // a required property is set before any of the bindings below can read it. Declared without a
    // default, the base's own padding and background bindings ran while `theme` was still null and
    // printed a block of TypeErrors for every dialog created at startup.
    required property Theme theme
    anchors.centerIn: Overlay.overlay
    modal: true
    topPadding: theme.dvalue(8)
    bottomPadding: theme.dvalue(14)
    leftPadding: theme.dvalue(14)
    rightPadding: theme.dvalue(14)

    background: Rectangle {
        color: theme.page
        border.color: theme.border
        radius: theme.dvalue(8)
    }

    header: Label {
        visible: control.title !== ""
        text: control.title
        color: theme.text
        font.pixelSize: theme.scaled(14)
        font.bold: true
        topPadding: theme.dvalue(12)
        bottomPadding: theme.dvalue(4)
        leftPadding: theme.dvalue(14)
        rightPadding: theme.dvalue(14)
    }

    Overlay.modal: Rectangle {
        color: theme.scrim
        opacity: 0.35
    }
}
