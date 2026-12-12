import QtQuick
import QtQuick.Controls

// The theme picker, anchored above the sidebar foot it opens from: a filter, the themes with a
// preview of their own colours in the font picker's style, and New theme. Opened from the footer
// button, Settings' Theme row, and Ctrl+Shift+T alike.
Rectangle {
    property var host
    property var journal
    property Theme theme

    component QuietButton: QuietButtonBase {
        host: themePickerPanel.host
        theme: themePickerPanel.theme
    }
    component QuietField: QuietFieldBase {
        theme: themePickerPanel.theme
    }

    function fillThemes() {
        themePickerModel.clear()
        const query = themeFilter.text.trim().toLowerCase()
        for (let index = 0; index < host.themeList.length; index++) {
            const entry = host.themeList[index]
            if (query !== "" && entry.name.toLowerCase().indexOf(query) < 0
                    && entry.id.toLowerCase().indexOf(query) < 0) {
                continue
            }
            let baseName = qsTr("Light")
            for (let baseIndex = 0; baseIndex < host.themeList.length; baseIndex++) {
                if (host.themeList[baseIndex].id === entry.base) {
                    baseName = host.themeList[baseIndex].name
                    break
                }
            }
            const detail = entry.builtin
                    ? qsTr("Built in · %1").arg(host.densityLabel(entry.density))
                    : qsTr("%1 based · %2").arg(baseName)
                             .arg(host.densityLabel(entry.density))
            themePickerModel.append({
                "id": entry.id,
                "name": entry.name,
                "detail": detail,
                "builtin": entry.builtin,
                "page": entry.tokens.page,
                "panel": entry.tokens.panel,
                "border": entry.tokens.border,
                "accent": entry.tokens.accent,
                "text": entry.tokens.text
            })
        }
        themeListView.currentIndex = themePickerModel.count > 0 ? 0 : -1
    }

    function openPicker() {
        themeFilter.text = ""
        fillThemes()
        themeFilter.forceActiveFocus()
    }

    id: themePickerPanel
    objectName: "themePickerPanel"
    visible: host.themePickerOpen
    z: 40
    x: 10
    anchors.bottom: parent.bottom
    anchors.bottomMargin: theme.dvalue(52)
    width: 340
    height: themePickerColumn.implicitHeight + theme.dvalue(24)
    color: theme.page
    border.color: theme.border
    radius: theme.dvalue(10)
    clip: true


    Column {
        id: themePickerColumn
        x: theme.dvalue(14)
        y: theme.dvalue(12)
        width: parent.width - theme.dvalue(28)
        spacing: theme.dvalue(10)

        Label {
            text: qsTr("Theme")
            color: theme.text
            font.pixelSize: theme.scaled(15)
            font.bold: true
        }

        QuietField {
            id: themeFilter
            objectName: "themeFilter"
            width: parent.width
            placeholderText: qsTr("Search themes…")
            onTextChanged: fillThemes()
            onAccepted: {
                if (themeListView.currentIndex >= 0 && themePickerModel.count > 0) {
                    journal.apply_theme(themePickerModel.get(themeListView.currentIndex).id)
                    host.themePickerOpen = false
                }
            }
            Keys.onDownPressed: {
                if (themePickerModel.count > 0) {
                    themeListView.currentIndex = Math.min(themeListView.currentIndex + 1,
                                                          themePickerModel.count - 1)
                }
            }
            Keys.onUpPressed: {
                if (themePickerModel.count > 0) {
                    themeListView.currentIndex = Math.max(themeListView.currentIndex - 1, 0)
                }
            }
            Keys.onEscapePressed: host.themePickerOpen = false
        }

        Rectangle {
            width: parent.width
            height: Math.max(theme.dvalue(46), Math.min(theme.dvalue(300),
                    themePickerModel.count * theme.dvalue(46)))
            color: theme.page
            border.color: theme.rule
            radius: theme.dvalue(8)
            clip: true

            ListView {
                id: themeListView
                objectName: "themeListView"
                anchors.fill: parent
                anchors.margins: theme.dvalue(4)
                clip: true
                model: themePickerModel
                ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
                currentIndex: -1

                delegate: Item {
                    id: delegateItem
                    objectName: "themeRow"
                    width: themeListView.width
                    height: theme.dvalue(46)
                    property bool hovered: false
                    readonly property string themeId: model.id

                    HoverHandler {
                        onHoveredChanged: parent.hovered = hovered
                    }

                    Rectangle {
                        anchors.fill: parent
                        color: model.id === journal.theme || parent.hovered
                               ? theme.hover : "transparent"
                        radius: theme.dvalue(6)
                    }

                    Rectangle {
                        width: theme.dvalue(3)
                        height: parent.height - theme.dvalue(12)
                        anchors.left: parent.left
                        anchors.verticalCenter: parent.verticalCenter
                        radius: theme.dvalue(1)
                        color: model.id === journal.theme ? theme.accent : "transparent"
                    }

                    Rectangle {
                        objectName: "themeRowPreview"
                        x: theme.dvalue(12)
                        anchors.verticalCenter: parent.verticalCenter
                        width: theme.dvalue(44)
                        height: theme.dvalue(28)
                        color: model.page
                        border.color: model.border
                        radius: theme.dvalue(6)
                        clip: true

                        Rectangle {
                            anchors.top: parent.top
                            anchors.right: parent.right
                            anchors.bottom: parent.bottom
                            width: parent.width * 0.42
                            color: model.panel
                        }

                        Rectangle {
                            anchors.left: parent.left
                            anchors.bottom: parent.bottom
                            width: parent.width
                            height: theme.dvalue(4)
                            color: model.accent
                        }

                        Label {
                            anchors.centerIn: parent
                            text: qsTr("Aa")
                            color: model.text
                            font.pixelSize: theme.scaled(12)
                            font.bold: true
                        }
                    }

                    Column {
                        anchors.left: parent.left
                        anchors.leftMargin: theme.dvalue(66)
                        anchors.right: editThemeButton.visible ? editThemeButton.left : parent.right
                        anchors.rightMargin: theme.dvalue(10)
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: theme.dvalue(1)

                        Label {
                            objectName: "themeRowName"
                            width: parent.width
                            text: model.name
                            color: theme.text
                            font.pixelSize: theme.scaled(13)
                            elide: Text.ElideRight
                        }

                        Label {
                            objectName: "themeRowDetail"
                            width: parent.width
                            text: model.detail
                            color: theme.textFaint
                            font.pixelSize: theme.scaled(10)
                            elide: Text.ElideRight
                        }
                    }

                    MouseArea {
                        anchors.fill: parent
                        onClicked: {
                            themeListView.currentIndex = index
                            journal.apply_theme(model.id)
                            host.themePickerOpen = false
                        }
                    }

                    QuietButton {
                        id: editThemeButton
                        objectName: "themeEditButton"
                        visible: !model.builtin
                        anchors.right: parent.right
                        anchors.rightMargin: theme.dvalue(8)
                        anchors.verticalCenter: parent.verticalCenter
                        text: qsTr("Edit")
                        onClicked: host.openThemeEditor(delegateItem.themeId)
                    }
                }

                Label {
                    anchors.centerIn: parent
                    visible: themePickerModel.count === 0
                    text: qsTr("No themes match.")
                    color: theme.textFaint
                    font.pixelSize: theme.scaled(12)
                }
            }
        }

        Item {
            width: parent.width
            height: theme.dvalue(32)

            QuietButton {
                objectName: "newThemeButton"
                anchors.left: parent.left
                text: qsTr("New theme")
                onClicked: host.openThemeEditorNew()
            }

            QuietButton {
                objectName: "closeThemePicker"
                anchors.right: parent.right
                text: qsTr("Done")
                onClicked: host.themePickerOpen = false
            }
        }
    }

ListModel {
    id: themePickerModel
}
}
