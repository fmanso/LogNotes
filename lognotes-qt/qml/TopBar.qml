import QtQuick
import QtQuick.Controls

// ---- the shell: a bar across the top, the sidebar under it -------------------------------
Rectangle {
    id: topBar
    property var host
    property var journal
    property Theme theme

    property alias field: searchField
    property alias fieldBox: searchFieldBox

    Timer {
        id: searchDebounce
        interval: 120
        onTriggered: {
            journal.search(searchField.text.trim())
            if (searchField.text.trim() !== "") {
                host.searchOpen = true
            } else {
                host.searchOpen = false
            }
        }
    }

    component WindowControl: WindowControlBase {
        host: topBar.host
        theme: topBar.theme
    }

    component QuietButton: QuietButtonBase {
        host: topBar.host
        theme: topBar.theme
    }
    anchors.top: parent.top
    anchors.left: parent.left
    anchors.right: parent.right
    height: 48
    color: theme.panel

    Rectangle {
        anchors.bottom: parent.bottom
        width: parent.width
        height: 1
        color: theme.rule
    }

    QuietButton {
        id: sidebarButton
        objectName: "sidebarButton"
        anchors.left: parent.left
        anchors.leftMargin: 8
        anchors.verticalCenter: parent.verticalCenter
        text: host.sidebarOpen ? qsTr("\u2039") : qsTr("\u203a")
        width: 28
        height: 28
        leftPadding: theme.dvalue(0)
        rightPadding: theme.dvalue(0)
        Accessible.name: host.sidebarOpen ? qsTr("Hide sidebar") : qsTr("Show sidebar")
        onClicked: host.sidebarOpen = !host.sidebarOpen
    }

    Label {
        id: brand
        anchors.left: sidebarButton.right
        anchors.leftMargin: 10
        anchors.verticalCenter: parent.verticalCenter
        text: qsTr("LogNotes")
        color: theme.text
        font.pixelSize: theme.scaled(14)
        font.bold: true
    }

    Row {
        id: windowControls
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        visible: host.customChrome
        spacing: theme.dvalue(0)

        WindowControl {
            objectName: "minimizeButton"
            kind: "minimize"
            onClicked: host.showMinimized()
        }

        WindowControl {
            objectName: "maximizeButton"
            kind: host.visibility === Window.Maximized ? "restore" : "maximize"
            onClicked: host.visibility === Window.Maximized ? host.showNormal() : host.showMaximized()
        }

        WindowControl {
            objectName: "closeButton"
            kind: "close"
            onClicked: host.close()
        }
    }

    // The search field: typing in it opens the results just below.
    Rectangle {
        id: searchFieldBox
        objectName: "searchFieldBox"
        anchors.left: brand.right
        anchors.leftMargin: 18
        anchors.right: host.customChrome ? windowControls.left : parent.right
        anchors.rightMargin: 14
        anchors.verticalCenter: parent.verticalCenter
        height: 28
        radius: theme.dvalue(14)
        color: theme.page
        border.color: searchField.activeFocus ? theme.accent : theme.border
        clip: true

        TextInput {
            id: searchField
            objectName: "searchField"
            anchors.fill: parent
            anchors.leftMargin: 12
            anchors.rightMargin: 12
            verticalAlignment: TextInput.AlignVCenter
            color: theme.text
            font.pixelSize: theme.scaled(13)
            selectByMouse: true
            activeFocusOnTab: true
            Accessible.role: Accessible.EditableText
            Accessible.name: qsTr("Search pages and notes")
            Accessible.description: qsTr("Type to search pages and blocks")
            onTextChanged: searchDebounce.restart()
            onActiveFocusChanged: {
                if (!activeFocus) {
                    host.searchOpen = false
                }
            }

            Keys.onPressed: (event) => {
                if (event.key === Qt.Key_Down) {
                    host.searchMove(1)
                    event.accepted = true
                } else if (event.key === Qt.Key_Up) {
                    host.searchMove(-1)
                    event.accepted = true
                } else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                    if (event.modifiers & Qt.ControlModifier) {
                        host.openAllResults()
                        event.accepted = true
                    } else if (host.searchOpen) {
                        host.searchActivate(host.searchSelected)
                        event.accepted = true
                    }
                } else if (event.key === Qt.Key_Escape) {
                    host.searchOpen = false
                    searchField.text = ""
                    event.accepted = true
                }
            }
        }

        // A plain TextInput has no placeholder, so the hint is its own label underneath it.
        Label {
            objectName: "searchPlaceholder"
            anchors.left: parent.left
            anchors.leftMargin: 12
            anchors.verticalCenter: parent.verticalCenter
            visible: searchField.text === ""
            text: qsTr("Search pages and notes…")
            color: theme.textGhost
            font.pixelSize: theme.scaled(13)
        }
    }
}
