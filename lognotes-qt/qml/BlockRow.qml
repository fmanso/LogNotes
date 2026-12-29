import QtQuick
import QtQuick.Controls

Item {
    id: rowItem
    property var host
    property var journal
    property Theme theme
    property real rowWidth

    // One row's model roles, each with its own type as its fallback. A ListView can hold a delegate
    // for a turn while the model is reset, and a role read then answers undefined; assigning that to
    // a typed property is where "Unable to assign [undefined]" came from. Reading through this object
    // gives every role one place to say what absent means, and keeps the delegate quiet while it is
    // being torn down.
    readonly property QtObject rowData: QtObject {
        readonly property string kind: model.kind ?? ""
        readonly property string text: model.text ?? ""
        readonly property int depth: model.depth ?? 0
        readonly property string date: model.date ?? ""
        readonly property int blockId: model.blockId ?? -1
        readonly property bool placeholder: model.placeholder ?? false
        readonly property string marker: model.marker ?? ""
        readonly property string scheduled: model.scheduled ?? ""
        readonly property string source: model.source ?? ""
        readonly property bool overdue: model.overdue ?? false
        readonly property string html: model.html ?? ""
        readonly property string diagram: model.diagram ?? ""
        readonly property string diagramError: model.diagramError ?? ""
        readonly property string images: model.images ?? ""
        readonly property bool collapsed: model.collapsed ?? false
        readonly property bool foldable: model.foldable ?? false
        readonly property int children: model.children ?? 0
        readonly property string dayMode: model.dayMode ?? ""
        readonly property bool written: model.written ?? false
        readonly property bool closed: model.closed ?? false
    }

    component QuietButton: QuietButtonBase {
        host: rowItem.host
        theme: rowItem.theme
    }

    objectName: "blockRow"
    width: rowWidth
    height: rowItem.isCollapsedMention
            || (host.namedPageHeaderVisible && kind === "page-header" && rowData.date === "")
            ? 0
            : (rowItem.isHeading
               ? sectionHeading.implicitHeight + 22
               : blockRow.height + rowItem.diagramSpace + rowItem.imageSpace
                 + rowItem.standupSpace)

    property alias blockEditor: editor
    property bool isBlock: kind === "block" || kind === "placeholder"
    property int rowDepth: rowData.depth
    property string rowDate: rowData.date
    property string rowDayMode: rowData.dayMode
    property bool rowWritten: rowData.written
    property bool rowFoldable: rowData.foldable
    property bool rowCollapsed: rowData.collapsed
    property bool rowPlaceholder: rowData.placeholder
    property string rowText: rowData.text
    // The stable id the history entry stores; a row index moves, a block id does not.
    property int rowBlockId: rowData.blockId
    property bool rowClosed: rowData.closed
    readonly property bool showsDayCloseStandup: rowData.kind === "block"
            && rowData.depth === 0 && rowData.text === "[ai] Day close"
            && host.isDateName(rowDate) && host.dayCloseAvailable()
            && host.dayCloseStandupEnabled()
    property real standupSpace: showsDayCloseStandup ? theme.dvalue(34) : 0

    // The window-level fold flushes through here: the debounce belongs to the editor, and
    // a fold that left it running would save stale text over the folded snapshot.
    function stopPendingSave() {
        debounce.stop()
    }
    property int guideCount: isBlock ? rowDepth : 0
    property bool isHeading: kind === "heading" || kind === "agenda-header"
            || kind === "page-header" || kind === "reference-header"
            || kind === "unlinked-header"
    property bool isAgenda: kind === "agenda-row"
    property bool isReference: kind === "reference-row" || kind === "unlinked-row"
    property bool isResultPage: kind === "search-page"
    property bool isCollapsedMention: kind === "unlinked-row" && !host.unlinkedExpanded
    property bool hovered: false
    property bool isBlockRow: isBlock
    property bool editing: host.editingRow === index
    // A block's diagram is drawn under its line, so the row has to grow to hold it.
    property real diagramSpace: diagramArea.visible ? diagramArea.implicitHeight + 8 : 0
    // Its images draw under the line too, in their own column beside the diagram's.
    property real imageSpace: imageArea.visible ? imageArea.implicitHeight + 8 : 0
    readonly property var rowImages: {
        if (rowData.images === "") {
            return []
        }
        try {
            return JSON.parse(rowData.images)
        } catch (error) {
            return []
        }
    }

    HoverHandler {
        onHoveredChanged: rowItem.hovered = hovered
    }

    // A date heading, or the "Scheduled" section heading.
    Rectangle {
        visible: rowItem.isHeading && index > 0
        anchors.top: parent.top
        anchors.topMargin: 6
        width: parent.width
        height: 1
        color: theme.rule
    }

    Item {
        id: sectionHeading
        visible: rowItem.isHeading
                 && !(host.namedPageHeaderVisible && rowData.kind === "page-header"
                      && rowData.date === "")
        anchors.left: parent.left
        anchors.bottom: parent.bottom
        anchors.bottomMargin: 4
        anchors.right: headingControls.visible ? headingControls.left : parent.right
        anchors.rightMargin: headingControls.visible ? 8 : 0
        implicitHeight: headingLabel.implicitHeight
        height: implicitHeight
        // The column ends at today, so a future day is only ever on its own page: there the date
        // says that its remote mark is a plan.
        readonly property bool plannedDay: rowData.kind === "page-header" && rowData.date !== ""
                                          && rowData.dayMode === "remote"
                                          && rowData.date > host.isoToday()

        Label {
            id: headingLabel
            objectName: rowData.kind === "page-header" && rowData.date !== "" ? "pageHeading"
                       : (rowData.kind === "unlinked-header" ? "unlinkedToggle" : "")
            anchors.left: parent.left
            anchors.top: parent.top
            width: sectionHeading.plannedDay ? implicitWidth : sectionHeading.width
            height: sectionHeading.height
            text: (rowData.kind === "heading"
                   || (rowData.kind === "page-header" && rowData.date !== ""))
                  ? Qt.formatDate(new Date(rowData.date + "T12:00:00"), "dddd, MMMM d, yyyy")
                  : (rowData.kind === "unlinked-header"
                     ? (host.unlinkedExpanded ? "▾ " : "▸ ") + rowData.text
                     : rowData.text)
            elide: Text.ElideRight
            color: rowData.kind === "page-header" ? theme.text : theme.textMuted
            font.family: host.noteFont
            font.pixelSize: theme.scaled(rowData.kind === "heading" ? 15
                                         : (rowData.kind === "page-header" ? 22 : 12))
            font.bold: true
            font.capitalization: (rowData.kind === "heading" || rowData.kind === "page-header")
                                 ? Font.MixedCase : Font.AllUppercase
            Accessible.role: rowData.kind === "unlinked-header"
                             ? Accessible.Button : Accessible.StaticText
            Accessible.name: rowData.kind === "unlinked-header"
                             ? (host.unlinkedExpanded
                                ? qsTr("Collapse unlinked mentions")
                                : qsTr("Expand unlinked mentions"))
                             : (sectionHeading.plannedDay
                                ? headingLabel.text + qsTr(", planned") : headingLabel.text)

            // The mentions group is the one heading you can click.
            MouseArea {
                anchors.fill: parent
                anchors.topMargin: -4
                anchors.bottomMargin: -4
                enabled: rowData.kind === "unlinked-header"
                cursorShape: rowData.kind === "unlinked-header"
                             ? Qt.PointingHandCursor : Qt.ArrowCursor
                onClicked: host.unlinkedExpanded = !host.unlinkedExpanded
            }
        }

        Label {
            id: plannedDot
            objectName: "dayPagePlannedDot"
            visible: sectionHeading.plannedDay
            anchors.left: headingLabel.right
            anchors.leftMargin: theme.dvalue(6)
            anchors.baseline: headingLabel.baseline
            text: "\u00b7"
            color: theme.textGhost
            font.family: host.noteFont
            font.pixelSize: theme.scaled(12)
            // A decorative mark: the date and the word beside it already say what it separates.
            Accessible.ignored: true
        }

        Label {
            id: plannedWord
            objectName: "dayPagePlanned"
            visible: sectionHeading.plannedDay
            anchors.left: plannedDot.right
            anchors.leftMargin: theme.dvalue(4)
            anchors.baseline: headingLabel.baseline
            text: qsTr("planned")
            color: theme.textMuted
            font.family: host.noteFont
            font.pixelSize: theme.scaled(12)
            // The heading's own name ends in ", planned"; read once, not as a second node.
            Accessible.ignored: true
        }
    }

    Row {
        id: headingControls
        anchors.right: parent.right
        anchors.verticalCenter: sectionHeading.verticalCenter
        spacing: theme.dvalue(8)
        visible: rowItem.isHeading
                 && (dayCloseControl.visible || dayModeControl.visible)

        Item {
            visible: dayCloseControl.visible
            width: visible ? dayCloseControl.width : 0
            height: theme.dvalue(28)

            DayCloseControl {
                id: dayCloseControl
                host: rowItem.host
                journal: rowItem.journal
                theme: rowItem.theme
                dayDate: rowData.date
                closed: rowItem.rowClosed
                anchors.verticalCenter: parent.verticalCenter
            }
        }

        Item {
            visible: dayModeControl.visible
            width: visible ? dayModeControl.width : 0
            height: theme.dvalue(28)

            DayModeControl {
                id: dayModeControl
                host: rowItem.host
                journal: rowItem.journal
                theme: rowItem.theme
                visible: host.offersDayMode(rowData.kind, rowData.date)
                dayDate: rowData.date
                mode: rowData.dayMode
                anchors.verticalCenter: parent.verticalCenter
            }
        }
    }

    // Anchored layout rather than a Row: an editor whose width is computed from its own
    // x inside a Row is a binding loop, and Qt resolves it by collapsing the width to 0.
    Item {
        id: blockRow
        visible: !rowItem.isHeading && !rowItem.isCollapsedMention
        width: parent.width
        height: Math.max(editor.visible ? editor.implicitHeight
                                        : (rendered.visible ? rendered.implicitHeight : 0), 24)

        Item {
            id: indentSpacer
            width: 24 + rowData.depth * 24
            height: 1
        }

        Repeater {
            model: rowItem.guideCount
            delegate: Rectangle {
                objectName: "indentGuide"
                x: (index + 1) * 24 + 10
                y: -2
                width: 1
                height: blockRow.height + 4
                color: theme.rule
            }
        }

        Item {
            id: foldButton
            objectName: "foldButton"
            visible: rowItem.isBlock && rowData.foldable
            // A 24x24 target centred on the chevron (14x20 before, centred at depth*24+7):
            // the Item grows into the guide gutter on the left, the chevron does not move.
            x: rowData.depth * 24 - 5
            width: 24
            height: 24
            anchors.verticalCenter: parent.verticalCenter

            Accessible.role: Accessible.Button
            Accessible.name: rowData.collapsed ? qsTr("Unfold block") : qsTr("Fold block")

            Label {
                anchors.centerIn: parent
                text: rowData.collapsed ? "▸" : "▾"
                color: theme.textGhost
                font.pixelSize: theme.scaled(12)
            }

            MouseArea {
                anchors.fill: parent
                cursorShape: Qt.PointingHandCursor
                onClicked: host.toggleFold(index, rowData.depth, rowData.collapsed)
            }
        }

        Rectangle {
            objectName: "blockBullet"
            visible: rowItem.isBlock && rowData.marker === ""
            x: indentSpacer.width + 8.5
            width: 5
            height: 5
            radius: theme.dvalue(2.5)
            anchors.verticalCenter: parent.verticalCenter
            color: rowData.collapsed ? theme.accent : theme.textGhost
            Accessible.ignored: true
        }

        // Only a task has a checkbox: it replaces the bullet and is the task's state.
        Rectangle {
            id: markerBox
            objectName: rowItem.isAgenda ? "agendaCheck" : "blockCheck"
            visible: (rowItem.isBlock || rowItem.isAgenda) && rowData.marker !== ""
            x: indentSpacer.width + 4
            width: 14
            height: 14
            radius: theme.dvalue(3)
            anchors.verticalCenter: parent.verticalCenter
            color: rowData.marker === "DONE"
                   ? theme.success
                   : (taskHover.hovered ? theme.hover : "transparent")
            border.color: rowData.marker === "DONE" ? theme.success : theme.warning
            border.width: 1

            Accessible.role: Accessible.CheckBox
            Accessible.name: qsTr("Task: %1").arg(rowData.text)
            Accessible.checkable: true
            Accessible.checked: rowData.marker === "DONE"

            HoverHandler {
                id: taskHover
                cursorShape: Qt.PointingHandCursor
            }

            Label {
                anchors.centerIn: parent
                visible: rowData.marker === "DONE"
                text: "\u2713"
                color: theme.page
                font.pixelSize: theme.scaled(10)
                font.bold: true
            }

            MouseArea {
                // 24x24 around the 14x14 box: 5 DIP each way still leaves 3 DIP before the
                // editor's left edge, so the press that starts the text is not swallowed.
                objectName: rowItem.isAgenda ? "agendaCheckHit" : "blockCheckHit"
                anchors.fill: parent
                anchors.margins: -5
                acceptedButtons: Qt.LeftButton
                cursorShape: Qt.PointingHandCursor
                onClicked: {
                    host.rebuilding = true
                    journal.set_marker(index, rowData.marker === "DONE" ? "TODO" : "DONE")
                }
            }
        }

        Rectangle {
            id: scheduledChipBox
            visible: !rowItem.isAgenda && rowData.scheduled !== ""
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            width: scheduledChip.implicitWidth + 12
            height: 20
            radius: theme.dvalue(4)
            color: rowData.overdue ? theme.dangerBg : theme.chipBg

            Label {
                id: scheduledChip
                objectName: "scheduledChip"
                anchors.centerIn: parent
                text: rowData.overdue
                      ? qsTr("Overdue \u00b7 %1").arg(host.formatDay(rowData.scheduled))
                      : host.formatDay(rowData.scheduled)
                color: rowData.overdue ? theme.danger : theme.textFaint
                font.pixelSize: theme.scaled(11)
            }
        }

        TextEdit {
            id: editor
            objectName: "blockEditor"
            visible: rowItem.isBlock && (rowItem.editing || rowData.text === "")
            anchors.left: markerBox.right
            anchors.leftMargin: 8
            anchors.right: scheduledChipBox.visible ? scheduledChipBox.left : parent.right
            anchors.rightMargin: 8
            anchors.verticalCenter: parent.verticalCenter
            text: rowData.text
            color: rowData.marker === "DONE" ? theme.textFaint : theme.text
            font.family: host.noteFont
            font.pixelSize: theme.scaled(journal.note_size)
            font.strikeout: rowData.marker === "DONE"
            wrapMode: TextEdit.Wrap
            selectByMouse: true
            activeFocusOnPress: true

            // A block is always in edit mode, so a plain click has to keep meaning "put the
            // caret here": only Ctrl+click navigates.
            TapHandler {
                acceptedModifiers: Qt.ControlModifier
                onSingleTapped: (event) => {
                    const position = editor.positionAt(event.position.x, event.position.y)
                    host.openLink(journal.link_at(editor.text, position))
                }
            }

            // Restores the caret when the model rebuild hands focus back, and flushes a
            // pending debounced save when the block is left.
            onActiveFocusChanged: {
                journal.set_agent_busy(activeFocus)
                if (activeFocus) {
                    host.editingRow = index
                    if (host.wantsFocus) {
                        cursorPosition = Math.min(host.focusCursor, length)
                    }
                } else if (!host.rebuilding && host.editingRow === index) {
                    // The block goes back to its rendered form once the caret has left it.
                    host.editingRow = -1
                }
                if (!activeFocus && debounce.running && !host.rebuilding) {
                    debounce.stop()
                    host.rebuilding = true
                    journal.edit(index, editor.text)
                }
            }

            // Typing is debounced; structural keys flush immediately.
            Timer {
                id: debounce
                interval: 250
                onTriggered: {
                    host.rebuilding = true
                    journal.edit(index, editor.text)
                }
            }

            // The text and the caret decide whether the command menu is up. A token under the
            // caret opens it and takes saving out of the debounce's hands — saving would rebuild
            // the model, destroy this editor, and with it the caret rectangle the menu hangs
            // from. Anything else closes the menu and gives saving back.
            function syncSlash() {
                const token = host.slashTokenAt(editor.text, editor.cursorPosition)
                if (token !== null && host.slashDismissedMatches(index, token)) {
                    if (host.slashRow === index) {
                        host.dropSlash()
                    }
                    if (!editor.inputMethodComposing && editor.text !== rowData.text) {
                        debounce.restart()
                    }
                    return
                }
                if (token !== null && host.slashMatches(token.query, rowData.date).length > 0) {
                    debounce.stop()
                    host.openSlash(index, token, editor.text, rowData.text,
                                   host.caretAnchor(editor), rowData.date)
                    return
                }
                if (host.slashRow === index) {
                    host.dropSlash()
                }
                // Only text that differs from the stored one needs saving: a caret that merely
                // moved inside a block would otherwise queue a save, rebuild the model and put
                // the caret back where it was.
                if (!editor.inputMethodComposing && editor.text !== rowData.text) {
                    debounce.restart()
                }
            }

            onTextChanged: {
                if (host.rebuilding || (!activeFocus && editor.text === rowData.text)) {
                    return
                }
                host.focusRow = index
                host.focusCursor = cursorPosition
                host.wantsFocus = true
                host.unsaved = Object.assign({}, host.unsaved, { [index]: editor.text })
                syncSlash()
                host.syncLink(index, editor, debounce)
            }

            // Moving the caret off the token — or back over it with Backspace — is the menu
            // losing its subject, not a command being cancelled.
            onCursorPositionChanged: {
                if (host.rebuilding || (host.slashRow !== index && host.slashRow !== -1)) {
                    return
                }
                syncSlash()
                host.syncLink(index, editor, debounce)
            }

            onInputMethodComposingChanged: {
                if (!inputMethodComposing) {
                    debounce.restart()
                }
            }

            Keys.onPressed: (event) => {
                // An image-only clipboard pastes the picture at the caret; any other clipboard
                // is the editor's own paste, untouched. The bridge answers which it was.
                if (event.key === Qt.Key_V && (event.modifiers & Qt.ControlModifier)
                        && (event.modifiers & (Qt.ShiftModifier | Qt.AltModifier)) === 0) {
                    if (host.pasteImage(index, editor)) {
                        debounce.stop()
                        event.accepted = true
                        return
                    }
                }
                // The completion list owns the navigation keys while it is up, just like the
                // slash menu below it.
                if (host.linkRow === index) {
                    const offset = host.linkCreateName !== "" ? 1 : 0
                    const count = host.linkItems.length + offset
                    if (event.key === Qt.Key_Down) {
                        if (count > 0) {
                            host.linkSelected = host.linkSelected < 0
                                ? 0 : (host.linkSelected + 1) % count
                        }
                        event.accepted = true
                        return
                    } else if (event.key === Qt.Key_Up) {
                        if (count > 0) {
                            host.linkSelected = host.linkSelected < 0
                                ? count - 1
                                : (host.linkSelected + count - 1) % count
                        }
                        event.accepted = true
                        return
                    } else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                        let picked
                        if (count > 0 && host.linkSelected >= 0) {
                            picked = offset > 0 && host.linkSelected === 0
                                ? host.linkCreateName
                                : host.linkItems[host.linkSelected - offset]
                        }
                        host.commitLink(picked)
                        event.accepted = true
                        return
                    } else if (event.key === Qt.Key_Escape) {
                        host.closeLinkMenu()
                        event.accepted = true
                        return
                    }
                }
                // The menu is open under this block, so it owns the navigation keys before the
                // block does: Enter picks a command instead of splitting, Up/Down move the
                // highlight instead of the caret, Esc leaves the token as ordinary text.
                if (host.slashRow === index && host.slashItems.length > 0) {
                    const count = host.slashItems.length
                    if (event.key === Qt.Key_Down) {
                        host.slashSelected = (host.slashSelected + 1) % count
                        event.accepted = true
                        return
                    } else if (event.key === Qt.Key_Up) {
                        host.slashSelected = (host.slashSelected + count - 1) % count
                        event.accepted = true
                        return
                    } else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                        debounce.stop()
                        host.pickSlash(host.slashSelected)
                        event.accepted = true
                        return
                    } else if (event.key === Qt.Key_Escape) {
                        host.dismissSlash(index, host.slashStart, host.slashEnd)
                        host.dropSlash()
                        if (!editor.inputMethodComposing) {
                            debounce.restart()
                        }
                        event.accepted = true
                        return
                    }
                } else if ((event.key === Qt.Key_Left || event.key === Qt.Key_Right)
                           && (event.modifiers & Qt.AltModifier)
                           && (event.modifiers
                               & (Qt.ControlModifier | Qt.ShiftModifier)) === 0) {
                    // TextEdit binds Alt+Left/Right to its own word movement. The browser-style
                    // shell convention claims them here so exactly one Back/Forward happens.
                    if (event.key === Qt.Key_Left) {
                        host.navigateBack()
                    } else {
                        host.navigateForward()
                    }
                    event.accepted = true
                } else if ((event.key === Qt.Key_Up || event.key === Qt.Key_Down)
                           && (event.modifiers
                               & (Qt.ControlModifier | Qt.AltModifier | Qt.ShiftModifier)) === 0
                           && editor.selectedText.length === 0) {
                    const up = event.key === Qt.Key_Up
                    const onEdge = up
                        ? editor.text.lastIndexOf("\n", editor.cursorPosition - 1) < 0
                        : editor.text.indexOf("\n", editor.cursorPosition) < 0
                    if (onEdge) {
                        const target = host.editableRowFrom(index, up ? -1 : 1)
                        if (target >= 0) {
                            host.focusCursor = up ? 1000000 : 0
                            host.wantsFocus = true
                            if (!host.focusBlock(target)) {
                                Qt.callLater(host.focusBlock, target)
                            }
                            event.accepted = true
                        }
                    }
                } else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                    debounce.stop()
                    if (event.modifiers & Qt.ControlModifier) {
                        // Ctrl+Enter makes a plain block a task, closes an open task, and reopens a
                        // done one — it never returns a task to plain.
                        host.rebuilding = true
                        journal.set_marker_with_content(
                            index,
                            rowData.marker === "TODO" ? "DONE" : "TODO",
                            editor.text)
                        event.accepted = true
                        return
                    }
                    if ((event.modifiers & Qt.ShiftModifier)
                            || journal.in_fence(editor.text, cursorPosition)) {
                        // A line break inside the block: a fence or a diagram needs one, while
                        // plain Enter must keep meaning "new block". Inside an open fence, Enter
                        // continues it — typing ``` should be all it takes.
                        editor.insert(editor.cursorPosition, "\n")
                        host.focusRow = index
                        host.focusCursor = editor.cursorPosition
                        host.wantsFocus = true
                        host.unsaved = Object.assign({}, host.unsaved, { [index]: editor.text })
                        debounce.restart()
                    } else {
                        host.rebuilding = true
                        host.focusRow = index + 1
                        host.focusCursor = 0
                        host.wantsFocus = true
                        journal.submit_block(index, cursorPosition, text)
                    }
                    event.accepted = true
                } else if (event.key === Qt.Key_B
                           && (event.modifiers & Qt.ControlModifier)) {
                    // TextEdit binds Ctrl+B to bold, but bold here is typed ** text.
                    // Claim the press so the delegate and the window shortcut together
                    // toggle the sidebar exactly once, wherever the key lands first.
                    if (host.claimShortcutAction()) {
                        host.sidebarOpen = !host.sidebarOpen
                    }
                    event.accepted = true
                } else if (event.key === Qt.Key_K
                           && (event.modifiers & Qt.ControlModifier)) {
                    // TextEdit binds Ctrl+K to delete-to-end-of-line: claim the press
                    // the same way, so search is focused once and no text is deleted.
                    if (host.claimShortcutAction()) {
                        host.focusSearch()
                    }
                    event.accepted = true
                } else if (event.key === Qt.Key_S
                           && (event.modifiers & Qt.ControlModifier)
                           && (event.modifiers & Qt.ShiftModifier)) {
                    host.scheduleCurrentBlock()
                    event.accepted = true
                } else if (event.key === Qt.Key_T
                           && (event.modifiers & Qt.ControlModifier)
                           && (event.modifiers & Qt.ShiftModifier)) {
                    // Claimed here like Ctrl+K and Ctrl+B, so the editor does nothing with it
                    // and the picker opens exactly once whichever path sees the key first.
                    if (host.claimShortcutAction()) {
                        host.toggleThemePicker()
                    }
                    event.accepted = true
                } else if (event.key === Qt.Key_R
                           && (event.modifiers & Qt.ControlModifier)
                           && (event.modifiers & Qt.ShiftModifier)) {
                    host.toggleRemoteDay()
                    event.accepted = true
                } else if (event.key === Qt.Key_Period
                           && (event.modifiers & Qt.ControlModifier)) {
                    // The window shortcut sees this press too, outside an editor; the claim
                    // inside foldCurrentBlock makes the two of them act exactly once.
                    host.foldCurrentBlock()
                    event.accepted = true
                } else if (event.key === Qt.Key_Tab) {
                    debounce.stop()
                    host.rebuilding = true
                    journal.edit(index, text)
                    journal.indent(index)
                    event.accepted = true
                } else if (event.key === Qt.Key_Backtab) {
                    debounce.stop()
                    host.rebuilding = true
                    journal.edit(index, text)
                    journal.outdent(index)
                    event.accepted = true
                } else if (event.key === Qt.Key_Backspace && text.length === 0) {
                    // Backspace on an empty block removes it; on a day's first block the
                    // core refuses to merge across days, so nothing is lost.
                    debounce.stop()
                    if (!rowData.placeholder) {
                        host.rebuilding = true
                        journal.remove(index)
                    }
                    event.accepted = true
                } else if (event.key === Qt.Key_Z && (event.modifiers & Qt.ControlModifier)) {
                    // TextEdit would swallow Ctrl+Z for its own per-widget undo, which knows
                    // nothing about block creation, indentation, or other days.
                    debounce.stop()
                    host.rebuilding = true
                    if (text !== rowData.text) {
                        journal.edit(index, text)
                    }
                    if (event.modifiers & Qt.ShiftModifier) {
                        journal.redo()
                    } else {
                        journal.undo()
                    }
                    event.accepted = true
                } else if (event.key === Qt.Key_Up) {
                    host.focusCursor = 0
                    host.focusBlock(index - 1)
                    event.accepted = true
                } else if (event.key === Qt.Key_Down) {
                    host.focusCursor = 0
                    host.focusBlock(index + 1)
                    event.accepted = true
                }
            }
        }

        // The same block, read rather than edited: marks gone, links still links. Clicking it
        // swaps in the editor and puts the caret where the click landed.
        TextEdit {
            id: rendered
            objectName: "blockRendered"
            visible: rowItem.isBlock && !rowItem.editing && rowData.text !== ""
            textFormat: TextEdit.RichText
            text: rowData.html
            readOnly: true
            selectByMouse: false
            anchors.left: markerBox.right
            anchors.leftMargin: 8
            anchors.right: scheduledChipBox.visible ? scheduledChipBox.left : parent.right
            anchors.rightMargin: 8
            anchors.verticalCenter: parent.verticalCenter
            color: rowData.marker === "DONE" ? theme.textFaint : theme.text
            font.family: host.noteFont
            font.pixelSize: theme.scaled(journal.note_size)
            font.strikeout: rowData.marker === "DONE"
            wrapMode: TextEdit.Wrap

            // The pointer turns into a hand over a link and stays an I-beam elsewhere. A TextEdit has
            // no `cursorShape` of its own, so the handler that owns the pointer asks the same hit test
            // the tap below uses, on every move.
            HoverHandler {
                objectName: "linkPointer"
                cursorShape: rendered.linkAt(point.position.x, point.position.y) === ""
                             ? Qt.IBeamCursor : Qt.PointingHandCursor
            }

            // A click on a link follows it; a click anywhere else starts editing there. The tap
            // handler takes the press, so the read-only view never gets to emit `linkActivated`
            // and the link is resolved here, with the same hit test the view uses.
            TapHandler {
                onSingleTapped: (event) => {
                    const link = rendered.linkAt(event.position.x, event.position.y)
                    if (link !== "") {
                        host.openLink(link)
                        return
                    }
                    const shown = rendered.positionAt(event.position.x, event.position.y)
                    host.beginEdit(index, journal.raw_position(rowData.text, rowData.images, shown))
                }
            }
        }

        // An agenda row is the same block seen from today: read it, or check it off here.
        Label {
            id: agendaText
            objectName: "summaryRow"
            visible: rowItem.isAgenda || rowItem.isReference || rowItem.isResultPage
            anchors.left: markerBox.right
            anchors.leftMargin: 8
            anchors.right: sourceLabel.visible ? sourceLabel.left : parent.right
            anchors.rightMargin: sourceLabel.visible ? 10 : 8
            anchors.verticalCenter: parent.verticalCenter
            height: parent.height
            verticalAlignment: Text.AlignVCenter
            clip: true
            // Summary rows are not edited, so they show the finished text: marks dropped and
            // links live.
            text: rowData.html === "" ? qsTr("(empty block)") : rowData.html
            textFormat: Text.RichText
            onLinkActivated: (link) => host.openLink(link)
            color: rowData.marker === "DONE" ? theme.textFaint : theme.text
            font.family: host.noteFont
            font.pixelSize: theme.scaled(journal.note_size)
            font.strikeout: rowData.marker === "DONE"
            elide: Text.ElideRight
            Accessible.role: rowItem.isResultPage ? Accessible.ListItem : Accessible.StaticText
            Accessible.name: rowData.text
        }

        // A page found by name opens with one click: this row is a result, not an editor.
        MouseArea {
            anchors.fill: agendaText
            enabled: rowItem.isResultPage
            cursorShape: Qt.PointingHandCursor
            onClicked: host.openPage(rowData.text)
        }

        Label {
            id: sourceLabel
            objectName: "sourceLabel"
            visible: rowItem.isAgenda || rowItem.isReference
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            leftPadding: theme.dvalue(6)
            rightPadding: theme.dvalue(6)
            topPadding: theme.dvalue(2)
            bottomPadding: theme.dvalue(2)
            background: Rectangle {
                radius: theme.dvalue(4)
                color: rowData.overdue ? theme.dangerBg : theme.chipBg
            }
            text: {
                if (rowItem.isReference) {
                    const isDate = /^\d{4}-\d{2}-\d{2}$/.test(rowData.source)
                    return isDate ? "from " + host.formatDay(rowData.source) : "from " + rowData.source
                }
                if (!rowItem.isAgenda) {
                    return ""
                }
                const day = host.formatDay(rowData.scheduled)
                const base = rowData.overdue
                             ? qsTr("Overdue \u00b7 %1").arg(day) : day
                const isDate = /^\d{4}-\d{2}-\d{2}$/.test(rowData.source)
                if (rowData.source === "" || rowData.source === rowData.scheduled) {
                    return base
                }
                return base + " \u00b7 from " + (isDate ? host.formatDay(rowData.source) : rowData.source)
            }
            color: rowData.overdue ? theme.danger : theme.textFaint
            font.pixelSize: theme.scaled(11)
            Accessible.role: rowItem.isReference ? Accessible.Button : Accessible.StaticText
            Accessible.name: rowItem.isReference
                             ? qsTr("Open the block this came from") : sourceLabel.text

        }

        // Only the "from …" label navigates, and the target sits over the label rather than
        // inside it: a MouseArea nested in a Label is not reliably hit.
        MouseArea {
            anchors.fill: sourceLabel
            anchors.margins: -4
            enabled: rowItem.isReference
            cursorShape: Qt.PointingHandCursor
            onClicked: host.openSource(rowData.blockId, rowData.source)
        }
    }

    Item {
        id: standupArea
        visible: rowItem.showsDayCloseStandup
        anchors.top: blockRow.bottom
        anchors.topMargin: theme.dvalue(4)
        anchors.left: blockRow.left
        anchors.leftMargin: markerBox.x + markerBox.width + 8
        width: standupButton.implicitWidth
        height: theme.dvalue(28)

        QuietButton {
            id: standupButton
            objectName: "dayCloseCopyStandup"
            text: qsTr("Copy standup")
            height: theme.dvalue(28)
            Accessible.name: qsTr("Copy standup for %1").arg(host.isoNextDay(rowItem.rowDate))
            onClicked: host.copyDayCloseStandupRoot(rowItem.rowBlockId, rowItem.rowDate)
        }
    }

    // A ```mermaid fence draws its diagram here, under the fence itself. A failed diagram keeps
    // the fence as code and says why in one quiet line.
    Column {
        id: diagramArea
        visible: (rowData.diagram !== "" || rowData.diagramError !== "")
                 && !rowItem.isHeading && !rowItem.isCollapsedMention
        anchors.top: blockRow.bottom
        anchors.topMargin: 8
        // A sibling, not the editor: an anchor target has to be a parent or a sibling.
        anchors.left: blockRow.left
        anchors.leftMargin: editor.x
        anchors.right: blockRow.right
        spacing: theme.dvalue(6)

        Rectangle {
            visible: rowData.diagram !== ""
            width: Math.min(diagramImg.implicitWidth + 16, diagramArea.width)
            height: diagramImg.height + 16
            color: theme.panel
            border.color: theme.rule
            radius: theme.dvalue(6)

            Image {
                id: diagramImg
                objectName: "diagram"
                visible: rowData.diagram !== ""
                anchors.centerIn: parent
                source: rowData.diagram
                width: Math.min(implicitWidth, Math.max(0, diagramArea.width - 16))
                height: implicitWidth > 0
                        ? Math.min(width * implicitHeight / implicitWidth, 420)
                        : 0
                fillMode: Image.PreserveAspectFit
                asynchronous: true
            }
        }

        Label {
            objectName: "diagramError"
            visible: rowData.diagramError !== ""
            text: rowData.diagramError
            color: theme.danger
            font.pixelSize: theme.scaled(12)
            width: parent.width
            leftPadding: theme.dvalue(10)
            rightPadding: theme.dvalue(10)
            topPadding: theme.dvalue(6)
            bottomPadding: theme.dvalue(6)
            wrapMode: Text.WrapAtWordBoundaryOrAnywhere
            background: Rectangle {
                color: theme.dangerBg
                border.color: theme.danger
                radius: theme.dvalue(6)
            }
        }
    }

    // A block's images draw here, under its line and beside the diagram column: the reference
    // does not appear in the text at rest, the picture below is its representation. The stored
    // pixel size reserves the aspect box, so the column does not jump as the file loads, and
    // the pictures stay drawn while the block is edited, as the diagram does.
    Column {
        id: imageArea
        objectName: "imageArea"
        visible: rowItem.rowImages.length > 0
                 && !rowItem.isHeading && !rowItem.isCollapsedMention
        anchors.top: diagramArea.visible ? diagramArea.bottom : blockRow.bottom
        anchors.topMargin: 8
        anchors.left: blockRow.left
        anchors.leftMargin: editor.x
        anchors.right: blockRow.right
        spacing: theme.dvalue(6)

        Repeater {
            model: rowItem.rowImages
            delegate: Item {
                id: picture
                required property var modelData
                // Column width and 420 DIP tall are the caps; the aspect box is reserved from
                // the stored size before a byte loads.
                readonly property real displayWidth: modelData.width > 0 && modelData.height > 0
                    ? Math.min(imageArea.width, modelData.width,
                               420 * modelData.width / modelData.height)
                    : imageArea.width
                readonly property real displayHeight: modelData.width > 0 && modelData.height > 0
                    ? displayWidth * modelData.height / modelData.width
                    : 0
                width: imageArea.width
                height: modelData.stored ? displayHeight : missingNote.implicitHeight

                Image {
                    objectName: "blockImage"
                    visible: picture.modelData.stored
                    source: picture.modelData.source
                    width: picture.displayWidth
                    height: picture.displayHeight
                    fillMode: Image.PreserveAspectFit
                    asynchronous: true
                    // One accessible element, named by its alt text, and no keyboard focus:
                    // the block text remains the editable, reachable form.
                    Accessible.role: Accessible.Graphic
                    Accessible.name: picture.modelData.alt
                }

                Label {
                    id: missingNote
                    objectName: "missingImage"
                    visible: !picture.modelData.stored
                    text: qsTr("image missing: %1").arg(picture.modelData.alt)
                    color: theme.danger
                    font.pixelSize: theme.scaled(12)
                    width: parent.width
                    leftPadding: theme.dvalue(10)
                    rightPadding: theme.dvalue(10)
                    topPadding: theme.dvalue(6)
                    bottomPadding: theme.dvalue(6)
                    wrapMode: Text.WrapAtWordBoundaryOrAnywhere
                    background: Rectangle {
                        color: theme.dangerBg
                        border.color: theme.danger
                        radius: theme.dvalue(6)
                    }
                }
            }
        }
    }

    // Dropping image files on a block appends them to its text. A heading or empty space has
    // no DropArea, so a drop there does nothing and no block is invented for it.
    DropArea {
        anchors.fill: parent
        enabled: rowItem.isBlock
        onEntered: (drag) => {
            drag.accepted = drag.hasUrls
        }
        onDropped: (drop) => {
            if (!drop.hasUrls) {
                return
            }
            const paths = []
            for (let i = 0; i < drop.urls.length; i++) {
                paths.push(host.localPath(drop.urls[i]))
            }
            host.dropImages(index, rowItem.editing ? editor.text : rowData.text, paths)
            drop.accept()
        }

        Rectangle {
            anchors.fill: parent
            visible: parent.containsDrag
            color: "transparent"
            border.color: theme.accent
            border.width: 1
            radius: theme.dvalue(6)
        }
    }
}
