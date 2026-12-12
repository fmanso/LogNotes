import QtQuick
import QtQuick.Controls

ThemedDialogBase {
    id: confirmRestore
    property var window
    property var journal

    component QuietButton: QuietButtonBase {
        window: confirmRestore.window
        theme: confirmRestore.theme
    }
    objectName: "confirmRestore"
    width: 408
    title: qsTr("Restore this backup?")

    contentItem: Column {
        width: 380
        spacing: 12

        Label {
            width: parent.width
            text: qsTr("The notes now open will be replaced by %1. The current database is kept in the backups folder first.")
                  .arg(window.pendingRestoreName)
            color: theme.text
            font.pixelSize: 13
            wrapMode: Text.WordWrap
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
                spacing: 8

                QuietButton {
                    objectName: "cancelRestore"
                    text: qsTr("Cancel")
                    onClicked: confirmRestore.close()
                }

                QuietButton {
                    objectName: "confirmRestore"
                    text: qsTr("Restore")
                    variant: "danger"
                    onClicked: {
                        confirmRestore.close()
                        journal.restore_backup(window.pendingRestore)
                    }
                }
            }
        }
    }
}
