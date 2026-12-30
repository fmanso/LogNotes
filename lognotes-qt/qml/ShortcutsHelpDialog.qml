import QtQuick
import QtQuick.Controls

ThemedDialogBase {
    id: shortcutsHelpDialog

    function focusContent() {
        shortcutsHelpContent.forceActiveFocus()
    }
    property var host

    component QuietButton: QuietButtonBase {
        host: shortcutsHelpDialog.host
        theme: shortcutsHelpDialog.theme
    }
    objectName: "shortcutsDialog"
    width: 560
    title: qsTr("Keyboard shortcuts")
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside

    onOpened: shortcutsHelpContent.forceActiveFocus()
    onClosed: host.restoreShortcutsFocus()

    contentItem: Column {
        id: shortcutsHelpContent
        objectName: "shortcutsContent"
        width: 532
        spacing: theme.dvalue(10)
        focus: true

        Keys.onEscapePressed: shortcutsHelpDialog.close()

        Label {
            width: parent.width
            text: qsTr("Esc closes this help and returns focus to where it was.")
            color: theme.textMuted
            font.pixelSize: theme.scaled(12)
            wrapMode: Text.WordWrap
        }

        Repeater {
            model: [
                { title: qsTr("Global"), entries: [
                    ["Ctrl+K", qsTr("Focus search")],
                    ["Ctrl+B", qsTr("Show or hide the sidebar (bold is typed ** in a block)")],
                    ["Ctrl+Z", qsTr("Undo")],
                    ["Ctrl+Shift+Z", qsTr("Redo")],
                    ["Alt+Left", qsTr("Back to the previous view")],
                    ["Alt+Right", qsTr("Forward to the next view")],
                    ["Ctrl+/", qsTr("Show this help (also ? outside a text field)")],
                    ["Tab / Shift+Tab", qsTr("Move between the sidebar, header and collections when focus is outside a block")],
                    ["Enter / Space", qsTr("Activate the focused control")]
                ] },
                { title: qsTr("Editor"), entries: [
                    ["Enter", qsTr("Split the block")],
                    ["Shift+Enter", qsTr("New line inside the block")],
                    ["Ctrl+Enter", qsTr("Make the block a task, or mark it done")],
                    ["Ctrl+Shift+S", qsTr("Schedule the current block (the block being edited, or the current block row)")],
                    ["Ctrl+Shift+R", qsTr("Toggle the day mode (remote/office) for the day in view")],
                    ["Ctrl+Shift+T", qsTr("Theme picker")],
                    ["Tab / Shift+Tab", qsTr("Indent / outdent the block")],
                    ["Backspace in an empty block", qsTr("Delete the empty block")],
                    ["Up / Down at a block edge", qsTr("Move to the previous / next block")],
                    ["Ctrl+.", qsTr("Fold or unfold the current block")]
                ] },
                { title: qsTr("Search"), entries: [
                    ["Ctrl+Enter in the search field", qsTr("Open all results")]
                ] },
                { title: qsTr("Menus"), entries: [
                    ["/", qsTr("Block commands — Up/Down move, Enter runs, Esc dismisses")],
                    ["[[", qsTr("Page completion — Up/Down move, Enter inserts, Esc dismisses")],
                    ["#", qsTr("Tag completion — Up/Down move, Enter inserts, Esc dismisses")],
                    ["/fold", qsTr("Fold or unfold this block")],
                    ["/delete", qsTr("Delete this block and its children")],
                    ["/indent /outdent", qsTr("Indent or outdent this block")],
                    ["/image", qsTr("Insert an image from a file (paste and drop work too)")]
                ].concat(host.dayCloseAvailable && host.dayCloseAvailable()
                         ? [["/close", qsTr("Close the day of the block you are in")]]
                         : [])
                 .concat(host.projectDigestSlashAvailable
                         && host.projectDigestSlashAvailable()
                         ? [["/digest", qsTr("Refresh the digest of the page the block is on")]]
                         : []) }
            ]

            delegate: Column {
                width: shortcutsHelpContent.width
                spacing: theme.dvalue(5)

                Label {
                    objectName: "shortcutsGroup"
                    text: modelData.title
                    color: theme.textGhost
                    font.pixelSize: theme.scaled(10)
                    font.capitalization: Font.AllUppercase
                    font.letterSpacing: 0.6
                    font.bold: true
                    topPadding: theme.dvalue(6)
                }

                Repeater {
                    model: modelData.entries

                    delegate: Row {
                        width: shortcutsHelpContent.width
                        spacing: theme.dvalue(10)

                        Label {
                            objectName: "shortcutsKey"
                            width: 196
                            text: modelData[0]
                            color: theme.text
                            font.pixelSize: theme.scaled(13)
                            font.bold: true
                            elide: Text.ElideRight
                        }

                        Label {
                            objectName: "shortcutsText"
                            width: shortcutsHelpContent.width - 206
                            text: modelData[1]
                            color: theme.textMuted
                            font.pixelSize: theme.scaled(12)
                            wrapMode: Text.WordWrap
                        }
                    }
                }
            }
        }

        Item {
            width: parent.width
            height: 32

            Row {
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                spacing: theme.dvalue(8)

                QuietButton {
                    objectName: "closeShortcutsHelp"
                    text: qsTr("Close")
                    onClicked: shortcutsHelpDialog.close()
                }
            }
        }
    }
}
