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
    title: journal.restore_check === "failed"
           ? qsTr("This backup can't be restored") : qsTr("Restore this backup?")

    Connections {
        target: journal

        function onRestore_checkChanged() {
            // A restore that passed its check and finished leaves no dialog behind.
            if (journal.restore_check === "" && confirmRestore.opened) {
                confirmRestore.close()
            }
        }
    }

    contentItem: Column {
        width: 380
        spacing: theme.dvalue(12)

        Label {
            objectName: "restoreChecking"
            visible: journal.restore_check === "checking"
            width: parent.width
            text: qsTr("Checking the backup…")
            color: theme.textMuted
            font.pixelSize: theme.scaled(13)
        }

        Column {
            id: confirmBody
            visible: journal.restore_check !== "checking" && journal.restore_check !== "failed"
            width: parent.width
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
                        onClicked: {
                            journal.clear_restore_check()
                            confirmRestore.close()
                        }
                    }

                    QuietButton {
                        objectName: "confirmRestore"
                        text: qsTr("Restore")
                        variant: "danger"
                        onClicked: journal.restore_backup(host.pendingRestore)
                    }
                }
            }
        }

        Column {
            id: refusalBody
            visible: journal.restore_check === "failed"
            width: parent.width
            spacing: theme.dvalue(12)

            Label {
                objectName: "restoreRefusalText"
                width: parent.width
                text: qsTr("The copy from %1 did not pass its check. Restoring it could replace your notes with a damaged copy, so nothing has changed.")
                      .arg(host.backupLabel(journal.restore_error))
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
                        objectName: "chooseAnotherBackup"
                        text: qsTr("Choose another backup")
                        onClicked: {
                            journal.clear_restore_check()
                            confirmRestore.close()
                        }
                    }

                    QuietButton {
                        objectName: "closeRestoreRefusal"
                        text: qsTr("Close")
                        onClicked: {
                            journal.clear_restore_check()
                            confirmRestore.close()
                        }
                    }
                }
            }
        }
    }
}
