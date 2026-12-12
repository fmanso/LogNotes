import QtQuick
import QtQuick.Controls

Dialog {
    id: blockPicker
    property var host
    property var journal
    property bool fieldFocused: pickerField.activeFocus

    ListModel {
        id: pickerModel
    }

    function openFor(request) {
        if (request === "") {
            return
        }
        let parsed = { mode: "add", elementId: "" }
        try {
            parsed = JSON.parse(request)
        } catch (error) {
            return
        }
        host.pickerMode = parsed.mode === "relink" ? "relink" : "add"
        host.pickerElement = parsed.elementId || ""
        pickerModel.clear()
        pickerField.text = ""
        open()
        pickerField.forceActiveFocus()
    }

    function offerHits(hits) {
        if (!visible) {
            return
        }
        pickerModel.clear()
        for (const hit of hits) {
            if (hit.kind === "block") {
                pickerModel.append(hit)
            }
        }
    }
    objectName: "blockPicker"
    title: host.pickerMode === "relink" ? qsTr("Relink block") : qsTr("Add a block")
    modal: true
    anchors.centerIn: parent
    width: 420
    padding: 18

    onClosed: journal.board_clear_pick()

    contentItem: Column {
        spacing: theme.dvalue(12)

        TextField {
            id: pickerField
            objectName: "pickerField"
            width: parent.width
            placeholderText: qsTr("Search blocks")
            onTextChanged: pickerSearch.restart()
            onAccepted: {
                if (pickerModel.count > 0) {
                    host.choosePickerBlock(pickerModel.get(0).blockId)
                }
            }
        }

        ListView {
            width: parent.width
            height: 260
            clip: true
            model: pickerModel
            delegate: ItemDelegate {
                objectName: "pickerHit"
                width: ListView.view.width
                text: model.title
                onClicked: host.choosePickerBlock(model.blockId)
            }
        }
    }

    Timer {
        id: pickerSearch
        interval: 120
        onTriggered: {
            const query = pickerField.text.trim()
            if (query !== "") {
                journal.search(query)
            } else {
                pickerModel.clear()
            }
        }
    }
}
