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
    readonly property bool digestAvailable: host && host.projectDigestAvailable
                                            ? host.projectDigestAvailable() : false
    readonly property bool digestEligible: journal.view === "page"
                                           && !host.isDateName(journal.page_name || "")
    objectName: "pageHeader"
    visible: host.namedPageHeaderVisible
    height: 44
    color: "transparent"

    Label {
        id: pageHeading
        objectName: "pageHeading"
        anchors.left: parent.left
        anchors.right: digestControls.visible ? digestControls.left : favouriteStar.left
        anchors.verticalCenter: parent.verticalCenter
        text: journal.page_name
        color: theme.text
        font.family: host.noteFont
        font.pixelSize: theme.scaled(22)
        font.bold: true
        elide: Text.ElideRight
    }

    Row {
        id: digestControls
        objectName: "projectDigestControls"
        visible: pageHeader.digestAvailable && pageHeader.digestEligible
        anchors.right: favouriteStar.left
        anchors.rightMargin: visible ? theme.dvalue(8) : 0
        anchors.verticalCenter: parent.verticalCenter
        spacing: theme.dvalue(4)

        QuietButton {
            id: digestRefreshButton
            objectName: "projectDigestRefreshButton"
            height: 28
            text: qsTr("Refresh digest")
            activeFocusOnTab: true
            Accessible.name: qsTr("Refresh digest")
            Accessible.description: qsTr("With AI. Updates this page's digest from linked journal entries.")
            onClicked: pageHeader.host.startProjectDigest(journal.page_name, false, digestRefreshButton)
        }

        QuietButton {
            id: digestMenuButton
            objectName: "projectDigestMenuButton"
            width: 28
            height: 28
            text: "\u25BE"
            activeFocusOnTab: true
            Accessible.name: qsTr("Digest actions for %1").arg(journal.page_name || "")
            Accessible.description: qsTr("Scheduled refresh and full re-synthesis")
            onClicked: digestMenu.open()
        }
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

    ProjectDigestMenu {
        id: digestMenu
        host: pageHeader.host
        theme: pageHeader.theme
        parent: digestMenuButton
        optedIn: pageHeader.host.projectDigestOptedIn
                  ? pageHeader.host.projectDigestOptedIn(journal.page_name || "") : false
        onRefreshRequested: pageHeader.host.startProjectDigest(
                                journal.page_name, false, digestRefreshButton)
        onFullRequested: pageHeader.host.startProjectDigest(
                             journal.page_name, true, digestRefreshButton)
        onOptInRequested: pageHeader.host.toggleDigestOptIn(
                              journal.page_name, !digestMenu.optedIn)
    }
}
