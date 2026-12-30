import QtQuick
import QtQuick.Controls

// One list for the Refresh all confirm and result panel: one row per opted-in project.
Column {
    id: list
    property var host
    property Theme theme
    readonly property var sheet: host.aiSheet
    readonly property var batch: sheet && sheet.batch ? sheet.batch : ({ rows: [] })
    readonly property bool confirming: sheet && (sheet.batch_confirm === true
                                                   || sheet.mode === "confirm")
    width: parent ? parent.width : 0
    spacing: theme.dvalue(6)

    component QuietButton: QuietButtonBase {
        host: list.host
        theme: list.theme
    }

    Repeater {
        model: list.batch.rows || []

        Row {
            width: parent.width
            spacing: theme.dvalue(8)

            Label {
                objectName: "digestBatchRowText"
                width: parent.width - (reviewButton.visible
                                       ? reviewButton.width + theme.dvalue(8) : 0)
                text: list.confirming ? (modelData.confirm_text || "")
                                      : (modelData.result_text || "")
                color: modelData.state === "refused" ? theme.warning
                     : (modelData.state === "failed" ? theme.dangerText : theme.text)
                font.pixelSize: theme.scaled(12)
                wrapMode: Text.WordWrap
                anchors.verticalCenter: parent.verticalCenter
            }

            QuietButton {
                id: reviewButton
                objectName: "digestBatchReview"
                visible: !list.confirming && modelData.review_enabled === true
                text: qsTr("Review")
                height: theme.dvalue(28)
                Accessible.name: modelData.review_name || qsTr("Review")
                onClicked: list.host.openDigestBatchReview(modelData.pending_id || 0)
            }
        }
    }
}
