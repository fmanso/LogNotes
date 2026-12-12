import QtQuick
import QtQuick.Controls

ThemedDialogBase {
    id: newBoardDialog
    property var window
    property var journal
    property bool fieldFocused: boardNameField.activeFocus

    function begin() {
        boardNameField.text = ""
        open()
    }

    component QuietButton: QuietButtonBase {
        window: newBoardDialog.window
        theme: newBoardDialog.theme
    }

    component QuietField: QuietFieldBase {
        theme: newBoardDialog.theme
    }
    objectName: "newBoardDialog"
    title: qsTr("New board")
    modal: true
    width: 400

    contentItem: Column {
        width: 360
        spacing: 10

        Label {
            width: parent.width
            text: qsTr("A board is a named page with a canvas. Its own notes stay editable in the outline.")
            color: theme.textMuted
            font.pixelSize: 12
            wrapMode: Text.WordWrap
        }

        QuietField {
            id: boardNameField
            objectName: "boardNameField"
            width: parent.width
            placeholderText: qsTr("Board name")
            onAccepted: {
                if (text.trim() !== "") {
                    journal.create_board(text.trim())
                    newBoardDialog.close()
                }
            }
        }

        Row {
            spacing: 8
            anchors.right: parent.right

            QuietButton {
                objectName: "cancelNewBoard"
                text: qsTr("Cancel")
                onClicked: newBoardDialog.close()
            }

            QuietButton {
                text: qsTr("Create")
                variant: "primary"
                onClicked: {
                    if (boardNameField.text.trim() !== "") {
                        journal.create_board(boardNameField.text.trim())
                        newBoardDialog.close()
                    }
                }
            }
        }
    }

    onOpened: boardNameField.forceActiveFocus()
}
