import QtQuick
import QtQuick.Controls

Item {
    id: board
    required property QtObject palette
    required property var bridge

    property var boardData: ({ "nodes": [], "edges": [], "width": 640, "height": 480, "name": "" })
    property var nodes: []
    property var edges: []
    property real zoom: 1
    property real panX: 0
    property real panY: 0
    property var selected: ({})
    property int selectedEdge: -1
    property int editingNode: -1
    property int connectFrom: -1
    property bool connectMode: false
    property var connectDrag: null
    property var marquee: null
    property var searchHits: []
    property bool pickerOpen: false
    property string pickerQuery: ""

    function reload() {
        try {
            boardData = JSON.parse(bridge.board)
        } catch (error) {
            boardData = ({ "nodes": [], "edges": [], "width": 640, "height": 480, "name": "" })
        }
        nodes = boardData.nodes || []
        edges = boardData.edges || []
        var kept = ({})
        for (var index = 0; index < nodes.length; index++) {
            if (selected[nodes[index].nodeId]) kept[nodes[index].nodeId] = true
        }
        selected = kept
        if (editingNode >= 0 && !nodeById(editingNode)) editingNode = -1
        if (selectedEdge >= 0 && !edgeById(selectedEdge)) selectedEdge = -1
        Qt.callLater(function () { fitIfNeeded() })
    }

    function nodeById(id) {
        for (var index = 0; index < nodes.length; index++) {
            if (nodes[index].nodeId === id) return nodes[index]
        }
        return null
    }

    function edgeById(id) {
        for (var index = 0; index < edges.length; index++) {
            if (edges[index].edgeId === id) return edges[index]
        }
        return null
    }

    function boardPoint(sx, sy) {
        return { x: (sx - panX) / zoom, y: (sy - panY) / zoom }
    }

    function viewportCenter() {
        return boardPoint(viewport.width / 2, viewport.height / 2)
    }

    function selectOnly(id) {
        var next = ({})
        next[id] = true
        selected = next
        selectedEdge = -1
    }

    function toggleSelect(id) {
        var next = ({})
        for (var key in selected) next[key] = selected[key]
        if (next[id]) delete next[id]
        else next[id] = true
        selected = next
    }

    function clearSelection() {
        selected = ({})
        selectedEdge = -1
    }

    function selectedIds() {
        var ids = []
        for (var key in selected) ids.push(Number(key))
        return ids
    }

    function addCardAt(sx, sy) {
        var point = boardPoint(sx, sy)
        bridge.board_add_card(point.x - 120, point.y - 30, qsTr("New card"))
    }

    function addNoteAt(sx, sy) {
        var point = boardPoint(sx, sy)
        bridge.board_add_note(point.x - 120, point.y - 60, qsTr("New note"))
    }

    function addShape(kind) {
        var point = viewportCenter()
        bridge.board_add_shape(kind, point.x - 60, point.y - 40, 120, 80)
    }

    function addPortal(blockId) {
        var point = viewportCenter()
        bridge.board_add_portal(blockId, point.x - 120, point.y - 30)
        pickerOpen = false
    }

    function connectClick(id) {
        if (connectFrom < 0) {
            connectFrom = id
            return
        }
        if (connectFrom !== id) {
            bridge.board_add_edge(connectFrom, id)
        }
        connectFrom = -1
        connectMode = false
    }

    function nodeAt(x, y) {
        for (var index = nodes.length - 1; index >= 0; index--) {
            var node = nodes[index]
            if (x >= node.x && x <= node.x + node.w && y >= node.y && y <= node.y + node.h) {
                return node.nodeId
            }
        }
        return -1
    }

    function finishConnect(x, y) {
        var target = nodeAt(x, y)
        if (connectFrom >= 0 && target >= 0 && target !== connectFrom) {
            bridge.board_add_edge(connectFrom, target)
        }
        connectFrom = -1
        connectDrag = null
    }

    function editNode(node) {
        editingNode = node.nodeId
    }

    function commitEdit(node, text) {
        if (node.kind === "card" && node.blockId >= 0) {
            bridge.edit_block(node.blockId, text)
        } else if (node.kind === "shape") {
            bridge.board_set_text(node.nodeId, text)
        }
        editingNode = -1
    }

    function commitDrag(id, x, y) {
        var node = nodeById(id)
        if (!node) return
        var dx = x - node.x
        var dy = y - node.y
        var frames = []
        var ids = selectedIds()
        if (ids.length === 0) ids = [id]
        for (var index = 0; index < ids.length; index++) {
            var other = nodeById(ids[index])
            if (!other) continue
            frames.push({
                id: other.nodeId,
                x: other.nodeId === id ? x : other.x + dx,
                y: other.nodeId === id ? y : other.y + dy,
                w: other.w,
                h: other.h
            })
        }
        bridge.board_set_frames(JSON.stringify(frames))
    }

    function commitResize(id, x, y, w, h) {
        bridge.board_set_frames(JSON.stringify([{ id: id, x: x, y: y, w: w, h: h }]))
    }

    function deleteSelection() {
        var ids = selectedIds()
        if (ids.length > 0) bridge.board_delete(JSON.stringify(ids))
        else if (selectedEdge >= 0) bridge.board_remove_edges(JSON.stringify([selectedEdge]))
        clearSelection()
    }

    function edgeAt(bx, by) {
        var tolerance = 8 / zoom
        for (var index = 0; index < edges.length; index++) {
            var edge = edges[index]
            var dx = edge.bx - edge.ax
            var dy = edge.by - edge.ay
            var length = dx * dx + dy * dy
            var t = length === 0 ? 0 : Math.max(0, Math.min(1, ((bx - edge.ax) * dx + (by - edge.ay) * dy) / length))
            var px = edge.ax + t * dx
            var py = edge.ay + t * dy
            if (Math.sqrt((bx - px) * (bx - px) + (by - py) * (by - py)) <= tolerance) return edge.edgeId
        }
        return -1
    }

    function fit() {
        if (nodes.length === 0) {
            zoom = 1
            panX = 0
            panY = 0
            return
        }
        var minX = nodes[0].x, minY = nodes[0].y, maxX = nodes[0].x + nodes[0].w, maxY = nodes[0].y + nodes[0].h
        for (var index = 1; index < nodes.length; index++) {
            minX = Math.min(minX, nodes[index].x)
            minY = Math.min(minY, nodes[index].y)
            maxX = Math.max(maxX, nodes[index].x + nodes[index].w)
            maxY = Math.max(maxY, nodes[index].y + nodes[index].h)
        }
        var width = Math.max(1, maxX - minX + 120)
        var height = Math.max(1, maxY - minY + 120)
        zoom = Math.max(0.25, Math.min(2, Math.min(viewport.width / width, viewport.height / height)))
        panX = viewport.width / 2 - (minX + maxX) / 2 * zoom
        panY = viewport.height / 2 - (minY + maxY) / 2 * zoom
    }

    function fitIfNeeded() {
        if (nodes.length > 0 && panX === 0 && panY === 0 && zoom === 1) fit()
    }

    function refreshHits() {
        try {
            var parsed = JSON.parse(bridge.hits)
            searchHits = (parsed.hits || []).filter(function (hit) { return hit.kind === "block" })
        } catch (error) {
            searchHits = []
        }
    }

    function runSearch(query) {
        pickerQuery = query
        bridge.search(query)
    }

    Connections {
        target: bridge
        function onBoardChanged() { board.reload() }
        function onHitsChanged() { board.refreshHits() }
    }

    component BoardButton: Button {
        id: control
        property bool active: false
        leftPadding: 7
        rightPadding: 7
        topPadding: 3
        bottomPadding: 3
        background: Rectangle {
            color: control.active || control.hovered ? board.palette.hover : "transparent"
            border.color: control.active ? board.palette.accent : board.palette.border
            radius: 5
        }
        contentItem: Label {
            text: control.text
            color: board.palette.text
            font.pixelSize: 11
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
        }
    }

    Rectangle {
        id: toolbar
        anchors.top: parent.top
        anchors.left: parent.left
        anchors.right: parent.right
        height: 88
        color: board.palette.panel

        Column {
            anchors.fill: parent
            anchors.margins: 4
            spacing: 2

            Row {
                width: parent.width
                spacing: 4

                Label {
                    text: board.boardData.name || qsTr("Board")
                    color: board.palette.text
                    font.pixelSize: 14
                    font.bold: true
                    rightPadding: 8
                    verticalAlignment: Text.AlignVCenter
                    height: 26
                }
                BoardButton { objectName: "boardAddCard"; text: qsTr("Card"); onClicked: board.addCardAt(viewport.width / 2, viewport.height / 2) }
                BoardButton { objectName: "boardAddNote"; text: qsTr("Note"); onClicked: board.addNoteAt(viewport.width / 2, viewport.height / 2) }
                BoardButton { objectName: "boardAddPortal"; text: qsTr("Portal"); onClicked: { board.pickerOpen = true; board.runSearch("") } }
                BoardButton { objectName: "boardAddRect"; text: qsTr("Rect"); onClicked: board.addShape("rect") }
                BoardButton { objectName: "boardAddEllipse"; text: qsTr("Ellipse"); onClicked: board.addShape("ellipse") }
                BoardButton { objectName: "boardAddDiamond"; text: qsTr("Diamond"); onClicked: board.addShape("diamond") }
            }

            Row {
                width: parent.width
                spacing: 4

                BoardButton { objectName: "boardConnect"; text: qsTr("Arrow"); active: board.connectMode; onClicked: { board.connectMode = !board.connectMode; board.connectFrom = -1 } }
                BoardButton { objectName: "boardArrange"; text: qsTr("Arrange"); onClicked: bridge.board_arrange() }
                BoardButton { objectName: "boardDelete"; text: qsTr("Delete"); onClicked: board.deleteSelection() }

                Label {
                    text: board.nodes.length + qsTr(" nodes · ") + board.edges.length + qsTr(" edges")
                    color: board.palette.textGhost
                    font.pixelSize: 11
                    rightPadding: 8
                    verticalAlignment: Text.AlignVCenter
                    height: 24
                }
                BoardButton { text: qsTr("−"); onClicked: board.zoom = Math.max(0.25, board.zoom / 1.2) }
                BoardButton { text: Math.round(board.zoom * 100) + "%"; onClicked: board.zoom = 1 }
                BoardButton { text: qsTr("+"); onClicked: board.zoom = Math.min(2, board.zoom * 1.2) }
                BoardButton { objectName: "boardFit"; text: qsTr("Fit"); onClicked: board.fit() }
                BoardButton { objectName: "boardOutline"; text: qsTr("Outline"); onClicked: bridge.show_outline(board.boardData.name) }
            }
        }
    }

    Item {
        id: viewport
        anchors.top: toolbar.bottom
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        clip: true
        focus: true

        MouseArea {
            id: surface
            anchors.fill: parent
            acceptedButtons: Qt.LeftButton | Qt.MiddleButton
            property bool panning: false
            property real lastX: 0
            property real lastY: 0
            property real marqueeX: 0
            property real marqueeY: 0

            onPressed: (mouse) => {
                viewport.forceActiveFocus()
                if (mouse.button === Qt.MiddleButton) {
                    panning = true
                    lastX = mouse.x
                    lastY = mouse.y
                    return
                }
                panning = false
                board.clearSelection()
                marqueeX = mouse.x
                marqueeY = mouse.y
                board.marquee = { x0: mouse.x, y0: mouse.y, x1: mouse.x, y1: mouse.y }
            }
            onPositionChanged: (mouse) => {
                if (panning) {
                    board.panX += mouse.x - lastX
                    board.panY += mouse.y - lastY
                    lastX = mouse.x
                    lastY = mouse.y
                } else if (board.marquee) {
                    board.marquee = { x0: marqueeX, y0: marqueeY, x1: mouse.x, y1: mouse.y }
                }
            }
            onReleased: (mouse) => {
                if (panning) {
                    panning = false
                    return
                }
                if (board.marquee) {
                    var a = board.boardPoint(board.marquee.x0, board.marquee.y0)
                    var b = board.boardPoint(board.marquee.x1, board.marquee.y1)
                    var left = Math.min(a.x, b.x), top = Math.min(a.y, b.y)
                    var right = Math.max(a.x, b.x), bottom = Math.max(a.y, b.y)
                    var next = ({})
                    for (var index = 0; index < board.nodes.length; index++) {
                        var node = board.nodes[index]
                        if (node.x < right && node.x + node.w > left && node.y < bottom && node.y + node.h > top) {
                            next[node.nodeId] = true
                        }
                    }
                    board.selected = next
                }
                board.marquee = null
            }
            onClicked: (mouse) => {
                var point = board.boardPoint(mouse.x, mouse.y)
                var edge = board.edgeAt(point.x, point.y)
                if (edge >= 0) {
                    board.selectedEdge = edge
                    board.selected = ({})
                }
            }
            onDoubleClicked: (mouse) => {
                var point = board.boardPoint(mouse.x, mouse.y)
                if (board.edgeAt(point.x, point.y) < 0) {
                    bridge.board_add_card(point.x - 120, point.y - 30, qsTr("New card"))
                }
            }
            onWheel: (wheel) => {
                if (wheel.modifiers & Qt.ControlModifier) {
                    var before = board.boardPoint(wheel.x, wheel.y)
                    var factor = wheel.angleDelta.y > 0 ? 1.1 : 1 / 1.1
                    board.zoom = Math.max(0.25, Math.min(2, board.zoom * factor))
                    var after = board.boardPoint(wheel.x, wheel.y)
                    board.panX += (after.x - before.x) * board.zoom
                    board.panY += (after.y - before.y) * board.zoom
                } else {
                    board.panX += wheel.angleDelta.y + wheel.angleDelta.x
                }
            }
        }

        Item {
            id: world
            x: board.panX
            y: board.panY
            width: Math.max(2400, board.boardData.width || 0)
            height: Math.max(1600, board.boardData.height || 0)
            scale: board.zoom
            transformOrigin: Item.TopLeft

            Canvas {
                id: grid
                anchors.fill: parent
                onPaint: {
                    var ctx = getContext("2d")
                    ctx.clearRect(0, 0, width, height)
                    ctx.fillStyle = board.palette.rule
                    for (var x = 0; x < width; x += 32) {
                        for (var y = 0; y < height; y += 32) {
                            ctx.fillRect(x, y, 1, 1)
                        }
                    }
                }
            }

            Repeater {
                model: board.edges
                delegate: Canvas {
                    x: 0
                    y: 0
                    width: world.width
                    height: world.height
                    z: 0
                    onPaint: {
                        var edge = modelData
                        var ctx = getContext("2d")
                        ctx.clearRect(0, 0, width, height)
                        ctx.strokeStyle = edge.style === "dashed" ? board.palette.textGhost : board.palette.accent
                        ctx.fillStyle = board.palette.accent
                        ctx.lineWidth = 2
                        ctx.beginPath()
                        ctx.moveTo(edge.ax, edge.ay)
                        ctx.lineTo(edge.bx, edge.by)
                        ctx.stroke()
                        if (edge.arrow !== "none") {
                            var dx = edge.bx - edge.ax
                            var dy = edge.by - edge.ay
                            var length = Math.sqrt(dx * dx + dy * dy)
                            if (length > 0) {
                                var ux = dx / length, uy = dy / length
                                var px = -uy, py = ux
                                ctx.beginPath()
                                ctx.moveTo(edge.bx, edge.by)
                                ctx.lineTo(edge.bx - ux * 12 + px * 5, edge.by - uy * 12 + py * 5)
                                ctx.lineTo(edge.bx - ux * 12 - px * 5, edge.by - uy * 12 - py * 5)
                                ctx.closePath()
                                ctx.fill()
                            }
                        }
                    }
                }
            }

            Repeater {
                model: board.edges
                delegate: Text {
                    x: modelData.labelX
                    y: modelData.labelY
                    z: 1
                    visible: modelData.label !== ""
                    text: modelData.label
                    color: board.palette.textMuted
                    font.pixelSize: 11
                }
            }

            Repeater {
                model: board.nodes
                delegate: Item {
                    id: nodeItem
                    objectName: "boardNode"
                    property var node: modelData
                    x: node.x
                    y: node.y
                    width: node.w
                    height: node.h
                    z: index + 2

                    Rectangle {
                        anchors.fill: parent
                        visible: node.kind === "card"
                        color: node.fill === "none" ? board.palette.page : board.palette[node.fill]
                        border.color: board.selected[node.nodeId] ? board.palette.accent : board.palette.border
                        border.width: board.selected[node.nodeId] ? 2 : 1
                        radius: 6
                    }

                    Canvas {
                        anchors.fill: parent
                        visible: node.kind === "shape"
                        onPaint: {
                            var ctx = getContext("2d")
                            ctx.clearRect(0, 0, width, height)
                            ctx.strokeStyle = board.selected[node.nodeId]
                                    ? board.palette.accent
                                    : (board.palette[node.stroke] || board.palette.border)
                            ctx.fillStyle = node.fill === "none"
                                    ? "transparent"
                                    : board.palette[node.fill]
                            ctx.lineWidth = Math.max(1, node.strokeWidth)
                            ctx.beginPath()
                            if (node.shape === "ellipse") {
                                ctx.ellipse(width / 2, height / 2, width / 2 - 1, height / 2 - 1, 0, 0, 2 * Math.PI)
                            } else if (node.shape === "diamond") {
                                ctx.moveTo(width / 2, 1)
                                ctx.lineTo(width - 1, height / 2)
                                ctx.lineTo(width / 2, height - 1)
                                ctx.lineTo(1, height / 2)
                                ctx.closePath()
                            } else {
                                ctx.rect(1, 1, width - 2, height - 2)
                            }
                            if (node.fill !== "none") ctx.fill()
                            ctx.stroke()
                        }
                    }

                    Text {
                        objectName: "boardCardText"
                        anchors.fill: parent
                        anchors.margins: 8
                        visible: node.kind === "card" && !node.missing
                                && board.editingNode !== node.nodeId
                        text: node.html
                        textFormat: Text.RichText
                        color: board.palette.text
                        wrapMode: Text.Wrap
                        elide: Text.ElideRight
                        clip: true
                    }

                    Text {
                        objectName: "boardShapeText"
                        anchors.centerIn: parent
                        width: parent.width - 12
                        visible: node.kind === "shape" && board.editingNode !== node.nodeId
                        text: node.text
                        color: board.palette.text
                        font.pixelSize: 12
                        horizontalAlignment: Text.AlignHCenter
                        wrapMode: Text.Wrap
                    }

                    Image {
                        anchors.fill: parent
                        anchors.margins: 6
                        visible: node.diagram !== ""
                        source: node.diagram
                        fillMode: Image.PreserveAspectFit
                    }

                    Text {
                        anchors.centerIn: parent
                        visible: node.missing
                        text: qsTr("Missing block")
                        color: board.palette.danger
                        font.pixelSize: 12
                    }

                    Text {
                        visible: node.source !== "" && node.source !== board.boardData.name
                        anchors.left: parent.left
                        anchors.top: parent.top
                        anchors.margins: 6
                        text: node.source
                        color: board.palette.textGhost
                        font.pixelSize: 10
                    }

                    Text {
                        visible: node.marker !== ""
                        anchors.right: parent.right
                        anchors.top: parent.top
                        anchors.margins: 6
                        text: node.marker
                        color: board.palette.warning
                        font.pixelSize: 10
                        font.bold: true
                    }

                    Text {
                        visible: node.scheduled !== ""
                        anchors.right: parent.right
                        anchors.bottom: parent.bottom
                        anchors.margins: 6
                        text: node.scheduled
                        color: board.palette.textGhost
                        font.pixelSize: 10
                    }

                    MouseArea {
                        anchors.fill: parent
                        acceptedButtons: Qt.LeftButton
                        drag.target: board.connectMode ? null : nodeItem
                        drag.axis: Drag.XAndYAxis
                        onClicked: (mouse) => {
                            viewport.forceActiveFocus()
                            if (board.connectMode) {
                                board.connectClick(node.nodeId)
                            } else if (mouse.modifiers & Qt.ShiftModifier) {
                                board.toggleSelect(node.nodeId)
                            } else {
                                board.selectOnly(node.nodeId)
                            }
                        }
                        onDoubleClicked: board.editNode(node)
                        onReleased: {
                            if (!board.connectMode && (nodeItem.x !== node.x || nodeItem.y !== node.y)) {
                                board.commitDrag(node.nodeId, nodeItem.x, nodeItem.y)
                            }
                        }
                    }

                    Rectangle {
                        visible: board.selected[node.nodeId] && node.kind !== "shape"
                        width: 12
                        height: 12
                        anchors.right: parent.right
                        anchors.bottom: parent.bottom
                        color: board.palette.accent
                        radius: 2
                        MouseArea {
                            anchors.fill: parent
                            property real startW: 0
                            property real startH: 0
                            property real startX: 0
                            property real startY: 0
                            onPressed: (mouse) => {
                                startW = nodeItem.width
                                startH = nodeItem.height
                                startX = mouse.x
                                startY = mouse.y
                            }
                            onPositionChanged: (mouse) => {
                                if (mouse.buttons & Qt.LeftButton) {
                                    nodeItem.width = Math.max(120, startW + mouse.x - startX)
                                    nodeItem.height = Math.max(44, startH + mouse.y - startY)
                                }
                            }
                            onReleased: board.commitResize(node.nodeId, nodeItem.x, nodeItem.y, nodeItem.width, nodeItem.height)
                        }
                    }

                    Rectangle {
                        visible: board.selected[node.nodeId] && board.editingNode !== node.nodeId
                        width: 16
                        height: 16
                        radius: 8
                        color: board.palette.accent
                        border.color: board.palette.page
                        border.width: 2
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        anchors.rightMargin: -8
                        z: 30
                        MouseArea {
                            anchors.fill: parent
                            cursorShape: Qt.CrossCursor
                            property bool dragging: false
                            property real startX: 0
                            property real startY: 0
                            onPressed: {
                                dragging = true
                                board.connectFrom = node.nodeId
                                var p = mapToItem(world, mouse.x, mouse.y)
                                startX = p.x
                                startY = p.y
                                board.connectDrag = { x1: p.x, y1: p.y, x2: p.x, y2: p.y }
                            }
                            onPositionChanged: (mouse) => {
                                if (!dragging) return
                                var p = mapToItem(world, mouse.x, mouse.y)
                                board.connectDrag = { x1: startX, y1: startY, x2: p.x, y2: p.y }
                            }
                            onReleased: {
                                if (!dragging) return
                                dragging = false
                                var p = mapToItem(world, mouse.x, mouse.y)
                                board.finishConnect(p.x, p.y)
                            }
                        }
                    }

                    Rectangle {
                        anchors.fill: cardEditor
                        visible: cardEditor.visible
                        color: board.palette.page
                        radius: 6
                        z: 19
                    }

                    TextEdit {
                        id: cardEditor
                        objectName: "boardNodeEditor"
                        visible: board.editingNode === node.nodeId
                        x: 6
                        y: 6
                        width: parent.width - 12
                        height: parent.height - 12
                        z: 20
                        text: node.kind === "shape" ? node.text : node.raw
                        color: board.palette.text
                        selectionColor: board.palette.accent
                        wrapMode: TextEdit.Wrap
                        clip: true
                        onVisibleChanged: if (visible) forceActiveFocus()
                        onActiveFocusChanged: {
                            if (!activeFocus && board.editingNode === node.nodeId) {
                                board.commitEdit(node, text)
                            }
                        }
                        Keys.onPressed: (event) => {
                            if (event.key === Qt.Key_Escape) {
                                board.editingNode = -1
                                event.accepted = true
                            } else if (event.key === Qt.Key_Return && !(event.modifiers & Qt.ShiftModifier)) {
                                board.commitEdit(node, text)
                                event.accepted = true
                            }
                        }
                    }
                }
            }
        }

        Canvas {
            id: linkLine
            anchors.fill: parent
            z: 50
            visible: board.connectDrag !== null
            property var drag: board.connectDrag
            onDragChanged: requestPaint()
            onVisibleChanged: requestPaint()
            onPaint: {
                var ctx = getContext("2d")
                ctx.clearRect(0, 0, width, height)
                if (!drag) return
                ctx.strokeStyle = board.palette.accent
                ctx.lineWidth = 2
                ctx.beginPath()
                ctx.moveTo(drag.x1, drag.y1)
                ctx.lineTo(drag.x2, drag.y2)
                ctx.stroke()
            }
        }

        Rectangle {
            visible: board.marquee !== null
            x: board.marquee ? Math.min(board.marquee.x0, board.marquee.x1) : 0
            y: board.marquee ? Math.min(board.marquee.y0, board.marquee.y1) : 0
            width: board.marquee ? Math.abs(board.marquee.x1 - board.marquee.x0) : 0
            height: board.marquee ? Math.abs(board.marquee.y1 - board.marquee.y0) : 0
            color: Qt.rgba(board.palette.accent.r, board.palette.accent.g, board.palette.accent.b, 0.12)
            border.color: board.palette.accent
            z: 1000
        }

        TextField {
            visible: board.selectedEdge >= 0 && board.edgeById(board.selectedEdge) !== null
            x: board.edgeById(board.selectedEdge) ? board.edgeById(board.selectedEdge).labelX * board.zoom + board.panX : 0
            y: board.edgeById(board.selectedEdge) ? board.edgeById(board.selectedEdge).labelY * board.zoom + board.panY : 0
            width: 140
            z: 2000
            text: board.edgeById(board.selectedEdge) ? board.edgeById(board.selectedEdge).label : ""
            color: board.palette.text
            selectionColor: board.palette.accent
            background: Rectangle { color: board.palette.page; border.color: board.palette.border; radius: 4 }
            onVisibleChanged: if (visible) forceActiveFocus()
            onAccepted: {
                bridge.board_set_edge_label(board.selectedEdge, text)
                board.selectedEdge = -1
            }
            onActiveFocusChanged: if (!activeFocus && visible) board.selectedEdge = -1
        }

        Keys.onPressed: (event) => {
            if (event.key === Qt.Key_Delete || event.key === Qt.Key_Backspace) {
                board.deleteSelection()
                event.accepted = true
            } else if (event.key === Qt.Key_Escape) {
                board.clearSelection()
                board.connectMode = false
                board.connectFrom = -1
                event.accepted = true
            } else if (event.key === Qt.Key_Tab) {
                if (board.nodes.length > 0) {
                    var ids = board.selectedIds()
                    var current = ids.length > 0 ? board.nodes.findIndex(function (n) { return n.nodeId === ids[0] }) : -1
                    var next = board.nodes[(current + 1) % board.nodes.length]
                    board.selectOnly(next.nodeId)
                }
                event.accepted = true
            }
        }
    }

    Popup {
        id: picker
        visible: board.pickerOpen
        modal: true
        focus: true
        anchors.centerIn: parent
        width: 380
        height: 340
        padding: 10
        background: Rectangle { color: board.palette.page; border.color: board.palette.border; radius: 8 }
        onClosed: board.pickerOpen = false
        onOpened: pickerField.forceActiveFocus()

        Column {
            anchors.fill: parent
            spacing: 8

            Label { text: qsTr("Add a block as a portal"); color: board.palette.text; font.pixelSize: 13; font.bold: true }
            TextField {
                id: pickerField
                objectName: "boardPortalField"
                width: parent.width
                placeholderText: qsTr("Search blocks")
                color: board.palette.text
                selectionColor: board.palette.accent
                background: Rectangle { color: board.palette.page; border.color: board.palette.border; radius: 4 }
                onTextChanged: searchTimer.restart()
            }
            ListView {
                width: parent.width
                height: parent.height - 80
                clip: true
                model: board.searchHits
                delegate: Item {
                    required property var modelData
                    width: parent.width
                    height: 38
                    Rectangle { anchors.fill: parent; color: hover.hovered ? board.palette.hover : "transparent"; radius: 4 }
                    Text {
                        objectName: "boardPortalHit"
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        text: modelData.title
                        textFormat: Text.RichText
                        color: board.palette.text
                        elide: Text.ElideRight
                        font.pixelSize: 12
                    }
                    HoverHandler { id: hover }
                    MouseArea {
                        objectName: "boardPortalRow"
                        anchors.fill: parent
                        onClicked: board.addPortal(modelData.blockId)
                    }
                }
            }
        }
        Timer {
            id: searchTimer
            interval: 160
            onTriggered: board.runSearch(pickerField.text)
        }
    }
}
