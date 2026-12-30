import QtQuick
import QtQuick.Controls

// The reusable tree-line body inside AiReviewDialog: flat lines with a checkbox per line.
// Used only by /dump and the day-close / weekly-review / project-digest features.
Item {
    id: body
    property Theme theme
    property alias list: treeList
    property string listObjectName: "aiTreeList"
    property string checkObjectName: "aiTreeCheck"
    property string hitObjectName: "aiTreeCheckHit"
    property string rowObjectName: "aiTreeRow"
    property var checked: ({})
    readonly property int lineCount: treeModel.count
    property int selectedCount: 0
    signal selectionChanged()
    signal acceptRequested()
    signal rejectRequested()
    signal lineToggled(int index)

    property bool compact: false
    implicitHeight: treeList.height

    ListModel {
        id: treeModel
    }

    function setLines(lines) {
        treeModel.clear()
        const next = ({})
        for (let i = 0; i < lines.length; i++) {
            const line = lines[i] || ({})
            treeModel.append({
                "index": line.index !== undefined ? line.index : i,
                "depth": line.depth || 0,
                "text": line.text || "",
                "marker": line.marker || "",
                "scheduled": line.scheduled || "",
                "badge": line.badge || "",
                "note": line.note || "",
                "citations": citationLinks(line.citations || [])
            })
            next[i] = true
        }
        checked = next
        selectedCount = treeModel.count
        treeList.currentIndex = treeModel.count > 0 ? 0 : -1
        selectionChanged()
    }

    function countChecked(map) {
        let count = 0
        for (let i = 0; i < treeModel.count; i++) {
            if (map[i]) {
                count += 1
            }
        }
        return count
    }

    function selectionCount() {
        return countChecked(checked)
    }

    function isLineChecked(index) {
        return checked[index] === true
    }

    function setLineChecked(index, value, silent) {
        if (index < 0 || index >= treeModel.count) {
            return
        }
        if (checked[index] === value) {
            return
        }
        const next = Object.assign({}, checked)
        next[index] = value
        checked = next
        selectedCount = countChecked(next)
        selectionChanged()
        if (!silent) {
            lineToggled(index)
        }
    }

    function toggle(index) {
        if (index < 0 || index >= treeModel.count) {
            return
        }
        const value = !checked[index]
        let next = Object.assign({}, checked)
        next[index] = value
        if (!value) {
            const depth = treeModel.get(index).depth
            for (let i = index + 1; i < treeModel.count; i++) {
                if (treeModel.get(i).depth <= depth) {
                    break
                }
                next[i] = false
            }
        }
        checked = next
        selectedCount = countChecked(next)
        selectionChanged()
        lineToggled(index)
    }

    function acceptedIndices() {
        let out = []
        for (let i = 0; i < treeModel.count; i++) {
            if (checked[i]) {
                out.push(i)
            }
        }
        return out
    }

    function citationLinks(citations) {
        if (!citations || citations.length === 0) {
            return ""
        }
        const out = []
        for (let i = 0; i < citations.length; i++) {
            out.push("[[" + citations[i] + "]]")
        }
        return out.join(" ")
    }

    function rowAccessibleName(index) {
        const line = treeModel.get(index)
        if (!line) {
            return ""
        }
        const parts = [line.text]
        if (line.marker !== "") parts.push(line.marker)
        if (line.scheduled !== "") parts.push(line.scheduled)
        if (line.badge !== "") parts.push(line.badge)
        if (line.note !== "") parts.push(line.note)
        if (line.citations !== "") {
            parts.push(line.citations)
        }
        return parts.join(" ")
    }

    function focusList() {
        treeList.forceActiveFocus()
    }

    ListView {
        id: treeList
        objectName: body.listObjectName
        width: parent.width
        height: Math.min(contentHeight, theme.dvalue(compact ? 260 : 380))
        clip: true
        focus: true
        model: treeModel

        Keys.onPressed: (event) => {
            if (event.key === Qt.Key_Space) {
                if (treeList.currentIndex >= 0) {
                    body.toggle(treeList.currentIndex)
                }
                event.accepted = true
            } else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                body.acceptRequested()
                event.accepted = true
            } else if (event.key === Qt.Key_Escape) {
                body.rejectRequested()
                event.accepted = true
            }
        }

        delegate: Item {
            id: treeRow
            objectName: body.rowObjectName
            width: treeList.width
            height: (model.citations !== "" || model.note !== "")
                    ? theme.dvalue(46) : theme.dvalue(30)

            Accessible.role: Accessible.ListItem
            Accessible.name: body.rowAccessibleName(index)
            Accessible.selectable: true
            Accessible.selected: body.checked[index] === true

            Rectangle {
                id: treeCheck
                objectName: body.checkObjectName
                x: 4 + model.depth * 18
                y: (model.citations !== "" || model.note !== "")
                   ? theme.dvalue(13) : (parent.height - height) / 2
                width: theme.dvalue(16)
                height: theme.dvalue(16)
                radius: theme.dvalue(3)
                color: body.checked[index] ? theme.accent : "transparent"
                border.color: body.checked[index] ? theme.accent : theme.border

                Accessible.role: Accessible.CheckBox
                Accessible.name: qsTr("Select %1").arg(model.text)
                Accessible.checkable: true
                Accessible.checked: body.checked[index] === true

                Label {
                    anchors.centerIn: parent
                    visible: body.checked[index] === true
                    text: "\u2713"
                    color: theme.page
                    font.pixelSize: theme.scaled(11)
                }
            }

            // The 24x24 target around the 16x16 box.
            Item {
                objectName: body.hitObjectName
                anchors.centerIn: treeCheck
                width: theme.dvalue(24)
                height: theme.dvalue(24)

                TapHandler {
                    onTapped: body.toggle(index)
                }
            }

            Column {
                id: treeLineColumn
                x: treeCheck.x + theme.dvalue(24)
                width: parent.width - x - theme.dvalue(8)
                spacing: theme.dvalue(2)
                anchors.verticalCenter: parent.verticalCenter

                Row {
                    id: treeLine
                    width: parent.width
                    spacing: theme.dvalue(8)

                    Label {
                        width: parent.width
                               - (treeMarker.visible ? treeMarker.width + treeLine.spacing : 0)
                               - (treeSchedule.visible ? treeSchedule.width + treeLine.spacing : 0)
                               - (treeBadge.visible ? treeBadge.width + treeLine.spacing : 0)
                        text: model.text
                        color: theme.text
                        font.pixelSize: theme.scaled(13)
                        elide: Text.ElideRight
                    }

                    Label {
                        id: treeMarker
                        visible: model.marker !== ""
                        width: theme.dvalue(40)
                        text: model.marker
                        color: theme.accent
                        font.pixelSize: theme.scaled(11)
                        font.bold: true
                    }

                    Label {
                        id: treeSchedule
                        visible: model.scheduled !== ""
                        width: theme.dvalue(82)
                        text: model.scheduled
                        color: theme.textMuted
                        font.pixelSize: theme.scaled(11)
                    }

                    Item {
                        id: treeBadge
                        objectName: "aiTreeBadge"
                        visible: model.badge !== ""
                        width: treeBadgeLabel.implicitWidth + theme.dvalue(8)
                        height: treeBadgeLabel.implicitHeight + theme.dvalue(2)

                        Rectangle {
                            anchors.fill: parent
                            color: theme.hover
                            radius: theme.dvalue(3)
                        }

                        Label {
                            id: treeBadgeLabel
                            objectName: "aiTreeBadgeText"
                            anchors.centerIn: parent
                            text: model.badge
                            color: theme.textMuted
                            font.pixelSize: theme.scaled(11)
                        }
                    }
                }

                Row {
                    id: treeSecondLine
                    width: parent.width
                    spacing: theme.dvalue(6)
                    visible: model.note !== "" || model.citations !== ""

                    Label {
                        id: treeNote
                        objectName: "aiTreeNote"
                        visible: model.note !== ""
                        text: model.note
                        color: theme.textMuted
                        font.pixelSize: theme.scaled(11)
                        wrapMode: Text.NoWrap
                    }

                    Label {
                        id: treeCitations
                        objectName: "aiTreeCitations"
                        visible: model.citations !== ""
                        width: parent.width - (treeNote.visible ? treeNote.width + treeSecondLine.spacing : 0)
                        text: model.citations
                        color: theme.textMuted
                        font.pixelSize: theme.scaled(11)
                        wrapMode: Text.WordWrap
                    }
                }
            }
        }
    }
}
