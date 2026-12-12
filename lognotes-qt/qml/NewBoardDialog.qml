import QtQuick
import QtQuick.Controls

ThemedDialogBase {
    id: newBoardDialog
    property var host
    property var journal
    property bool fieldFocused: boardNameField.activeFocus

    function begin() {
        boardNameField.text = ""
        newBoardMessage.text = ""
        open()
    }

    function isPageName(name) {
        let names = []
        try {
            names = JSON.parse(journal.page_names)
        } catch (error) {
            names = []
        }
        const wanted = name.toLowerCase()
        for (let index = 0; index < names.length; index++) {
            if (names[index].toLowerCase() === wanted) return true
        }
        return false
    }

    function submit() {
        const name = boardNameField.text.trim()
        newBoardMessage.text = ""
        if (name === "") {
            newBoardMessage.text = qsTr("A board needs a name.")
            return
        }
        if (name.includes("[") || name.includes("]")
                || name.includes("\n") || name.includes("\r")) {
            newBoardMessage.text = qsTr("A board name cannot contain brackets or a line break.")
            return
        }
        if (/^\d{4}-\d{2}-\d{2}$/.test(name)) {
            newBoardMessage.text = qsTr("A date is a journal day, not a board.")
            return
        }
        const existing = host.boardNameFor(name)
        if (existing !== "") {
            journal.open_page(existing)
            close()
            return
        }
        if (isPageName(name)) {
            newBoardMessage.text = qsTr("It is already a page.")
            return
        }
        journal.create_board(name)
        close()
    }

    component QuietButton: QuietButtonBase {
        host: newBoardDialog.host
        theme: newBoardDialog.theme
    }

    component QuietField: QuietFieldBase {
        theme: newBoardDialog.theme
    }
    objectName: "newBoardDialog"
    title: qsTr("New board")
    modal: true
    width: 400

    contentItem: Column {
        width: 360
        spacing: theme.dvalue(10)

        Label {
            objectName: "newBoardCopy"
            width: parent.width
            text: qsTr("A board is a canvas. Its cards point at blocks that live on pages and days.")
            color: theme.textMuted
            font.pixelSize: theme.scaled(12)
            wrapMode: Text.WordWrap
        }

        QuietField {
            id: boardNameField
            objectName: "boardNameField"
            width: parent.width
            placeholderText: qsTr("Board name")
            onAccepted: newBoardDialog.submit()
            Keys.onEscapePressed: newBoardDialog.close()
        }

        Label {
            id: newBoardMessage
            objectName: "newBoardMessage"
            width: parent.width
            visible: text !== ""
            text: ""
            color: theme.dangerText
            font.pixelSize: theme.scaled(12)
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
                    objectName: "cancelNewBoard"
                    text: qsTr("Cancel")
                    onClicked: newBoardDialog.close()
                }

                QuietButton {
                    objectName: "createNewBoard"
                    text: qsTr("Create")
                    variant: "primary"
                    onClicked: newBoardDialog.submit()
                }
            }
        }
    }

    onOpened: boardNameField.forceActiveFocus()
}
