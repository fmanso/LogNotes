import QtQuick
import QtQuick.Controls

ThemedDialogBase {
    id: importModeChooser
    property var host
    property var journal

    component QuietButton: QuietButtonBase {
        host: importModeChooser.host
        theme: importModeChooser.theme
    }
    objectName: "importModeChooser"
    width: 440
    title: qsTr("How should this folder be imported?")

    contentItem: Column {
        width: 412
        spacing: theme.dvalue(12)

        Label {
            width: parent.width
            text: qsTr("Merge replaces the pages and days this folder names and leaves the rest alone. Replace all clears every block first, so pages the folder does not name become empty.")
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
                    objectName: "importCancel"
                    text: qsTr("Cancel")
                    onClicked: importModeChooser.close()
                }

                QuietButton {
                    objectName: "importReplaceAll"
                    text: qsTr("Replace all")
                    variant: "danger"
                    onClicked: {
                        importModeChooser.close()
                        journal.import_replace_all(host.pendingImport)
                    }
                }

                QuietButton {
                    objectName: "importMerge"
                    text: qsTr("Merge")
                    variant: "primary"
                    onClicked: {
                        importModeChooser.close()
                        journal.import_from(host.pendingImport)
                    }
                }
            }
        }
    }
}
