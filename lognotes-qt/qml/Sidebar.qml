import QtQuick
import QtQuick.Controls

// The sidebar: pinned destinations and theme around scrolling collections.
Rectangle {
    id: sidebar
    property var host
    property var journal
    property Theme theme

    // The collections are one Tab station; Up and Down move through both lists in visual order.
    function sidebarRowItems() {
        let rows = []
        for (let index = 0; index < favouritesRepeater.count; index++) {
            rows.push(favouritesRepeater.itemAt(index))
        }
        for (let index = 0; index < recentRepeater.count; index++) {
            rows.push(recentRepeater.itemAt(index))
        }
        return rows
    }

    function focusSidebarRow(from, step) {
        const rows = sidebar.sidebarRowItems()
        const at = rows.indexOf(from)
        if (at < 0) {
            return
        }
        const next = Math.max(0, Math.min(rows.length - 1, at + step))
        if (next !== at) {
            rows[next].forceActiveFocus()
        }
    }

    component QuietButton: QuietButtonBase {
        host: sidebar.host
        theme: sidebar.theme
    }
    objectName: "sidebar"
    visible: host.sidebarOpen
    width: 184
    color: theme.panel

    Rectangle {
        anchors.right: parent.right
        width: 1
        height: parent.height
        color: theme.rule
    }

    Column {
        id: sidebarNavigation
        anchors.top: parent.top
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.topMargin: 10
        anchors.leftMargin: 10
        anchors.rightMargin: 10
        spacing: theme.dvalue(2)

        QuietButton {
            objectName: "journalButton"
            width: parent.width
            height: 28
            activeFocusOnTab: true
            text: qsTr("Journal")
            variant: (journal.view === "journal" && !host.settingsOpen) ? "active" : "default"
            onClicked: host.goJournal()
        }

        Row {
            id: historyButtons
            width: parent.width
            height: 28
            spacing: theme.dvalue(2)

            QuietButton {
                objectName: "backButton"
                width: (historyButtons.width - historyButtons.spacing) / 2
                height: 28
                leftPadding: theme.dvalue(4)
                rightPadding: theme.dvalue(4)
                activeFocusOnTab: true
                text: qsTr("Back")
                enabled: host.canGoBack
                onClicked: host.goBack()
                ToolTip.visible: hovered
                ToolTip.delay: 600
                ToolTip.text: qsTr("Alt+Left")
            }

            QuietButton {
                objectName: "forwardButton"
                width: (historyButtons.width - historyButtons.spacing) / 2
                height: 28
                leftPadding: theme.dvalue(4)
                rightPadding: theme.dvalue(4)
                activeFocusOnTab: true
                text: qsTr("Forward")
                enabled: host.canGoForward
                onClicked: host.goForward()
                ToolTip.visible: hovered
                ToolTip.delay: 600
                ToolTip.text: qsTr("Alt+Right")
            }
        }

        QuietButton {
            objectName: "newBoardButton"
            width: parent.width
            height: 28
            activeFocusOnTab: true
            text: qsTr("New board")
            onClicked: host.openNewBoard()
        }

        QuietButton {
            objectName: "dateButton"
            width: parent.width
            height: 28
            activeFocusOnTab: true
            text: qsTr("Go to date")
            onClicked: host.openDatePopup(-1, "open")
        }

        Row {
            width: parent.width
            height: 28
            spacing: theme.dvalue(6)

            QuietButton {
                id: settingsButton
                objectName: "settingsButton"
                width: parent.width - (settingsWarningMarker.visible
                                       ? settingsWarningMarker.width + parent.spacing : 0)
                height: 28
                activeFocusOnTab: true
                text: qsTr("Settings")
                variant: host.settingsOpen ? "active" : "default"
                onClicked: host.openSettings()
            }

            Label {
                id: settingsWarningMarker
                objectName: "settingsWarningMarker"
                visible: journal.backup_warning !== ""
                width: 90
                height: 28
                text: qsTr("Backup check failed")
                color: theme.dangerText
                font.pixelSize: theme.scaled(10)
                wrapMode: Text.WordWrap
                verticalAlignment: Text.AlignVCenter
            }
        }
    }

    Rectangle {
        id: sidebarNavigationRule
        anchors.top: sidebarNavigation.bottom
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.topMargin: 8
        anchors.leftMargin: 10
        anchors.rightMargin: 10
        height: 1
        color: theme.rule
    }

    Flickable {
        id: sidebarCollections
        objectName: "sidebarCollections"
        anchors.top: sidebarNavigationRule.bottom
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: sidebarFooter.top
        anchors.margins: 10
        contentHeight: sidebarColumn.height
        clip: true

        ScrollBar.vertical: ScrollBar {
            objectName: "sidebarScrollBar"
            policy: ScrollBar.AsNeeded
        }

        Column {
            id: sidebarColumn
            width: parent.width
            spacing: theme.dvalue(2)

            Label {
                visible: host.sidebarFavourites.length === 0 && host.sidebarRecent.length === 0
                width: parent.width - 12
                x: 6
                topPadding: theme.dvalue(6)
                text: qsTr("Pages you open or star will appear here.")
                color: theme.textGhost
                font.pixelSize: theme.scaled(11)
                wrapMode: Text.WordWrap
            }

            Label {
                visible: host.sidebarFavourites.length > 0
                text: qsTr("Favourites")
                color: theme.textGhost
                font.pixelSize: theme.scaled(10)
                font.capitalization: Font.AllUppercase
                font.letterSpacing: 0.6
                leftPadding: theme.dvalue(6)
                topPadding: theme.dvalue(2)
                bottomPadding: theme.dvalue(2)
            }

            Repeater {
                id: favouritesRepeater
                model: host.sidebarFavourites

                delegate: Item {
                    id: favouriteRow
                    objectName: "sidebarRow"
                    width: sidebarColumn.width
                    height: 26
                    property bool hovered: false
                    property bool isActive: host.isCurrentPage(modelData)
                    property bool isBoard: host.isBoardName(modelData)
                    // One Tab station for both collections: the first favourite, or the first
                    // recent when Favourites is empty. Up/Down walk the rows; a row reached by
                    // arrow joins the chain while it holds focus so Tab leaves forward.
                    property string rowPage: modelData
                    activeFocusOnTab: activeFocus || index === 0
                    readonly property color focusRing: activeFocus ? theme.accent : "transparent"
                    onActiveFocusChanged: if (activeFocus) host.shellFocusTaken()

                    Accessible.role: Accessible.ListItem
                    Accessible.name: favouriteRow.isBoard
                                    ? qsTr("%1, board").arg(modelData) : modelData
                    Accessible.focusable: true
                    Accessible.selected: isActive

                    Keys.onPressed: (event) => {
                        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter
                                || event.key === Qt.Key_Space) {
                            host.openPage(modelData)
                            event.accepted = true
                        } else if (event.key === Qt.Key_Up) {
                            sidebar.focusSidebarRow(favouriteRow, -1)
                            event.accepted = true
                        } else if (event.key === Qt.Key_Down) {
                            sidebar.focusSidebarRow(favouriteRow, 1)
                            event.accepted = true
                        } else if (event.key === Qt.Key_Tab) {
                            themeButton.forceActiveFocus()
                            event.accepted = true
                        } else if (event.key === Qt.Key_Backtab) {
                            settingsButton.forceActiveFocus()
                            event.accepted = true
                        }
                    }

                    Rectangle {
                        anchors.fill: parent
                        radius: theme.dvalue(5)
                        color: parent.isActive || parent.hovered ? theme.hover : "transparent"
                        border.width: favouriteRow.activeFocus ? 2 : 0
                        border.color: theme.accent
                    }

                    Rectangle {
                        objectName: parent.isActive ? "activeSidebarRow" : ""
                        visible: parent.isActive
                        width: 2
                        height: 14
                        radius: theme.dvalue(1)
                        anchors.left: parent.left
                        anchors.verticalCenter: parent.verticalCenter
                        color: theme.accent
                    }

                    Label {
                        anchors.left: parent.left
                        anchors.leftMargin: 6
                        anchors.verticalCenter: parent.verticalCenter
                        text: "\u2605"
                        color: theme.warning
                        font.pixelSize: theme.scaled(10)
                    }

                    Label {
                        anchors.left: parent.left
                        anchors.leftMargin: 20
                        anchors.right: parent.right
                        anchors.rightMargin: 22
                        anchors.verticalCenter: parent.verticalCenter
                        text: modelData
                        color: theme.text
                        font.pixelSize: theme.scaled(12)
                        font.bold: parent.isActive
                        elide: Text.ElideRight
                    }

                    Label {
                        objectName: "boardMark:" + modelData
                        anchors.right: parent.right
                        anchors.rightMargin: 6
                        anchors.verticalCenter: parent.verticalCenter
                        text: favouriteRow.isBoard ? "▦" : ""
                        color: theme.textGhost
                        font.pixelSize: theme.scaled(10)
                        Accessible.ignored: true
                    }

                    MouseArea {
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onEntered: parent.hovered = true
                        onExited: parent.hovered = false
                        onClicked: {
                            favouriteRow.forceActiveFocus()
                            host.openPage(modelData)
                        }
                    }
                }
            }

            Label {
                visible: host.sidebarRecent.length > 0
                text: qsTr("Recent")
                color: theme.textGhost
                font.pixelSize: theme.scaled(10)
                font.capitalization: Font.AllUppercase
                font.letterSpacing: 0.6
                leftPadding: theme.dvalue(6)
                topPadding: theme.dvalue(12)
                bottomPadding: theme.dvalue(2)
            }

            Repeater {
                id: recentRepeater
                model: host.sidebarRecent

                delegate: Item {
                    id: recentRow
                    objectName: "sidebarRow"
                    width: sidebarColumn.width
                    height: 26
                    property bool hovered: false
                    property bool isActive: host.isCurrentPage(modelData)
                    property bool isBoard: host.isBoardName(modelData)
                    // The recent list is the station only when Favourites has no rows; a row
                    // reached by arrow joins the chain while it holds focus.
                    property string rowPage: modelData
                    activeFocusOnTab: activeFocus
                                       || (index === 0 && host.sidebarFavourites.length === 0)
                    readonly property color focusRing: activeFocus ? theme.accent : "transparent"
                    onActiveFocusChanged: if (activeFocus) host.shellFocusTaken()

                    Accessible.role: Accessible.ListItem
                    Accessible.name: recentRow.isBoard
                                    ? qsTr("%1, board").arg(modelData) : modelData
                    Accessible.focusable: true
                    Accessible.selected: isActive

                    Keys.onPressed: (event) => {
                        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter
                                || event.key === Qt.Key_Space) {
                            host.openPage(modelData)
                            event.accepted = true
                        } else if (event.key === Qt.Key_Up) {
                            sidebar.focusSidebarRow(recentRow, -1)
                            event.accepted = true
                        } else if (event.key === Qt.Key_Down) {
                            sidebar.focusSidebarRow(recentRow, 1)
                            event.accepted = true
                        } else if (event.key === Qt.Key_Tab) {
                            themeButton.forceActiveFocus()
                            event.accepted = true
                        } else if (event.key === Qt.Key_Backtab) {
                            settingsButton.forceActiveFocus()
                            event.accepted = true
                        }
                    }

                    Rectangle {
                        anchors.fill: parent
                        radius: theme.dvalue(5)
                        color: parent.isActive || parent.hovered ? theme.hover : "transparent"
                        border.width: recentRow.activeFocus ? 2 : 0
                        border.color: theme.accent
                    }

                    Rectangle {
                        objectName: parent.isActive ? "activeSidebarRow" : ""
                        visible: parent.isActive
                        width: 2
                        height: 14
                        radius: theme.dvalue(1)
                        anchors.left: parent.left
                        anchors.verticalCenter: parent.verticalCenter
                        color: theme.accent
                    }

                    Label {
                        anchors.left: parent.left
                        anchors.leftMargin: 8
                        anchors.right: parent.right
                        anchors.rightMargin: 22
                        anchors.verticalCenter: parent.verticalCenter
                        text: modelData
                        color: theme.text
                        font.pixelSize: theme.scaled(12)
                        font.bold: parent.isActive
                        elide: Text.ElideRight
                    }

                    Label {
                        objectName: "boardMark:" + modelData
                        anchors.right: parent.right
                        anchors.rightMargin: 6
                        anchors.verticalCenter: parent.verticalCenter
                        text: recentRow.isBoard ? "▦" : ""
                        color: theme.textGhost
                        font.pixelSize: theme.scaled(10)
                        Accessible.ignored: true
                    }

                    MouseArea {
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onEntered: parent.hovered = true
                        onExited: parent.hovered = false
                        onClicked: {
                            recentRow.forceActiveFocus()
                            host.openPage(modelData)
                        }
                    }
                }
            }
        }
    }

    Item {
        id: sidebarFooter
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        height: 44

        Rectangle {
            anchors.top: parent.top
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.leftMargin: 10
            anchors.rightMargin: 10
            height: 1
            color: theme.rule
        }

        QuietButton {
            id: themeButton
            objectName: "themeButton"
            anchors.left: parent.left
            anchors.leftMargin: 10
            anchors.right: parent.right
            anchors.rightMargin: 10
            anchors.verticalCenter: parent.verticalCenter
            height: 28
            activeFocusOnTab: true
            text: (host.darkTheme ? qsTr("\u2600") : qsTr("\u263e")) + "  "
                  + (host.activeTheme.name || qsTr("Light"))
            Accessible.name: qsTr("Theme: %1").arg(host.activeTheme.name || qsTr("Light"))
            onClicked: host.toggleThemePicker()
        }
    }
}
