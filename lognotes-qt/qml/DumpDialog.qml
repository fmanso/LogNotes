import QtQuick
import QtQuick.Controls

ThemedDialogBase {
    id: dumpDialog
    property var host
    property var journal
    property bool fieldFocused: dumpRaw.activeFocus

    ListModel {
        id: dumpModel
    }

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
            const checked = {}
            dumpModel.clear()
            for (let i = 0; i < state.sheet.lines.length; i++) {
                dumpModel.append(state.sheet.lines[i])
                checked[i] = true
            }
            host.dumpChecked = checked
            dumpList.currentIndex = dumpModel.count > 0 ? 0 : -1
            if (!dumpDialog.opened) {
                dumpDialog.open()
            }
            dumpFocus.restart()
            return
        }

        if (state.pending || state.error !== ""
                || (!host.dumpReady && host.dumpRow >= 0)) {
            if (!dumpDialog.opened) {
                dumpDialog.open()
            }
            return
        }

        if (dumpDialog.opened) {
            dumpDialog.close()
        }
    }

    component QuietButton: QuietButtonBase {
        host: dumpDialog.host
        theme: dumpDialog.theme
    }
    objectName: "dumpDialog"
    title: qsTr("Dump and sort")
    width: 560
    focus: true
    closePolicy: Popup.NoAutoClose

    function selectionCount() {
        let count = 0
        for (let i = 0; i < dumpModel.count; i++) {
            if (host.dumpChecked[i]) {
                count += 1
            }
        }
        return count
    }

    function toggle(index) {
        const value = !host.dumpChecked[index]
        let next = Object.assign({}, host.dumpChecked)
        next[index] = value
        if (!value) {
            const depth = dumpModel.get(index).depth
            for (let i = index + 1; i < dumpModel.count; i++) {
                if (dumpModel.get(i).depth <= depth) {
                    break
                }
                next[i] = false
            }
        }
        host.dumpChecked = next
    }

    function acceptedIndices() {
        let out = []
        for (let i = 0; i < dumpModel.count; i++) {
            if (host.dumpChecked[i]) {
                out.push(i)
            }
        }
        return out
    }

    function accept() {
        const indices = acceptedIndices()
        if (indices.length === 0) {
            return
        }
        journal.accept_dump(host.dumpGeneration, JSON.stringify(indices))
    }

    function reject() {
        journal.reject_dump(host.dumpGeneration)
    }

    onOpened: dumpFocus.restart()

    Timer {
        id: dumpFocus
        interval: 50
        repeat: false
        onTriggered: {
            if (host.dumpState.sheet) {
                dumpList.forceActiveFocus()
            } else {
                dumpContent.forceActiveFocus()
            }
        }
    }

    contentItem: Column {
        id: dumpContent
        width: 532
        spacing: theme.dvalue(10)
        focus: true

        Keys.onEscapePressed: dumpDialog.reject()
        Keys.onUpPressed: {
            if (host.dumpState.sheet) {
                dumpList.decrementCurrentIndex()
            }
        }
        Keys.onDownPressed: {
            if (host.dumpState.sheet) {
                dumpList.incrementCurrentIndex()
            }
        }
        Keys.onReturnPressed: {
            if (host.dumpState.sheet) {
                dumpDialog.accept()
            }
        }
        Keys.onSpacePressed: {
            if (host.dumpState.sheet && dumpList.currentIndex >= 0) {
                dumpDialog.toggle(dumpList.currentIndex)
            }
        }

        Column {
            width: parent.width
            spacing: theme.dvalue(10)
            visible: host.dumpState.pending

            Label {
                text: qsTr("Sorting…")
                color: theme.text
                font.pixelSize: theme.scaled(13)
            }

            Item {
                width: parent.width
                height: 32

                QuietButton {
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    objectName: "dumpCancelPending"
                    text: qsTr("Cancel")
                    onClicked: dumpDialog.reject()
                }
            }
        }

        Column {
            width: parent.width
            spacing: theme.dvalue(8)
            visible: host.dumpState.sheet !== null

            ListView {
                id: dumpList
                objectName: "dumpList"
                width: parent.width
                height: Math.min(contentHeight, 380)
                clip: true
                focus: true
                model: dumpModel

                Keys.onPressed: (event) => {
                    if (event.key === Qt.Key_Space) {
                        if (dumpList.currentIndex >= 0) {
                            dumpDialog.toggle(dumpList.currentIndex)
                        }
                        event.accepted = true
                    } else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                        dumpDialog.accept()
                        event.accepted = true
                    } else if (event.key === Qt.Key_Escape) {
                        dumpDialog.reject()
                        event.accepted = true
                    }
                }

                delegate: Item {
                    id: dumpRow
                    width: dumpList.width
                    height: 30

                    Accessible.role: Accessible.ListItem
                    Accessible.name: model.text
                    Accessible.selectable: true
                    Accessible.selected: host.dumpChecked[index] === true

                    Rectangle {
                        id: dumpCheck
                        objectName: "dumpCheck"
                        x: 4 + model.depth * 18
                        anchors.verticalCenter: parent.verticalCenter
                        width: 16
                        height: 16
                        radius: theme.dvalue(3)
                        color: host.dumpChecked[index] ? theme.accent : "transparent"
                        border.color: host.dumpChecked[index] ? theme.accent : theme.border

                        Accessible.role: Accessible.CheckBox
                        Accessible.name: qsTr("Select %1").arg(model.text)
                        Accessible.checkable: true
                        Accessible.checked: host.dumpChecked[index] === true

                        Label {
                            anchors.centerIn: parent
                            visible: host.dumpChecked[index] === true
                            text: "\u2713"
                            color: theme.page
                            font.pixelSize: theme.scaled(11)
                        }
                    }

                    // The 24x24 target around the 16x16 box. It ends 4 DIP before the row's text,
                    // so growing it does not take the press that belongs to the label.
                    Item {
                        objectName: "dumpCheckHit"
                        anchors.centerIn: dumpCheck
                        width: 24
                        height: 24

                        TapHandler {
                            onTapped: dumpDialog.toggle(index)
                        }
                    }

                    Row {
                        id: dumpLine
                        x: dumpCheck.x + 24
                        width: parent.width - x - 8
                        spacing: theme.dvalue(8)
                        anchors.verticalCenter: parent.verticalCenter

                        Label {
                            width: dumpLine.width
                                   - (dumpMarker.visible ? dumpMarker.width + dumpLine.spacing : 0)
                                   - (dumpSchedule.visible ? dumpSchedule.width + dumpLine.spacing : 0)
                            text: model.text
                            color: theme.text
                            font.pixelSize: theme.scaled(13)
                            elide: Text.ElideRight
                        }

                        Label {
                            id: dumpMarker
                            visible: model.marker !== ""
                            width: 40
                            text: model.marker
                            color: theme.accent
                            font.pixelSize: theme.scaled(11)
                            font.bold: true
                        }

                        Label {
                            id: dumpSchedule
                            visible: model.scheduled !== ""
                            width: 82
                            text: model.scheduled
                            color: theme.textMuted
                            font.pixelSize: theme.scaled(11)
                        }
                    }
                }
            }

            Item {
                width: parent.width
                height: 32

                Label {
                    anchors.left: parent.left
                    anchors.verticalCenter: parent.verticalCenter
                    objectName: "dumpCount"
                    text: qsTr("%1 of %2 selected")
                          .arg(dumpDialog.selectionCount())
                          .arg(dumpModel.count)
                    color: theme.textMuted
                    font.pixelSize: theme.scaled(12)
                }

                Row {
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: theme.dvalue(8)

                    QuietButton {
                        objectName: "dumpCancel"
                        text: qsTr("Cancel")
                        onClicked: dumpDialog.reject()
                    }

                    QuietButton {
                        objectName: "dumpAccept"
                        text: qsTr("Accept")
                        variant: "primary"
                        enabled: dumpDialog.selectionCount() > 0
                        onClicked: dumpDialog.accept()
                    }
                }
            }
        }

        Column {
            width: parent.width
            spacing: theme.dvalue(10)
            visible: host.dumpState.error !== "" || !host.dumpReady

            Label {
                width: parent.width
                text: host.dumpState.error !== ""
                      ? host.dumpState.error
                      : host.dumpHint
                color: theme.text
                font.pixelSize: theme.scaled(13)
                wrapMode: Text.WordWrap
            }

            TextEdit {
                id: dumpRaw
                visible: host.dumpState.raw !== ""
                width: parent.width
                height: Math.min(contentHeight, 160)
                readOnly: true
                selectByMouse: true
                text: host.dumpState.raw
                color: theme.textMuted
                font.pixelSize: theme.scaled(12)
                wrapMode: TextEdit.Wrap
            }

            Item {
                width: parent.width
                height: 32

                QuietButton {
                    anchors.left: parent.left
                    anchors.verticalCenter: parent.verticalCenter
                    visible: host.dumpState.raw !== ""
                    objectName: "dumpCopy"
                    text: qsTr("Copy")
                    onClicked: {
                        dumpRaw.selectAll()
                        dumpRaw.copy()
                    }
                }

                QuietButton {
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    objectName: "dumpClose"
                    text: qsTr("Close")
                    onClicked: dumpDialog.reject()
                }
            }
        }
    }
}
