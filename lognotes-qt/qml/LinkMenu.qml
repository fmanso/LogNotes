import QtQuick
import QtQuick.Controls

// The `[[`/`#` completion list: core chose the names, this only paints them. Like the slash
// menu it takes no focus, so typing continues in the editor whose key handler owns
// Up/Down/Enter/Esc while it is up.
Popup {
    id: linkMenu
    property var window
    property Theme theme
    objectName: "linkPopup"
    parent: Overlay.overlay
    visible: window.linkRow >= 0 && window.linkItems.length > 0
    focus: false
    modal: false
    closePolicy: Popup.CloseOnPressOutside
    width: 240
    padding: 5

    x: Math.max(12, Math.min(window.linkAnchor.x, window.width - width - 12))
    y: {
        const below = window.linkAnchor.y
        return below + implicitHeight > window.height - 12
                ? Math.max(12, below - implicitHeight - 28) : below
    }

    background: Rectangle {
        color: theme.page
        border.color: theme.border
        radius: 8
    }

    onClosed: {
        if (window.linkIgnoreClose) {
            window.linkIgnoreClose = false
        } else {
            window.closeLinkMenu()
        }
    }

    Column {
        width: parent.width
        spacing: 1

        Repeater {
            model: window.linkItems

            delegate: Rectangle {
                objectName: "linkRow"
                width: linkMenu.width - 10
                height: 27
                radius: 6
                color: index === window.linkSelected ? theme.hover : "transparent"

                Accessible.role: Accessible.ListItem
                Accessible.name: window.linkKind === "tag" ? "#" + modelData : modelData
                Accessible.selected: index === window.linkSelected

                Label {
                    objectName: "linkName"
                    anchors.left: parent.left
                    anchors.leftMargin: 8
                    anchors.right: parent.right
                    anchors.rightMargin: 8
                    anchors.verticalCenter: parent.verticalCenter
                    text: window.linkKind === "tag" ? "#" + modelData : modelData
                    color: theme.text
                    font.pixelSize: 13
                    elide: Text.ElideRight
                }

                TapHandler {
                    onSingleTapped: window.commitLink(modelData)
                }

                HoverHandler {
                    onHoveredChanged: {
                        if (hovered) {
                            window.linkSelected = index
                        }
                    }
                }
            }
        }

        // Core counted more matches than it sent: say so instead of going quiet. This row is
        // not one of the items — Up/Down stay on the names above it.
        Label {
            objectName: "linkMore"
            visible: window.linkTotal > window.linkItems.length
            width: linkMenu.width - 10
            height: 27
            leftPadding: 8
            verticalAlignment: Text.AlignVCenter
            text: qsTr("+%1 more").arg(window.linkTotal - window.linkItems.length)
            color: theme.textGhost
            font.pixelSize: 13
        }
    }
}
