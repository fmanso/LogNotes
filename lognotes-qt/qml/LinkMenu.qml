import QtQuick
import QtQuick.Controls

// The `[[`/`#` completion list: core chose the names, this only paints them. Like the slash
// menu it takes no focus, so typing continues in the editor whose key handler owns
// Up/Down/Enter/Esc while it is up.
Popup {
    id: linkMenu
    property var host
    property Theme theme
    objectName: "linkPopup"
    parent: Overlay.overlay
    visible: host.linkRow >= 0 && host.linkItems.length > 0
    focus: false
    modal: false
    closePolicy: Popup.CloseOnPressOutside
    width: 240
    padding: 5

    x: Math.max(12, Math.min(host.linkAnchor.x, host.width - width - 12))
    y: {
        const below = host.linkAnchor.y
        return below + implicitHeight > host.height - 12
                ? Math.max(12, below - implicitHeight - 28) : below
    }

    background: Rectangle {
        color: theme.page
        border.color: theme.border
        radius: 8
    }

    onClosed: {
        if (host.linkIgnoreClose) {
            host.linkIgnoreClose = false
        } else {
            host.closeLinkMenu()
        }
    }

    Column {
        width: parent.width
        spacing: 1

        Repeater {
            model: host.linkItems

            delegate: Rectangle {
                objectName: "linkRow"
                width: linkMenu.width - 10
                height: 27
                radius: 6
                color: index === host.linkSelected ? theme.hover : "transparent"

                Accessible.role: Accessible.ListItem
                Accessible.name: host.linkKind === "tag" ? "#" + modelData : modelData
                Accessible.selected: index === host.linkSelected

                Label {
                    objectName: "linkName"
                    anchors.left: parent.left
                    anchors.leftMargin: 8
                    anchors.right: parent.right
                    anchors.rightMargin: 8
                    anchors.verticalCenter: parent.verticalCenter
                    text: host.linkKind === "tag" ? "#" + modelData : modelData
                    color: theme.text
                    font.pixelSize: 13
                    elide: Text.ElideRight
                }

                TapHandler {
                    onSingleTapped: host.commitLink(modelData)
                }

                HoverHandler {
                    onHoveredChanged: {
                        if (hovered) {
                            host.linkSelected = index
                        }
                    }
                }
            }
        }

        // Core counted more matches than it sent: say so instead of going quiet. This row is
        // not one of the items — Up/Down stay on the names above it.
        Label {
            objectName: "linkMore"
            visible: host.linkTotal > host.linkItems.length
            width: linkMenu.width - 10
            height: 27
            leftPadding: 8
            verticalAlignment: Text.AlignVCenter
            text: qsTr("+%1 more").arg(host.linkTotal - host.linkItems.length)
            color: theme.textGhost
            font.pixelSize: 13
        }
    }
}
