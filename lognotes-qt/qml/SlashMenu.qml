import QtQuick
import QtQuick.Controls

// The block command menu. It takes no focus (`focus: false`), so every keystroke keeps arriving in
// the block's editor, whose key handler owns Up/Down/Enter/Esc while this is up; the rows are picked
// with a tap. Closing it from outside — a click on another block — has to write what was typed,
// because saving is held for as long as it is open.
Popup {
    id: slashMenu
    property var host
    property Theme theme
    objectName: "slashPopup"
    parent: Overlay.overlay
    visible: host.slashRow >= 0 && host.slashItems.length > 0
    focus: false
    modal: false
    closePolicy: Popup.CloseOnPressOutside
    width: 320
    padding: 5

    // Under the caret, kept inside the window: a command menu that opens off the edge of the
    // window is a command menu nobody can read.
    x: Math.max(12, Math.min(host.slashAnchor.x, host.width - width - 12))
    y: {
        const below = host.slashAnchor.y
        return below + implicitHeight > host.height - 12
                ? Math.max(12, below - implicitHeight - 28) : below
    }

    background: Rectangle {
        color: theme.page
        border.color: theme.border
        radius: theme.dvalue(8)
    }

    onClosed: host.closeSlash()

    Column {
        id: slashColumn
        objectName: "slashMenu"
        width: parent.width
        spacing: theme.dvalue(1)

        Repeater {
            model: host.slashItems

            delegate: Rectangle {
                objectName: "slashRow"
                width: slashColumn.width
                height: 27
                radius: theme.dvalue(6)
                color: index === host.slashSelected ? theme.hover : "transparent"

                Accessible.role: Accessible.ListItem
                Accessible.name: modelData.name
                Accessible.selected: index === host.slashSelected

                Label {
                    text: modelData.name
                    color: theme.text
                    font.pixelSize: theme.scaled(13)
                    font.bold: true
                    width: 120
                    elide: Text.ElideRight
                    anchors.left: parent.left
                    anchors.leftMargin: 8
                    anchors.verticalCenter: parent.verticalCenter
                }

                Label {
                    text: modelData.description
                    color: theme.textFaint
                    font.pixelSize: theme.scaled(12)
                    elide: Text.ElideRight
                    anchors.left: parent.left
                    anchors.leftMargin: 136
                    anchors.right: parent.right
                    anchors.rightMargin: 8
                    anchors.verticalCenter: parent.verticalCenter
                }

                TapHandler {
                    onSingleTapped: host.pickSlash(index)
                }

                HoverHandler {
                    onHoveredChanged: {
                        if (hovered) {
                            host.slashSelected = index
                        }
                    }
                }
            }
        }
    }
}
