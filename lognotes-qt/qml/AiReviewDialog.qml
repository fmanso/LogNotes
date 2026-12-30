import QtQuick
import QtQuick.Controls

// The shared AI review frame: title, sentence, confirm/busy/error states, counters, footer and
// generation guard. Bodies are plugged into the default slot (TreeLineBody, FixtureBody, or a
// feature-owned body) and own their rows.
ThemedDialogBase {
    id: aiDialog
    property var host
    property var journal
    property string idPrefix: "ai"
    property string heading: ""
    property int generation: -1

    property bool confirmVisible: false
    property string confirmLine: ""
    property bool busyVisible: false
    property string busyText: qsTr("Sending…")
    property bool busyCancellable: false
    property string errorText: ""
    property bool errorIsHint: false
    property string rawText: ""
    property bool resultVisible: false
    property bool bodyVisible: false
    property string sentenceText: ""
    property int dropped: 0
    property int cappedOutput: 0
    property int truncatedBlocks: 0
    property int truncatedDays: 0
    property int selectedCount: 0
    property int totalCount: 0
    property string acceptText: qsTr("Accept")
    property string cancelText: qsTr("Cancel")
    property string acceptDisabledReason: qsTr("Nothing is selected.")
    property Item bodyFocusTarget: null
    property bool copied: false
    // Generic frame additions for #102: warnings/notices above the counters, a status line, an
    // optional extra footer action and an accept-confirmation step. No feature strings live here.
    property string warningText: ""
    property string noticeText: ""
    property string statusText: ""
    property string extraActionText: ""
    property bool extraActionEnabled: true
    property string extraActionDisabledReason: ""
    property string acceptConfirmText: ""
    property bool confirmingAccept: false
    // Generic frame additions for #103: a secondary confirm that returns to the result, a
    // button label for it, an optional control above the confirm line, an optional bounded extra
    // panel under the body, and a preferred focus target after backing out of the confirm.
    property bool confirmBackOnCancel: false
    property string confirmSendText: qsTr("Send")
    property Component confirmExtraComponent: null
    property Component extraPanelComponent: null
    property bool extraPanelVisible: false
    property bool hintExtraVisible: false
    property bool preferExtraActionFocus: false
    // Generic additions for #104: accept with zero selected when a feature's explicit clear control is
    // ticked, and a Close button that can be disabled with a reason while a batch request is in flight.
    property bool acceptWithoutSelection: false
    property bool closeEnabled: true
    property string closeDisabledReason: ""
    readonly property bool fieldFocused: rawEdit.activeFocus
    readonly property bool canAccept: selectedCount > 0 || acceptWithoutSelection
    readonly property bool canSend: true

    default property alias bodyContent: bodySlot.data
    signal acceptRequested(int generation)
    signal cancelRequested(int generation)
    signal sendRequested(int generation)
    signal confirmBackRequested()
    signal extraActionRequested()

    objectName: idPrefix + "ReviewDialog"
    title: heading
    width: 560
    focus: true
    closePolicy: Popup.NoAutoClose

    component QuietButton: QuietButtonBase {
        host: aiDialog.host
        theme: aiDialog.theme
    }

    function firstVisibleFocus() {
        if (confirmVisible) {
            return confirmCancel
        }
        if (errorVisible) {
            return closeButton
        }
        if (busyVisible) {
            return busyCancellable ? busyCancel : null
        }
        if (resultVisible && !bodyVisible) {
            return closeEnabled ? resultCloseButton : null
        }
        if (resultVisible && bodyVisible && confirmingAccept) {
            return cancelButton
        }
        if (resultVisible && bodyVisible && preferExtraActionFocus && extraActionButton.visible) {
            return extraActionButton
        }
        if (resultVisible && bodyVisible && bodyFocusTarget !== null) {
            return bodyFocusTarget
        }
        if (resultVisible && bodyVisible) {
            return canAccept ? acceptButton : cancelButton
        }
        return null
    }

    function focusInitial() {
        if (resultVisible && bodyVisible && preferExtraActionFocus && extraActionButton.visible) {
            preferExtraActionFocus = false
            extraActionButton.forceActiveFocus()
            return
        }
        const target = firstVisibleFocus()
        if (target !== null) {
            target.forceActiveFocus()
        } else {
            contentColumn.forceActiveFocus()
        }
    }

    function focusExtraAction() {
        if (extraActionButton.visible) {
            extraActionButton.forceActiveFocus()
        }
    }

    function accept() {
        if (!resultVisible || !canAccept || confirmingAccept) {
            return
        }
        if (acceptConfirmText !== "") {
            confirmingAccept = true
            cancelButton.forceActiveFocus()
            focusTimer.restart()
            return
        }
        acceptRequested(generation)
    }

    function confirmAccept() {
        if (!resultVisible || !canAccept || !confirmingAccept) {
            return
        }
        confirmingAccept = false
        acceptRequested(generation)
    }

    function leaveConfirm() {
        confirmingAccept = false
        focusTimer.restart()
    }

    function cancelAction() {
        if (confirmingAccept) {
            leaveConfirm()
            return
        }
        if (busyVisible) {
            if (busyCancellable) {
                cancelRequested(generation)
            }
            return
        }
        if (confirmVisible) {
            if (confirmBackOnCancel) {
                confirmBackRequested()
            } else {
                cancelRequested(generation)
            }
            return
        }
        if (resultVisible && !closeEnabled) {
            return
        }
        cancelRequested(generation)
    }

    function send() {
        if (confirmVisible && !busyVisible) {
            sendRequested(generation)
        }
    }

    function itemWord(count) {
        return count === 1 ? qsTr("item") : qsTr("items")
    }

    function dayWord(count) {
        return count === 1 ? qsTr("day") : qsTr("days")
    }

    function blockWord(count) {
        return count === 1 ? qsTr("block") : qsTr("blocks")
    }

    function countersText() {
        const parts = []
        if (dropped > 0) {
            parts.push(qsTr("dropped: %1 %2").arg(dropped).arg(itemWord(dropped)))
        }
        if (cappedOutput > 0) {
            parts.push(qsTr("capped: %1 %2").arg(cappedOutput).arg(itemWord(cappedOutput)))
        }
        if (truncatedBlocks > 0) {
            let text = qsTr("input truncated: %1 %2")
                       .arg(truncatedBlocks).arg(blockWord(truncatedBlocks))
            if (truncatedDays > 0) {
                text += qsTr(" across %1 %2")
                        .arg(truncatedDays).arg(dayWord(truncatedDays))
            }
            text += qsTr(" not sent")
            parts.push(text)
        }
        return parts.join(" · ")
    }

    readonly property bool errorVisible: errorText !== ""
    readonly property bool sheetVisible: confirmVisible || busyVisible || errorVisible || resultVisible

    onOpened: {
        confirmingAccept = false
        preferExtraActionFocus = false
        focusTimer.restart()
    }
    onGenerationChanged: {
        confirmingAccept = false
        preferExtraActionFocus = false
    }
    onConfirmVisibleChanged: if (opened) focusTimer.restart()
    onBusyVisibleChanged: if (opened) focusTimer.restart()
    onErrorTextChanged: if (opened) focusTimer.restart()
    onResultVisibleChanged: if (opened) focusTimer.restart()
    onConfirmingAcceptChanged: if (opened) focusTimer.restart()

    Timer {
        id: focusTimer
        interval: 50
        repeat: false
        onTriggered: aiDialog.focusInitial()
    }

    Timer {
        id: copiedTimer
        interval: 2000
        repeat: false
        onTriggered: aiDialog.copied = false
    }

    contentItem: Column {
        id: contentColumn
        objectName: aiDialog.idPrefix + "ReviewContent"
        property string headingText: aiDialog.heading
        width: 532
        spacing: theme.dvalue(10)
        focus: true

        Keys.onEscapePressed: (event) => {
            aiDialog.cancelAction()
            event.accepted = true
        }
        Keys.onReturnPressed: (event) => {
            if (aiDialog.resultVisible && aiDialog.canAccept) {
                aiDialog.accept()
                event.accepted = true
            }
        }

        Label {
            objectName: aiDialog.idPrefix + "Sentence"
            width: parent.width
            visible: aiDialog.sentenceText !== ""
            text: aiDialog.sentenceText
            color: theme.text
            font.pixelSize: theme.scaled(13)
            wrapMode: Text.WordWrap
        }

        // ---- confirm state ----------------------------------------------------------------
        Column {
            width: parent.width
            spacing: theme.dvalue(10)
            visible: aiDialog.confirmVisible && !aiDialog.busyVisible

            Loader {
                id: confirmExtraLoader
                objectName: aiDialog.idPrefix + "ConfirmExtra"
                width: parent.width
                active: aiDialog.confirmVisible && aiDialog.confirmExtraComponent !== null
                visible: active
                sourceComponent: aiDialog.confirmExtraComponent
            }

            Label {
                objectName: aiDialog.idPrefix + "ConfirmLine"
                width: parent.width
                text: aiDialog.confirmLine
                color: theme.text
                font.pixelSize: theme.scaled(13)
                wrapMode: Text.WordWrap
            }

            Item {
                width: parent.width
                height: theme.dvalue(32)

                Row {
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: theme.dvalue(8)

                    QuietButton {
                        id: confirmCancel
                        objectName: aiDialog.idPrefix + "ConfirmCancel"
                        text: aiDialog.cancelText
                        onClicked: aiDialog.cancelAction()
                    }

                    QuietButton {
                        objectName: aiDialog.idPrefix + "Send"
                        text: aiDialog.confirmSendText
                        variant: "primary"
                        enabled: aiDialog.canSend
                        onClicked: aiDialog.send()
                    }
                }
            }
        }

        // ---- busy state -------------------------------------------------------------------
        Column {
            width: parent.width
            spacing: theme.dvalue(10)
            visible: aiDialog.busyVisible

            Label {
                objectName: aiDialog.idPrefix + "BusyText"
                text: aiDialog.busyText
                color: theme.text
                font.pixelSize: theme.scaled(13)
            }

            Item {
                width: parent.width
                height: aiDialog.busyCancellable ? theme.dvalue(32) : 0

                QuietButton {
                    id: busyCancel
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    visible: aiDialog.busyCancellable
                    objectName: aiDialog.idPrefix + "CancelPending"
                    text: qsTr("Cancel")
                    onClicked: aiDialog.cancelRequested(aiDialog.generation)
                }
            }
        }

        // ---- result body and footer -------------------------------------------------------
        Column {
            width: parent.width
            spacing: theme.dvalue(8)
            visible: aiDialog.resultVisible && !aiDialog.busyVisible && !aiDialog.errorVisible

            Column {
                id: bodySlot
                width: parent.width
                visible: aiDialog.bodyVisible
                spacing: theme.dvalue(8)
            }

            Loader {
                id: extraPanelLoader
                objectName: aiDialog.idPrefix + "ExtraPanel"
                width: parent.width
                active: aiDialog.extraPanelVisible && aiDialog.extraPanelComponent !== null
                visible: active
                sourceComponent: aiDialog.extraPanelComponent
            }

            Row {
                width: parent.width
                visible: aiDialog.noticeText !== ""
                spacing: theme.dvalue(6)

                Label {
                    text: "\u24D8"
                    color: theme.warning
                    font.pixelSize: theme.scaled(12)
                    Accessible.ignored: true
                }

                Label {
                    objectName: aiDialog.idPrefix + "NoticeText"
                    width: parent.width - theme.dvalue(18)
                    text: aiDialog.noticeText
                    color: theme.warning
                    font.pixelSize: theme.scaled(12)
                    wrapMode: Text.WordWrap
                    Accessible.name: text
                }
            }

            Row {
                width: parent.width
                visible: aiDialog.warningText !== ""
                spacing: theme.dvalue(6)

                Label {
                    text: "\u26A0"
                    color: theme.warning
                    font.pixelSize: theme.scaled(12)
                    Accessible.ignored: true
                }

                Label {
                    objectName: aiDialog.idPrefix + "WarningText"
                    width: parent.width - theme.dvalue(18)
                    text: aiDialog.warningText
                    color: theme.warning
                    font.pixelSize: theme.scaled(12)
                    wrapMode: Text.WordWrap
                    Accessible.name: text
                }
            }

            Label {
                objectName: aiDialog.idPrefix + "Counters"
                width: parent.width
                visible: text !== ""
                text: aiDialog.countersText()
                color: theme.textMuted
                font.pixelSize: theme.scaled(12)
                wrapMode: Text.WordWrap
            }

            Label {
                objectName: aiDialog.idPrefix + "Status"
                width: parent.width
                visible: text !== ""
                text: aiDialog.statusText
                color: theme.textMuted
                font.pixelSize: theme.scaled(12)
                wrapMode: Text.WordWrap
            }

            Item {
                width: parent.width
                height: theme.dvalue(32)
                visible: aiDialog.bodyVisible

                Label {
                    anchors.left: parent.left
                    anchors.verticalCenter: parent.verticalCenter
                    objectName: aiDialog.idPrefix + "Count"
                    text: qsTr("%1 of %2 selected")
                          .arg(aiDialog.selectedCount).arg(aiDialog.totalCount)
                    color: theme.textMuted
                    font.pixelSize: theme.scaled(12)
                }

                Row {
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: theme.dvalue(8)

                    QuietButton {
                        id: extraActionButton
                        objectName: aiDialog.idPrefix + "ExtraAction"
                        visible: aiDialog.extraActionText !== "" && !aiDialog.confirmingAccept
                        text: aiDialog.extraActionText
                        enabled: aiDialog.extraActionEnabled
                        Accessible.description: enabled ? "" : aiDialog.extraActionDisabledReason
                        onClicked: aiDialog.extraActionRequested()
                    }

                    QuietButton {
                        id: cancelButton
                        objectName: aiDialog.idPrefix + "Cancel"
                        text: aiDialog.cancelText
                        onClicked: {
                            if (aiDialog.confirmingAccept) {
                                aiDialog.leaveConfirm()
                            } else {
                                aiDialog.cancelAction()
                            }
                        }
                    }

                    QuietButton {
                        id: acceptButton
                        objectName: aiDialog.idPrefix + "Accept"
                        text: aiDialog.confirmingAccept
                              ? aiDialog.acceptConfirmText : aiDialog.acceptText
                        variant: aiDialog.confirmingAccept ? "danger" : "primary"
                        enabled: aiDialog.canAccept
                        Accessible.description: enabled ? "" : aiDialog.acceptDisabledReason
                        onClicked: {
                            if (aiDialog.confirmingAccept) {
                                aiDialog.confirmAccept()
                            } else {
                                aiDialog.accept()
                            }
                        }
                    }
                }
            }

            Item {
                width: parent.width
                height: theme.dvalue(32)
                visible: !aiDialog.bodyVisible

                Row {
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: theme.dvalue(8)

                    QuietButton {
                        id: resultExtraButton
                        objectName: aiDialog.idPrefix + "ResultExtraAction"
                        visible: aiDialog.extraActionText !== ""
                        text: aiDialog.extraActionText
                        enabled: aiDialog.extraActionEnabled
                        Accessible.description: enabled ? "" : aiDialog.extraActionDisabledReason
                        onClicked: aiDialog.extraActionRequested()
                    }

                    QuietButton {
                        id: resultCloseButton
                        objectName: aiDialog.idPrefix + "ResultClose"
                        text: qsTr("Close")
                        enabled: aiDialog.closeEnabled
                        Accessible.description: enabled ? "" : aiDialog.closeDisabledReason
                        onClicked: aiDialog.cancelAction()
                    }
                }
            }
        }

        // ---- error state ------------------------------------------------------------------
        Column {
            width: parent.width
            spacing: theme.dvalue(10)
            visible: aiDialog.errorVisible

            Loader {
                id: hintExtraLoader
                objectName: aiDialog.idPrefix + "HintExtra"
                width: parent.width
                active: aiDialog.errorVisible && aiDialog.hintExtraVisible
                        && aiDialog.confirmExtraComponent !== null
                visible: active
                sourceComponent: aiDialog.confirmExtraComponent
            }

            Label {
                objectName: aiDialog.idPrefix + "ErrorText"
                width: parent.width
                text: aiDialog.errorText
                color: aiDialog.errorIsHint ? theme.text : theme.dangerText
                font.pixelSize: theme.scaled(13)
                wrapMode: Text.WordWrap
            }

            TextEdit {
                id: rawEdit
                objectName: aiDialog.idPrefix + "Raw"
                visible: aiDialog.rawText !== ""
                width: parent.width
                height: Math.min(contentHeight, theme.dvalue(160))
                readOnly: true
                selectByMouse: true
                text: aiDialog.rawText
                color: theme.textMuted
                font.pixelSize: theme.scaled(12)
                wrapMode: TextEdit.Wrap
            }

            Item {
                width: parent.width
                height: theme.dvalue(32)

                QuietButton {
                    anchors.left: parent.left
                    anchors.verticalCenter: parent.verticalCenter
                    visible: aiDialog.rawText !== ""
                    objectName: aiDialog.idPrefix + "Copy"
                    text: aiDialog.copied ? qsTr("Copied") : qsTr("Copy")
                    onClicked: {
                        rawEdit.selectAll()
                        rawEdit.copy()
                        aiDialog.copied = true
                        copiedTimer.restart()
                        Accessible.announce(qsTr("Copied"))
                    }
                }

                QuietButton {
                    id: closeButton
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    objectName: aiDialog.idPrefix + "Close"
                    text: qsTr("Close")
                    enabled: aiDialog.closeEnabled
                    Accessible.description: enabled ? "" : aiDialog.closeDisabledReason
                    onClicked: aiDialog.cancelAction()
                }
            }
        }
    }
}
