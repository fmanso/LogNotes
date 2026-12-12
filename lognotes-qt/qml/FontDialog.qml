import QtQuick
import QtQuick.Controls


ThemedDialogBase {
    id: fontDialog
    property var window
    property var journal
    property bool fieldFocused: fontFilter.activeFocus

    ListModel {
        id: fontModel
    }

    function fillFonts() {
        fontModel.clear()
        const query = fontFilter.text.toLowerCase()
        const appFont = Qt.application.font.family
        if (query === "" || "default".indexOf(query) >= 0
                || appFont.toLowerCase().indexOf(query) >= 0) {
            fontModel.append({ name: "", label: qsTr("Default"), detail: appFont })
        }
        for (let index = 0; index < window.fontFamilies.length; index++) {
            const family = window.fontFamilies[index]
            if (query === "" || family.toLowerCase().indexOf(query) >= 0) {
                fontModel.append({ name: family, label: family, detail: "" })
            }
        }
        fontList.currentIndex = fontModel.count > 0 ? 0 : -1
        if (fontList.currentIndex >= 0) {
            fontDialog.selectedFamily = fontModel.get(fontList.currentIndex).name
            fontDialog.previewFamily = fontDialog.selectedFamily
        } else {
            fontDialog.selectedFamily = ""
            fontDialog.previewFamily = ""
        }
    }

    function fontIndex(name) {
        for (let index = 0; index < fontModel.count; index++) {
            if (fontModel.get(index).name === name) return index
        }
        return -1
    }

    function applyFont() {
        journal.apply_font_family(fontDialog.selectedFamily)
        fontDialog.close()
    }

    component QuietButton: QuietButtonBase {
        window: fontDialog.window
        theme: fontDialog.theme
    }

    component QuietField: QuietFieldBase {
        theme: fontDialog.theme
    }
    objectName: "fontDialog"
    width: 560
    title: qsTr("Note font")
    property string selectedFamily: ""
    property string previewFamily: ""

    onOpened: {
        fontFilter.text = ""
        fillFonts()
        const current = fontIndex(journal.font_family)
        fontList.currentIndex = current >= 0 ? current : 0
        fontDialog.selectedFamily = fontList.currentIndex >= 0
                                    ? fontModel.get(fontList.currentIndex).name : ""
        fontDialog.previewFamily = fontDialog.selectedFamily
        fontFilter.forceActiveFocus()
    }

    contentItem: Column {
        width: 536
        spacing: 12

        Label {
            width: parent.width
            text: qsTr("Used for the notes only. The rest of the window keeps the app font.")
            color: theme.textMuted
            font.pixelSize: 12
            wrapMode: Text.WordWrap
        }

        QuietField {
            id: fontFilter
            objectName: "fontFilter"
            width: parent.width
            placeholderText: qsTr("Search installed fonts…")
            onTextChanged: fillFonts()
            onAccepted: {
                if (fontList.currentIndex >= 0) {
                    applyFont()
                }
            }
            Keys.onDownPressed: {
                if (fontList.count > 0) {
                    fontList.currentIndex = Math.min(fontList.currentIndex + 1,
                                                     fontList.count - 1)
                }
            }
            Keys.onUpPressed: {
                if (fontList.count > 0) {
                    fontList.currentIndex = Math.max(fontList.currentIndex - 1, 0)
                }
            }
        }

        Rectangle {
            width: parent.width
            height: 104
            color: theme.panel
            border.color: theme.rule
            radius: 8

            Column {
                anchors.fill: parent
                anchors.margins: 14
                spacing: 6

                Label {
                    text: qsTr("PREVIEW")
                    color: theme.textGhost
                    font.pixelSize: 10
                    font.letterSpacing: 1.2
                    font.bold: true
                }

                Label {
                    objectName: "fontPreview"
                    width: parent.width
                    text: qsTr("The quick brown fox jumps over the lazy dog.")
                    color: theme.text
                    font.family: fontDialog.previewFamily
                    font.pixelSize: journal.note_size
                    elide: Text.ElideRight
                }

                Label {
                    width: parent.width
                    text: fontDialog.selectedFamily === ""
                          ? qsTr("Default (%1)").arg(Qt.application.font.family)
                          : fontDialog.selectedFamily
                    color: theme.textFaint
                    font.pixelSize: 11
                    elide: Text.ElideRight
                }
            }
        }

        Rectangle {
            width: parent.width
            height: Math.min(300, Math.max(120, window.height - 340))
            color: theme.page
            border.color: theme.rule
            radius: 8
            clip: true

            ListView {
                id: fontList
                objectName: "fontList"
                anchors.fill: parent
                anchors.margins: 4
                clip: true
                model: fontModel
                ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                onCurrentIndexChanged: {
                    if (currentIndex >= 0 && fontModel.count > 0) {
                        fontDialog.selectedFamily = fontModel.get(currentIndex).name
                        fontDialog.previewFamily = fontDialog.selectedFamily
                    }
                }

                delegate: Item {
                    width: fontList.width
                    height: model.detail === "" ? 34 : 42
                    property bool hovered: false

                    Accessible.role: Accessible.ListItem
                    Accessible.name: model.label
                    Accessible.selected: fontDialog.selectedFamily === model.name

                    HoverHandler {
                        onHoveredChanged: parent.hovered = hovered
                    }

                    Rectangle {
                        anchors.fill: parent
                        color: fontDialog.selectedFamily === model.name || parent.hovered
                               ? theme.hover : "transparent"
                        radius: 6
                    }

                    Rectangle {
                        width: 2
                        height: parent.height - 12
                        anchors.left: parent.left
                        anchors.verticalCenter: parent.verticalCenter
                        radius: 1
                        color: fontDialog.selectedFamily === model.name
                               ? theme.accent : "transparent"
                    }

                    Column {
                        anchors.left: parent.left
                        anchors.leftMargin: 14
                        anchors.right: parent.right
                        anchors.rightMargin: 10
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 1

                        Label {
                            objectName: "fontFamilyItem"
                            width: parent.width
                            text: model.label
                            color: theme.text
                            font.pixelSize: 13
                            elide: Text.ElideRight
                        }

                        Label {
                            width: parent.width
                            visible: model.detail !== ""
                            text: model.detail
                            color: theme.textFaint
                            font.pixelSize: 10
                            elide: Text.ElideRight
                        }
                    }

                    MouseArea {
                        anchors.fill: parent
                        onClicked: fontList.currentIndex = index
                    }
                }
            }

            Label {
                anchors.centerIn: parent
                visible: fontModel.count === 0
                text: qsTr("No fonts match.")
                color: theme.textFaint
                font.pixelSize: 12
            }
        }

        Rectangle {
            width: parent.width
            height: 1
            color: theme.rule
        }

        Item {
            width: parent.width
            height: 32

            Label {
                anchors.left: parent.left
                anchors.verticalCenter: parent.verticalCenter
                text: qsTr("Enter applies. Esc cancels.")
                color: theme.textGhost
                font.pixelSize: 11
            }

            Row {
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                spacing: 8

                QuietButton {
                    objectName: "cancelFont"
                    text: qsTr("Cancel")
                    onClicked: fontDialog.close()
                }

                QuietButton {
                    objectName: "applyFont"
                    text: qsTr("Apply")
                    variant: "primary"
                    enabled: fontList.currentIndex >= 0
                    onClicked: applyFont()
                }
            }
        }
    }
}
