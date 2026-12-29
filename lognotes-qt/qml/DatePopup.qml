import QtQuick
import QtQuick.Controls

// Picking a date is one popup, one decision, Esc always backs out. Qt 6.12 ships Controls'
// `Calendar` as a singleton that cannot be instantiated, so this is built from MonthGrid.
Popup {
    id: datePopup
    property var host
    property var journal
    property Theme theme

    component QuietButton: QuietButtonBase {
        host: datePopup.host
        theme: datePopup.theme
    }
    property int row: -1
    // "schedule" sets the block's scheduled date; "insert" writes the picked day into the block as a
    // link, which is what the date commands do.
    property string purpose: "schedule"
    property date monthAnchor: new Date(new Date().getFullYear(), new Date().getMonth(), 1)
    property date picked: new Date()

    parent: Overlay.overlay
    anchors.centerIn: Overlay.overlay
    modal: true
    focus: true
    padding: 14

    background: Rectangle {
        color: theme.page
        border.color: theme.border
        radius: theme.dvalue(8)
    }

    function sameDay(a, b) {
        return a.getFullYear() === b.getFullYear()
                && a.getMonth() === b.getMonth()
                && a.getDate() === b.getDate()
    }

    function cellDate(index) {
        const first = new Date(monthAnchor.getFullYear(), monthAnchor.getMonth(), 1)
        const offset = first.getDay()
        return new Date(first.getFullYear(), first.getMonth(), 1 - offset + index)
    }

    function openFor(rowIndex, why) {
        row = rowIndex
        purpose = why === undefined ? "schedule" : why
        picked = new Date()
        monthAnchor = new Date(picked.getFullYear(), picked.getMonth(), 1)
        open()
    }

    function shift(days) {
        picked = new Date(picked.getTime() + days * 86400000)
        monthAnchor = new Date(picked.getFullYear(), picked.getMonth(), 1)
    }

    // The block's text with the token swapped for `insert` — empty for the commands that only change
    // state, the day's link for the ones that write it down. It takes the pending record rather than
    // reading it back, because accepting clears it before the write.
    function rewrite(pending, insert) {
        return pending.text.substring(0, pending.start) + insert
                + pending.text.substring(pending.end)
    }

    // One write, so one Ctrl+Z: the token's removal and the date land together.
    function accept() {
        const iso = Qt.formatDate(picked, "yyyy-MM-dd")
        if (purpose === "open") {
            close()
            host.openPage(iso)
            return
        }
        const pending = host.slashPending
        const text = pending !== null ? rewrite(pending, purpose === "insert" ? "[[" + iso + "]]" : "") : ""
        host.slashPending = null
        host.rebuilding = true
        if (pending !== null) {
            const link = purpose === "insert" ? "[[" + iso + "]]" : ""
            host.dropUnsavedRow(pending.row)
            host.editingRow = pending.row
            host.focusRow = pending.row
            host.focusCursor = pending.start + link.length
            host.wantsFocus = true
            if (purpose === "insert") {
                journal.edit(pending.row, text)
            } else {
                journal.set_scheduled_with_content(pending.row, iso, text)
            }
        } else if (row >= 0) {
            journal.set_scheduled(row, iso)
        }
        close()
    }

    // Backing out leaves the token exactly as it was typed, and writes it: the menu had taken saving
    // out of the debounce's hands.
    function cancel() {
        const pending = host.slashPending
        host.slashPending = null
        if (pending !== null) {
            host.dismissSlash(pending.row, pending.start, pending.end)
        }
        if (pending !== null && pending.text !== pending.saved) {
            host.rebuilding = true
            journal.edit(pending.row, pending.text)
        }
        close()
    }

    onOpened: popupContent.forceActiveFocus()

    Column {
        id: popupContent
        objectName: "datePopupContent"
        focus: true
        spacing: theme.dvalue(10)
        width: 252

        Keys.onPressed: (event) => {
            if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                datePopup.accept()
                event.accepted = true
            } else if (event.key === Qt.Key_Escape) {
                datePopup.cancel()
                event.accepted = true
            } else if (event.key === Qt.Key_Left) {
                datePopup.shift(-1)
                event.accepted = true
            } else if (event.key === Qt.Key_Right) {
                datePopup.shift(1)
                event.accepted = true
            } else if (event.key === Qt.Key_Up) {
                datePopup.shift(-7)
                event.accepted = true
            } else if (event.key === Qt.Key_Down) {
                datePopup.shift(7)
                event.accepted = true
            }
        }

        Row {
            width: parent.width
            spacing: theme.dvalue(6)

            QuietButton {
                text: "\u2039"
                width: 28
                height: 28
                leftPadding: theme.dvalue(0)
                rightPadding: theme.dvalue(0)
                Accessible.name: qsTr("Previous month")
                onClicked: datePopup.monthAnchor = new Date(datePopup.monthAnchor.getFullYear(),
                                                          datePopup.monthAnchor.getMonth() - 1, 1)
            }

            Label {
                text: Qt.formatDate(datePopup.monthAnchor, "MMMM yyyy")
                width: parent.width - 68
                horizontalAlignment: Text.AlignHCenter
                anchors.verticalCenter: parent.verticalCenter
                color: theme.text
                font.pixelSize: theme.scaled(13)
                font.bold: true
            }

            QuietButton {
                text: "\u203a"
                width: 28
                height: 28
                leftPadding: theme.dvalue(0)
                rightPadding: theme.dvalue(0)
                Accessible.name: qsTr("Next month")
                onClicked: datePopup.monthAnchor = new Date(datePopup.monthAnchor.getFullYear(),
                                                          datePopup.monthAnchor.getMonth() + 1, 1)
            }
        }

        Row {
            width: parent.width
            Repeater {
                model: ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]
                delegate: Label {
                    width: 36
                    height: 22
                    text: modelData
                    color: theme.textFaint
                    font.pixelSize: theme.scaled(11)
                    font.bold: true
                    horizontalAlignment: Text.AlignHCenter
                    verticalAlignment: Text.AlignVCenter
                }
            }
        }

        Grid {
            columns: 7
            width: parent.width

            Repeater {
                model: 42
                delegate: Rectangle {
                    id: dayCell
                    objectName: "dateCell"
                    width: 36
                    height: 32
                    radius: theme.dvalue(6)
                    property date day: datePopup.cellDate(index)
                    property bool inMonth: day.getMonth() === datePopup.monthAnchor.getMonth()
                    property bool isPicked: datePopup.sameDay(day, datePopup.picked)
                    property bool isToday: datePopup.sameDay(day, new Date())
                    property bool hovered: false

                    Accessible.role: Accessible.Cell
                    Accessible.name: Qt.formatDate(dayCell.day, "ddd, MMM d, yyyy")
                    Accessible.selected: dayCell.isPicked
                    Accessible.description: dayCell.isToday ? qsTr("Today") : ""

                    color: isPicked ? theme.accent : (hovered ? theme.hover : "transparent")
                    border.color: isToday && !isPicked ? theme.accent : "transparent"
                    border.width: isToday && !isPicked ? 1 : 0

                    Label {
                        anchors.centerIn: parent
                        text: dayCell.day.getDate()
                        color: dayCell.isPicked
                               ? theme.page
                               : (dayCell.inMonth ? theme.text : theme.textGhost)
                        font.pixelSize: theme.scaled(13)
                        font.bold: dayCell.isPicked || dayCell.isToday
                    }

                    MouseArea {
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onEntered: dayCell.hovered = true
                        onExited: dayCell.hovered = false
                        onClicked: {
                            datePopup.picked = dayCell.day
                            datePopup.monthAnchor = new Date(dayCell.day.getFullYear(),
                                                             dayCell.day.getMonth(), 1)
                        }
                    }
                }
            }
        }

        Rectangle {
            width: parent.width
            height: 1
            color: theme.rule
        }

        Label {
            text: qsTr("Picked: %1").arg(Qt.formatDate(datePopup.picked, "ddd, MMM d, yyyy"))
            color: theme.textMuted
            font.pixelSize: theme.scaled(12)
        }

        Row {
            spacing: theme.dvalue(6)
            anchors.right: parent.right

            QuietButton {
                text: qsTr("Clear")
                visible: datePopup.purpose === "schedule"
                onClicked: {
                    const pending = host.slashPending
                    const text = pending !== null ? datePopup.rewrite(pending, "") : ""
                    host.slashPending = null
                    host.rebuilding = true
                    if (pending !== null) {
                        host.dropUnsavedRow(pending.row)
                        journal.set_scheduled_with_content(pending.row, "", text)
                    } else {
                        journal.set_scheduled(datePopup.row, "")
                    }
                    datePopup.close()
                }
            }

            QuietButton {
                objectName: "dateCancel"
                text: qsTr("Cancel")
                onClicked: datePopup.cancel()
            }

            QuietButton {
                text: qsTr("Today")
                onClicked: {
                    datePopup.picked = new Date()
                    datePopup.monthAnchor = new Date(datePopup.picked.getFullYear(),
                                                     datePopup.picked.getMonth(), 1)
                }
            }

            QuietButton {
                text: qsTr("OK")
                variant: "primary"
                onClicked: datePopup.accept()
            }
        }
    }

}
