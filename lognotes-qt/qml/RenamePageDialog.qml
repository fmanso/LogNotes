import QtQuick
import QtQuick.Controls

ThemedDialogBase {
    id: renamePageDialog
    property var host
    property var journal
    property bool fieldFocused: renamePageField.activeFocus

    component QuietButton: QuietButtonBase {
        host: renamePageDialog.host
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
        renamePageField.text = host.pageActionName
        renamePageField.forceActiveFocus()
        renamePageField.selectAll()
    }

    contentItem: Column {
        width: 380
        spacing: theme.dvalue(12)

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

            Row {
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                spacing: theme.dvalue(8)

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
