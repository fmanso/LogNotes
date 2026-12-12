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
        font.pixelSize: 22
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
            radius: 6
            color: "transparent"
            border.width: favouriteStar.activeFocus ? 2 : 0
            border.color: theme.accent
        }

        Label {
            anchors.centerIn: parent
            text: journal.page_favourite ? "\u2605" : "\u2606"
            color: journal.page_favourite ? theme.warning : theme.textGhost
            font.pixelSize: 18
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
        anchors.right: viewSwitch.left
        anchors.rightMargin: 10
        anchors.verticalCenter: parent.verticalCenter
        onClicked: {
            host.pageActionName = journal.page_name
            pageMenu.open()
        }
    }

    Row {
        id: viewSwitch
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        spacing: 6

        QuietButton {
            objectName: "outlineButton"
            text: qsTr("Outline")
            height: 28
            activeFocusOnTab: true
            Accessible.name: qsTr("Outline view")
            variant: journal.view === "board" ? "default" : "active"
            onClicked: {
                if (journal.view !== "page") {
                    host.leaveView(function () {
                        host.rebuilding = true
                        journal.show_outline(journal.page_name)
                    })
                }
            }
        }

        QuietButton {
            objectName: "boardButton"
            text: qsTr("Board")
            height: 28
            activeFocusOnTab: true
            Accessible.name: qsTr("Board view")
            variant: journal.view === "board" ? "active" : "default"
            onClicked: {
                if (journal.view !== "board") {
                    host.leaveView(function () {
                        host.rebuilding = true
                        journal.open_board(journal.page_name)
                    })
                }
            }
        }

        QuietButton {
            objectName: "boardBlockButton"
            text: qsTr("Block +")
            height: 28
            activeFocusOnTab: true
            visible: journal.view === "board"
            onClicked: journal.board_begin_pick()
        }
    }
}
