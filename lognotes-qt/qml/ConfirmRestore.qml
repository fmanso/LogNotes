import QtQuick
import QtQuick.Controls

ThemedDialogBase {
    id: confirmRestore
    property var host
    property var journal

    component QuietButton: QuietButtonBase {
        host: confirmRestore.host
        theme: confirmRestore.theme
    }
    objectName: "confirmRestore"
    width: 408
    title: qsTr("Restore this backup?")

    contentItem: Column {
        width: 380
        spacing: theme.dvalue(12)

        Label {
            width: parent.width
            text: qsTr("The notes now open will be replaced by %1. The current database is kept in the backups folder first.")
                  .arg(host.pendingRestoreName)
            color: theme.text
            font.pixelSize: theme.scaled(13)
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
                spacing: theme.dvalue(8)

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
                        journal.restore_backup(host.pendingRestore)
                    }
                }
            }
        }
    }
}
