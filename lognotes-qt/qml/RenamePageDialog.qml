import QtQuick
import QtQuick.Controls

ThemedDialogBase {
    id: renamePageDialog
    property var window
    property var journal
    property bool fieldFocused: renamePageField.activeFocus

    component QuietButton: QuietButtonBase {
        window: renamePageDialog.window
        theme: renamePageDialog.theme
    }

    component QuietField: QuietFieldBase {
        theme: renamePageDialog.theme
    }
    objectName: "renamePageDialog"
    width: 408
    title: qsTr("Rename page")

    function submit() {
        close()
        journal.rename_page(renamePageField.text.trim())
    }

    onOpened: {
        renamePageField.text = window.pageActionName
        renamePageField.forceActiveFocus()
        renamePageField.selectAll()
    }

    contentItem: Column {
        width: 380
        spacing: 12

        QuietField {
            id: renamePageField
            objectName: "renamePageField"
            width: parent.width
            selectByMouse: true
            onAccepted: renamePageDialog.submit()
            Keys.onEscapePressed: renamePageDialog.close()
        }

        Rectangle {
            width: parent.width
            height: 1
            color: theme.rule
        }

        Item {
            width: parent.width
            height: 32

            Label {
                anchors.left: parent.left
                anchors.verticalCenter: parent.verticalCenter
                text: qsTr("Enter renames. Esc cancels.")
                color: theme.textGhost
                font.pixelSize: 11
            }

            Row {
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                spacing: 8

                QuietButton {
                    objectName: "cancelRenamePage"
                    text: qsTr("Cancel")
                    onClicked: renamePageDialog.close()
                }

                QuietButton {
                    objectName: "confirmRenamePage"
                    text: qsTr("Rename")
                    variant: "primary"
                    onClicked: renamePageDialog.submit()
                }
            }
        }
    }
}
