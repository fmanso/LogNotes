import QtQuick
import QtQuick.Controls

ThemedDialogBase {
    id: confirmReplace
    property var window
    property var journal

    component QuietButton: QuietButtonBase {
        window: confirmReplace.window
        theme: confirmReplace.theme
    }
    objectName: "confirmReplace"
    width: 408
    title: qsTr("Replace notes in that folder?")

    contentItem: Column {
        width: 380
        spacing: 12

        Label {
            width: parent.width
            text: qsTr("That folder already holds notes with the same kind of names. Exporting will replace them. Board cards are local references and may show Missing block when imported into a different graph; the drawing itself travels in boards/.")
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
                    objectName: "cancelExport"
                    text: qsTr("Cancel")
                    onClicked: confirmReplace.close()
                }

                QuietButton {
                    objectName: "confirmExport"
                    text: qsTr("Export anyway")
                    variant: "primary"
                    onClicked: {
                        confirmReplace.close()
                        journal.export_to(window.pendingExport)
                    }
                }
            }
        }
    }
}
