import QtQuick
import QtQuick.Controls

AiReviewDialog {
    id: dumpDialog
    property var host
    property var journal
    idPrefix: "dump"
    heading: qsTr("Dump and sort")
    objectName: "dumpDialog"
    acceptText: qsTr("Accept")
    cancelText: qsTr("Cancel")
    bodyFocusTarget: treeBody.list

    function sync() {
        let state = { ready: false, hint: "", pending: false, sheet: null,
                      applying: false, error: "", raw: "" }
        try {
            state = JSON.parse(journal.dump_state)
        } catch (error) {
            state = { ready: false, hint: "", pending: false, sheet: null,
                      applying: false, error: "", raw: "" }
        }
        host.dumpState = state
        host.dumpReady = state.ready === true
        host.dumpHint = state.hint || ""

        if (state.sheet) {
            host.dumpGeneration = state.sheet.generation
            generation = state.sheet.generation
            treeBody.setLines(state.sheet.lines || [])
            totalCount = treeBody.lineCount
            selectedCount = treeBody.selectedCount
            confirmVisible = false
            busyVisible = false
            errorText = ""
            errorIsHint = false
            rawText = ""
            resultVisible = true
            bodyVisible = true
            if (!dumpDialog.opened) {
                dumpDialog.open()
            }
            dumpFocus.restart()
            return
        }

        treeBody.setLines([])
        totalCount = 0
        selectedCount = 0
        resultVisible = false
        bodyVisible = false
        confirmVisible = false
        busyVisible = state.pending === true
        busyText = qsTr("Sorting…")
        busyCancellable = true
        const message = state.error !== "" ? state.error
                                           : (!state.ready ? state.hint : "")
        errorText = message
        errorIsHint = state.error === "" && !state.ready
        rawText = state.raw || ""

        if (state.pending || message !== ""
                || (!state.ready && host.dumpRow >= 0)) {
            if (!dumpDialog.opened) {
                dumpDialog.open()
            }
            dumpFocus.restart()
            return
        }

        if (dumpDialog.opened) {
            dumpDialog.close()
        }
    }

    onAcceptRequested: {
        const indices = treeBody.acceptedIndices()
        if (indices.length === 0) {
            return
        }
        journal.accept_dump(generation, JSON.stringify(indices))
    }
    onCancelRequested: journal.reject_dump(dumpDialog.generation)

    Timer {
        id: dumpFocus
        interval: 50
        repeat: false
        onTriggered: {
            if (dumpDialog.opened) {
                dumpDialog.focusInitial()
            }
        }
    }

    TreeLineBody {
        id: treeBody
        width: parent.width
        theme: dumpDialog.theme
        listObjectName: "dumpList"
        checkObjectName: "dumpCheck"
        hitObjectName: "dumpCheckHit"
        onSelectionChanged: {
            dumpDialog.selectedCount = selectedCount
            dumpDialog.totalCount = lineCount
        }
        onAcceptRequested: dumpDialog.accept()
        onRejectRequested: dumpDialog.cancelAction()
    }
}
