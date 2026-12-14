import QtQuick
import QtQuick.Controls

Popup {
    id: pageMenu
    property var host
    property Theme theme
    signal renameRequested()
    signal deleteRequested()

    // The menu's own buttons keep the same theme and focus hand-back as the root's.
    component QuietButton: QuietButtonBase {
        host: pageMenu.host
        theme: pageMenu.theme
    }

    x: -width + parent.width
    y: parent.height + 4
    width: 160
    modal: true
    focus: true
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    padding: 6

    onOpened: renamePageMenuItem.forceActiveFocus()

    background: Rectangle {
        color: theme.page
        border.color: theme.border
        radius: theme.dvalue(6)
    }

    contentItem: Column {
        width: 148
        spacing: theme.dvalue(2)

        Keys.onEscapePressed: (event) => {
            pageMenu.close()
            pageMenu.parent.forceActiveFocus()
            event.accepted = true
        }

        QuietButton {
            id: renamePageMenuItem
            objectName: "renamePageMenuItem"
            width: parent.width
            text: qsTr("Rename")
            onClicked: {
                pageMenu.close()
                pageMenu.renameRequested()
            }
        }

        QuietButton {
            objectName: "deletePageMenuItem"
            width: parent.width
            text: qsTr("Delete")
            onClicked: {
                pageMenu.close()
                pageMenu.deleteRequested()
            }
        }
    }
}
