import QtQuick
import QtQuick.Controls

// The block command menu. It takes no focus (`focus: false`), so every keystroke keeps arriving in
// the block's editor, whose key handler owns Up/Down/Enter/Esc while this is up; the rows are picked
// with a tap. Closing it from outside — a click on another block — has to write what was typed,
// because saving is held for as long as it is open.
Popup {
    id: slashMenu
    property var window
    property Theme theme
    objectName: "slashPopup"
    parent: Overlay.overlay
    visible: window.slashRow >= 0 && window.slashItems.length > 0
    focus: false
    modal: false
    closePolicy: Popup.CloseOnPressOutside
    width: 320
    padding: 5

    // Under the caret, kept inside the window: a command menu that opens off the edge of the
    // window is a command menu nobody can read.
    x: Math.max(12, Math.min(window.slashAnchor.x, window.width - width - 12))
    y: {
        const below = window.slashAnchor.y
        return below + implicitHeight > window.height - 12
                ? Math.max(12, below - implicitHeight - 28) : below
    }

    background: Rectangle {
        color: theme.page
        border.color: theme.border
        radius: 8
    }

    onClosed: window.closeSlash()

    Column {
        id: slashColumn
        objectName: "slashMenu"
        width: parent.width
        spacing: 1

        Repeater {
            model: window.slashItems

            delegate: Rectangle {
                objectName: "slashRow"
                width: slashColumn.width
                height: 27
                radius: 6
                color: index === window.slashSelected ? theme.hover : "transparent"

                Accessible.role: Accessible.ListItem
                Accessible.name: modelData.name
                Accessible.selected: index === window.slashSelected

                Label {
                    text: modelData.name
                    color: theme.text
                    font.pixelSize: 13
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
                    font.pixelSize: 12
                    elide: Text.ElideRight
                    anchors.left: parent.left
                    anchors.leftMargin: 136
                    anchors.right: parent.right
                    anchors.rightMargin: 8
                    anchors.verticalCenter: parent.verticalCenter
                }

                TapHandler {
                    onSingleTapped: window.pickSlash(index)
                }

                HoverHandler {
                    onHoveredChanged: {
                        if (hovered) {
                            window.slashSelected = index
                        }
                    }
                }
            }
        }
    }
}
