import QtQuick
import QtQuick.Controls

Rectangle {
    id: pageHeader
    property var host
    property var journal
    property Theme theme
    property alias menuButton: pageMenuButton

    component QuietButton: QuietButtonBase {
        host: pageHeader.host
        theme: pageHeader.theme
    }
    objectName: "pageHeader"
    visible: host.namedPageHeaderVisible
    height: 44
    color: "transparent"

    Label {
        id: pageHeading
        objectName: "pageHeading"
        anchors.left: parent.left
        anchors.right: favouriteStar.left
        anchors.verticalCenter: parent.verticalCenter
        text: journal.page_name
        color: theme.text
        font.family: host.noteFont
        font.pixelSize: theme.scaled(22)
        font.bold: true
        elide: Text.ElideRight
    }

    Item {
        id: favouriteStar
        objectName: "favouriteStar"
        width: 32
        height: 32
        anchors.right: pageMenuButton.left
        anchors.verticalCenter: parent.verticalCenter
        activeFocusOnTab: true
        readonly property color focusRing: activeFocus ? theme.accent : "transparent"
        onActiveFocusChanged: if (activeFocus) host.shellFocusTaken()

        Accessible.role: Accessible.Button
        Accessible.name: journal.page_favourite
                         ? qsTr("Unstar %1").arg(journal.page_name)
                         : qsTr("Star %1").arg(journal.page_name)

        function activate() {
            journal.toggle_favourite(journal.page_name, !journal.page_favourite)
        }

        Keys.onPressed: (event) => {
            if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter
                    || event.key === Qt.Key_Space) {
                favouriteStar.activate()
                event.accepted = true
            }
        }

        Rectangle {
            anchors.fill: parent
            radius: theme.dvalue(6)
            color: "transparent"
            border.width: favouriteStar.activeFocus ? 2 : 0
            border.color: theme.accent
        }

        Label {
            anchors.centerIn: parent
            text: journal.page_favourite ? "\u2605" : "\u2606"
            color: journal.page_favourite ? theme.warning : theme.textGhost
            font.pixelSize: theme.scaled(18)
        }

        MouseArea {
            anchors.fill: parent
            cursorShape: Qt.PointingHandCursor
            onClicked: {
                favouriteStar.forceActiveFocus()
                favouriteStar.activate()
            }
        }
    }

    QuietButton {
        id: pageMenuButton
        objectName: "pageMenuButton"
        text: qsTr("…")
        height: 28
        activeFocusOnTab: true
        Accessible.name: qsTr("Page actions")
        anchors.right: boardBlockButton.visible ? boardBlockButton.left : parent.right
        anchors.rightMargin: boardBlockButton.visible ? 10 : 0
        anchors.verticalCenter: parent.verticalCenter
        onClicked: {
            host.pageActionName = journal.page_name
            pageMenu.open()
        }
    }

    QuietButton {
        id: boardBlockButton
        objectName: "boardBlockButton"
        text: qsTr("Block +")
        height: 28
        activeFocusOnTab: true
        visible: journal.view === "board"
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        onClicked: journal.board_begin_pick()
    }
}
