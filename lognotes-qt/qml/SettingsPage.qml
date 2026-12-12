import QtQuick
import QtQuick.Controls

// ---- the settings page ----------------------------------------------------------------
Rectangle {
    id: settingsPage
    property var window
    property var journal
    property Theme theme

    component QuietButton: QuietButtonBase {
        window: settingsPage.window
        theme: settingsPage.theme
    }
    objectName: "settingsPage"
    color: theme.page
    visible: window.settingsOpen
    focus: window.settingsOpen

    Keys.onPressed: (event) => {
        if (event.key === Qt.Key_Escape) {
            window.closeSettings()
            event.accepted = true
        }
    }

    function scrollToBottom() {
        settingsScroll.contentY = Math.max(0, settingsScroll.contentHeight
                                              - settingsScroll.height)
    }

    Flickable {
        id: settingsScroll
        anchors.fill: parent
        anchors.margins: 28
        contentHeight: settingsColumn.height
        clip: true
        boundsBehavior: Flickable.StopAtBounds

        Column {
            id: settingsColumn
            width: parent.width
            spacing: 18

            Label {
                text: qsTr("Settings")
                color: theme.text
                font.pixelSize: 22
                font.bold: true
            }

            // ---- the note font
            Column {
                width: parent.width
                spacing: 8

                Label {
                    text: qsTr("APPEARANCE")
                    color: theme.textGhost
                    font.pixelSize: 10
                    font.letterSpacing: 1.2
                    font.bold: true
                }

                Row {
                    width: parent.width
                    spacing: 12

                    Label {
                        objectName: "noteFontLabel"
                        width: parent.width - fontChangeButton.width - 12
                        text: journal.font_family === ""
                              ? qsTr("Note font: Default")
                              : (window.fontInstalled(journal.font_family)
                                 ? qsTr("Note font: %1").arg(journal.font_family)
                                 : qsTr("Note font: %1 (not installed)").arg(journal.font_family))
                        color: theme.text
                        font.pixelSize: 13
                        elide: Text.ElideRight
                    }

                    QuietButton {
                        id: fontChangeButton
                        objectName: "chooseFont"
                        text: qsTr("Change…")
                        leftPadding: 14
                        rightPadding: 14
                        topPadding: 7
                        bottomPadding: 7
                        Accessible.name: qsTr("Change the note font")
                        onClicked: window.openFontDialog()
                    }
                }

                Row {
                    width: parent.width
                    spacing: 8

                    Label {
                        width: parent.width - 108
                        text: qsTr("Note text size")
                        color: theme.text
                        font.pixelSize: 13
                        elide: Text.ElideRight
                    }

                    QuietButton {
                        id: noteSizeDown
                        objectName: "noteSizeDown"
                        width: 28
                        height: 28
                        leftPadding: 0
                        rightPadding: 0
                        text: "\u2212"
                        enabled: journal.note_size > 12
                        Accessible.name: qsTr("Smaller note text")
                        onClicked: journal.apply_note_size(journal.note_size - 1)
                    }

                    Label {
                        id: noteSizeValue
                        objectName: "noteSizeValue"
                        width: 28
                        text: journal.note_size
                        color: theme.text
                        font.pixelSize: 13
                        horizontalAlignment: Text.AlignHCenter
                        anchors.verticalCenter: noteSizeDown.verticalCenter
                        Accessible.name: qsTr("Note text size: %1").arg(journal.note_size)
                    }

                    QuietButton {
                        id: noteSizeUp
                        objectName: "noteSizeUp"
                        width: 28
                        height: 28
                        leftPadding: 0
                        rightPadding: 0
                        text: "+"
                        enabled: journal.note_size < 24
                        Accessible.name: qsTr("Larger note text")
                        onClicked: journal.apply_note_size(journal.note_size + 1)
                    }
                }

                Label {
                    width: parent.width
                    text: qsTr("Applies to the note editor and rendered notes.")
                    color: theme.textFaint
                    font.pixelSize: 12
                    wrapMode: Text.WordWrap
                }
            }

            Rectangle { width: parent.width; height: 1; color: theme.rule }

            // ---- where everything is
            Column {
                width: parent.width
                spacing: 8

                Label {
                    text: qsTr("DATA")
                    color: theme.textGhost
                    font.pixelSize: 10
                    font.letterSpacing: 1.2
                    font.bold: true
                }

                Row {
                    width: parent.width
                    spacing: 12

                    Label {
                        width: parent.width - 140
                        text: journal.data_path
                        color: theme.text
                        font.pixelSize: 13
                        elide: Text.ElideMiddle
                    }

                    QuietButton {
                        objectName: "openDataFolder"
                        text: qsTr("Open folder")
                        onClicked: Qt.openUrlExternally(journal.data_folder)
                    }
                }
            }

            Rectangle { width: parent.width; height: 1; color: theme.rule }

            // ---- remote work
            Column {
                width: parent.width
                spacing: 8

                Label {
                    text: qsTr("REMOTE WORK")
                    color: theme.textGhost
                    font.pixelSize: 10
                    font.letterSpacing: 1.2
                    font.bold: true
                }

                Label {
                    visible: remoteHistory.count === 0
                    text: qsTr("No written days yet — mark a journal day Remote to start the log.")
                    color: theme.textFaint
                    font.pixelSize: 12
                    wrapMode: Text.WordWrap
                }

                Repeater {
                    id: remoteHistory
                    model: window.remoteValue(journal.remote_history) || []

                    Label {
                        objectName: "remoteHistoryRow"
                        width: parent.width
                        text: modelData.label + " · "
                              + (modelData.percent
                                 ? modelData.percent + "%"
                                 : qsTr("no written days"))
                              + " · "
                              + qsTr("%1 of %2 written days")
                                .arg(modelData.remote)
                                .arg(modelData.written)
                        color: theme.textMuted
                        font.pixelSize: 12
                    }
                }
            }

            Rectangle { width: parent.width; height: 1; color: theme.rule }

            // ---- the backups
            Column {
                width: parent.width
                spacing: 8

                Label {
                    text: qsTr("BACKUPS")
                    color: theme.textGhost
                    font.pixelSize: 10
                    font.letterSpacing: 1.2
                    font.bold: true
                }

                Row {
                    width: parent.width
                    spacing: 12

                    Label {
                        width: parent.width - 240
                        text: journal.backup_path
                        color: theme.text
                        font.pixelSize: 13
                        elide: Text.ElideMiddle
                    }

                    QuietButton {
                        objectName: "openBackupFolder"
                        text: qsTr("Open folder")
                        onClicked: Qt.openUrlExternally(journal.backup_folder)
                    }

                    QuietButton {
                        objectName: "backupNow"
                        text: qsTr("Back up now")
                        onClicked: journal.back_up_now()
                    }
                }

                Label {
                    visible: backupList.count === 0
                    text: qsTr("No backups yet — one is written each time the notes are opened.")
                    color: theme.textFaint
                    font.pixelSize: 12
                }

                Repeater {
                    id: backupList
                    model: JSON.parse(journal.backups === "" ? "[]" : journal.backups)

                    Row {
                        width: settingsColumn.width
                        spacing: 12

                        Label {
                            text: window.backupLabel(modelData.name)
                            color: theme.textMuted
                            font.pixelSize: 12
                        }

                        Label {
                            text: window.backupKindLabel(modelData.kind)
                            color: theme.textGhost
                            font.pixelSize: 11
                        }

                        Label {
                            text: window.sizeText(modelData.bytes)
                            color: theme.textGhost
                            font.pixelSize: 12
                        }

                        QuietButton {
                            objectName: "restoreBackup"
                            text: qsTr("Restore")
                            onClicked: {
                                window.askRestore(modelData.path, modelData.name)
                            }
                        }
                    }
                }
            }

            Rectangle { width: parent.width; height: 1; color: theme.rule }

            // ---- moving the notes in and out
            Column {
                width: parent.width
                spacing: 10

                Label {
                    text: qsTr("MOVE NOTES")
                    color: theme.textGhost
                    font.pixelSize: 10
                    font.letterSpacing: 1.2
                    font.bold: true
                }

                Label {
                    width: parent.width
                    text: qsTr("Export writes every page and day as Markdown, in the folders Logseq reads, and each board as boards/<name>.excalidraw. Block cards are local references: imported into a different graph they show Missing block, while shapes, arrows, and text travel in the document. Import reads such a folder back in.")
                    color: theme.textFaint
                    font.pixelSize: 12
                    wrapMode: Text.WordWrap
                }

                Row {
                    spacing: 12

                    QuietButton {
                        objectName: "exportButton"
                        text: qsTr("Export to a folder…")
                        onClicked: window.chooseExportFolder()
                    }

                    QuietButton {
                        objectName: "importButton"
                        text: qsTr("Import from a folder…")
                        onClicked: window.chooseImportFolder()
                    }
                }

                Label {
                    objectName: "settingsNote"
                    width: parent.width
                    visible: text !== ""
                    text: journal.note
                    color: journal.note.startsWith("could not") ? theme.dangerText : theme.textMuted
                    font.pixelSize: 12
                    wrapMode: Text.WordWrap
                }
            }

            Rectangle { width: parent.width; height: 1; color: theme.rule }

            // ---- about
            Column {
                width: parent.width
                spacing: 6

                Label {
                    text: qsTr("ABOUT")
                    color: theme.textGhost
                    font.pixelSize: 10
                    font.letterSpacing: 1.2
                    font.bold: true
                }

                Label {
                    objectName: "aboutVersion"
                    text: qsTr("LogNotes %1").arg(journal.version)
                    color: theme.text
                    font.pixelSize: 15
                    font.bold: true
                }

                Label {
                    width: parent.width
                    text: qsTr("A journal-first outliner on a local database. MIT licensed.")
                    color: theme.textMuted
                    font.pixelSize: 12
                    wrapMode: Text.WordWrap
                }

                Label {
                    text: qsTr("Platform: %1").arg(Qt.platform.os)
                    color: theme.textFaint
                    font.pixelSize: 12
                }
            }
        }
    }
}
