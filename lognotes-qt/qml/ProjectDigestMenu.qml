import QtQuick
import QtQuick.Controls

Popup {
    id: digestMenu
    property var host
    property Theme theme
    property bool optedIn: false
    signal refreshRequested()
    signal fullRequested()
    signal optInRequested()

    component QuietButton: QuietButtonBase {
        host: digestMenu.host
        theme: digestMenu.theme
    }

    x: -width + parent.width
    y: parent.height + 4
    width: 250
    modal: true
    focus: true
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    padding: 6

    onOpened: digestRefreshItem.forceActiveFocus()
    onClosed: if (parent && typeof parent.forceActiveFocus === "function") parent.forceActiveFocus()

    background: Rectangle {
        color: theme.page
        border.color: theme.border
        radius: theme.dvalue(6)
    }

    contentItem: Column {
        width: 238
        spacing: theme.dvalue(2)

        Keys.onEscapePressed: (event) => {
            digestMenu.close()
            event.accepted = true
        }

        QuietButton {
            id: digestRefreshItem
            objectName: "digestMenuRefresh"
            width: parent.width
            text: qsTr("Refresh digest")
            onClicked: {
                digestMenu.close()
                digestMenu.refreshRequested()
            }
        }

        QuietButton {
            objectName: "digestMenuFull"
            width: parent.width
            text: qsTr("Full re-synthesis…")
            onClicked: {
                digestMenu.close()
                digestMenu.fullRequested()
            }
        }

        QuietButton {
            objectName: "digestMenuOptIn"
            width: parent.width
            text: digestMenu.optedIn
                  ? qsTr("✓ Include in scheduled refresh")
                  : qsTr("Include in scheduled refresh")
            Accessible.checkable: true
            Accessible.checked: digestMenu.optedIn
            onClicked: {
                digestMenu.close()
                digestMenu.optInRequested()
            }
        }
    }
}
