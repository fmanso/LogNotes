import QtQuick
import QtQuick.Controls

ThemedDialogBase {
    id: deletePageDialog
    property var host
    property var journal

    component QuietButton: QuietButtonBase {
        host: deletePageDialog.host
        theme: deletePageDialog.theme
    }
    objectName: "deletePageDialog"
    width: 428
    title: qsTr("Delete page?")

    contentItem: Column {
        width: 400
        spacing: theme.dvalue(12)

        Label {
            width: parent.width
            text: journal.page_linked > 0
                  ? qsTr("This page still has %1 linked references. Remove them before deleting it.")
                    .arg(journal.page_linked)
                  : qsTr("Delete %1 and its blocks? This can be undone.")
                    .arg(host.pageActionName)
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
                    objectName: "cancelDeletePage"
                    text: qsTr("Cancel")
                    onClicked: deletePageDialog.close()
                }

                QuietButton {
                    objectName: "confirmDeletePage"
                    text: qsTr("Delete")
                    variant: "danger"
                    enabled: journal.page_linked === 0
                    onClicked: {
                        deletePageDialog.close()
                        journal.delete_page()
                    }
                }
            }
        }
    }
}
