import QtQuick
import QtQuick.Controls

// Every in-app dialog: the app's page surface and hairline border, a themed title, and a dimming
// overlay from the same palette. The control style's own dialog takes its panel and header from the
// system palette, which is not the app theme, and its stock chrome read as a different application.
Dialog {
    id: control
    property Theme theme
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
