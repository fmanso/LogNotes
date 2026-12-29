import QtQuick
import QtQuick.Controls

ThemedDialogBase {
    id: chooser
    property var host
    property var journal
    readonly property var runs: host.aiState && host.aiState.pending_runs
                             ? host.aiState.pending_runs : []

    component QuietButton: QuietButtonBase {
        host: chooser.host
        theme: chooser.theme
    }

    objectName: "aiPendingChooser"
    title: qsTr("Ready to review")
    width: 420

    contentItem: Column {
        width: 388
        spacing: theme.dvalue(10)

        Repeater {
            model: chooser.runs

            Row {
                width: parent.width
                spacing: theme.dvalue(8)

                Label {
                    width: parent.width - reviewButton.width - theme.dvalue(8)
                    text: modelData.label
                    color: theme.text
                    font.pixelSize: theme.scaled(13)
                    elide: Text.ElideRight
                    anchors.verticalCenter: parent.verticalCenter
                }

                QuietButton {
                    id: reviewButton
                    objectName: "aiPendingChooserReview"
                    text: qsTr("Review")
                    Accessible.name: qsTr("Review %1").arg(modelData.label)
                    onClicked: {
                        const id = modelData.id
                        const label = modelData.title
                        chooser.close()
                        chooser.host.openAiPending(id, label)
                    }
                }
            }
        }

        Item {
            width: parent.width
            height: theme.dvalue(32)

            QuietButton {
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                objectName: "aiPendingChooserClose"
                text: qsTr("Close")
                onClicked: chooser.close()
            }
        }
    }
}
