import QtQuick
import QtQuick.Controls

// The clickable quarter calendar on the statistics page: three months painted from the one
// `remote_calendar` payload, never from a local count or clock. A click or Space toggles the day
// against its effective mode in the payload — a date up to the echoed today is done, a later date
// is planned, both on the same saved mode. The calendar is the page's one Tab station; the cells
// keep a rolling focus by date, held on the host so a snapshot rebuild or a quarter crossing puts
// focus back on the same date rather than the same cell slot. Navigation is emitted only once the
// journal is ready: every surface that opens this page appears only when ready, so no real flow
// loses a shift, and a press before the first snapshot is a defined no-op rather than a silent drop
// inside the bridge dispatch.
Item {
    id: cal
    property var host
    property var journal
    property Theme theme
    objectName: "remoteCalendar"
    implicitWidth: calColumn.width
    implicitHeight: calColumn.height

    component QuietButton: QuietButtonBase {
        host: cal.host
        theme: cal.theme
    }

    readonly property var calendar: host.remoteValue(journal.remote_calendar)
    readonly property var counts: calendar ? calendar.counts : null
    readonly property string todayStr: calendar ? calendar.today : ""
    readonly property int offset: calendar ? calendar.offset : 0
    readonly property int shownYear: calendar ? calendar.year : 0
    readonly property int shownQuarter: calendar ? calendar.quarter : 0
    readonly property string focusDate: host && host.remoteCalendarFocusDate
                                       ? host.remoteCalendarFocusDate : ""
    property var dayByDate: ({})
    property var months: []
    property var cells: ({})
    property string pendingFocusDate: ""
    property int pendingRetries: 0

    // A snapshot rebuild recreates every cell, and a recreated cell does not reliably take focus
    // from its binding alone, so a pending date is retried until its cell actually holds focus.
    Timer {
        id: focusRetry
        interval: 50
        repeat: true
        onTriggered: {
            if (cal.pendingFocusDate === "") {
                stop()
            } else if (!cal.applyFocusTo(cal.pendingFocusDate)) {
                cal.pendingRetries -= 1
                if (cal.pendingRetries <= 0) {
                    cal.pendingFocusDate = ""
                    stop()
                }
            }
        }
    }

    function rebuildMap() {
        const map = ({})
        if (calendar && calendar.days) {
            for (let i = 0; i < calendar.days.length; i++) {
                map[calendar.days[i].date] = calendar.days[i]
            }
        }
        dayByDate = map
    }

    function rebuildMonths() {
        const list = []
        // Read the echo itself, not the shownYear bindings: a change handler can run before those
        // bindings re-evaluate, and the months would rebuild for the previous quarter.
        const year = calendar ? calendar.year : 0
        const quarter = calendar ? calendar.quarter : 0
        if (year && quarter >= 1) {
            const firstMonth = year * 12 + (quarter - 1) * 3
            for (let i = 0; i < 3; i++) {
                const total = firstMonth + i
                const year = Math.floor(total / 12)
                const month0 = total % 12
                const dayCount = new Date(year, month0 + 1, 0).getDate()
                const leading = new Date(year, month0, 1).getDay()
                const totalCells = Math.ceil((leading + dayCount) / 7) * 7
                list.push({ "year": year, "month0": month0, "dayCount": dayCount,
                            "leading": leading, "totalCells": totalCells })
            }
        }
        months = list
    }

    onCalendarChanged: {
        rebuildMap()
        rebuildMonths()
        // Every payload rebuilds the cells, so re-arm the held date on each one: a click-time
        // focus success on the old cell must not cancel the restore the new cells need.
        if (focusDate !== "") {
            pendingFocusDate = focusDate
            pendingRetries = 20
            focusRetry.restart()
        }
    }
    Component.onCompleted: {
        rebuildMap()
        rebuildMonths()
    }

    function isoOf(day) {
        const month = String(day.getMonth() + 1).padStart(2, "0")
        const date = String(day.getDate()).padStart(2, "0")
        return day.getFullYear() + "-" + month + "-" + date
    }

    function parseIso(iso) {
        const parts = iso.split("-")
        return new Date(Number(parts[0]), Number(parts[1]) - 1, Number(parts[2]))
    }

    function addDaysIso(iso, days) {
        const day = parseIso(iso)
        day.setDate(day.getDate() + days)
        return isoOf(day)
    }

    function entryOf(iso) {
        return iso ? (dayByDate[iso] || null) : null
    }

    function quarterStepsTo(iso) {
        const day = parseIso(iso)
        const target = day.getFullYear() * 4 + Math.floor(day.getMonth() / 3)
        return target - (shownYear * 4 + (shownQuarter - 1))
    }

    function defaultFocusDate() {
        if (todayStr && entryOf(todayStr)) {
            return todayStr
        }
        if (calendar && calendar.days && calendar.days.length > 0) {
            return calendar.days[0].date
        }
        return ""
    }

    function setFocusDate(iso) {
        host.remoteCalendarFocusDate = iso
        const entry = entryOf(iso)
        host.remoteCalendarFocusWritten = entry ? !!entry.written : false
        host.remoteCalendarFocusEffective = entry ? entry.effective : ""
    }

    function applyFocusTo(iso) {
        const cell = iso ? cells[iso] : null
        if (cell) {
            cell.forceActiveFocus()
            if (cell.activeFocus && pendingFocusDate === iso) {
                pendingFocusDate = ""
                focusRetry.stop()
            }
            return cell.activeFocus
        }
        return false
    }

    function requestFocus(iso) {
        setFocusDate(iso)
        pendingFocusDate = iso
        pendingRetries = 20
        if (!applyFocusTo(iso)) {
            focusRetry.restart()
        }
    }

    function shiftQuarter(steps) {
        if (!journal || !journal.ready) {
            return
        }
        journal.shift_remote_calendar(steps)
    }

    function resetQuarter() {
        if (!journal || !journal.ready) {
            return
        }
        journal.reset_remote_calendar()
    }

    function toggleEntry(entry) {
        if (!entry || !journal || !journal.ready) {
            return false
        }
        const target = entry.effective === "remote" ? "office" : "remote"
        requestFocus(entry.date)
        host.rebuilding = true
        if (host.announceDayModeFor) {
            host.announceDayModeFor(entry.date, target, !!entry.written, cal.todayStr)
        }
        journal.set_day_mode(entry.date, target)
        return true
    }

    function toggleFocused() {
        const entry = entryOf(focusDate)
        return entry ? toggleEntry(entry) : false
    }

    function moveFocus(days) {
        const base = focusDate || defaultFocusDate()
        if (base === "") {
            return
        }
        const target = addDaysIso(base, days)
        if (entryOf(target)) {
            requestFocus(target)
            return
        }
        const steps = quarterStepsTo(target)
        if (steps !== 0) {
            setFocusDate(target)
            pendingFocusDate = target
            shiftQuarter(steps)
        }
    }

    function monthEdge(first) {
        const base = focusDate || defaultFocusDate()
        if (base === "") {
            return
        }
        const day = parseIso(base)
        const edge = first ? new Date(day.getFullYear(), day.getMonth(), 1)
                           : new Date(day.getFullYear(), day.getMonth() + 1, 0)
        requestFocus(isoOf(edge))
    }

    function shiftMonths(delta) {
        const base = focusDate || defaultFocusDate()
        if (base === "") {
            return
        }
        const day = parseIso(base)
        const total = day.getFullYear() * 12 + day.getMonth() + delta
        const year = Math.floor(total / 12)
        const month0 = total % 12
        const monthLength = new Date(year, month0 + 1, 0).getDate()
        const target = isoOf(new Date(year, month0, Math.min(day.getDate(), monthLength)))
        const steps = quarterStepsTo(target)
        if (steps === 0) {
            requestFocus(target)
        } else if (!((steps > 0 && offset >= 200) || (steps < 0 && offset <= -200))) {
            setFocusDate(target)
            pendingFocusDate = target
            shiftQuarter(steps)
        }
    }

    function handleKey(event, iso) {
        const key = event.key
        if (key === Qt.Key_Left) {
            moveFocus(-1)
            event.accepted = true
        } else if (key === Qt.Key_Right) {
            moveFocus(1)
            event.accepted = true
        } else if (key === Qt.Key_Up) {
            moveFocus(-7)
            event.accepted = true
        } else if (key === Qt.Key_Down) {
            moveFocus(7)
            event.accepted = true
        } else if (key === Qt.Key_Space || key === Qt.Key_Return || key === Qt.Key_Enter) {
            const entry = entryOf(iso || focusDate)
            if (entry) {
                toggleEntry(entry)
            }
            event.accepted = true
        } else if (key === Qt.Key_Home) {
            monthEdge(true)
            event.accepted = true
        } else if (key === Qt.Key_End) {
            monthEdge(false)
            event.accepted = true
        } else if (key === Qt.Key_PageUp) {
            shiftMonths(-3)
            event.accepted = true
        } else if (key === Qt.Key_PageDown) {
            shiftMonths(3)
            event.accepted = true
        }
    }

    function summaryText() {
        if (!counts) {
            return ""
        }
        const segments = []
        if (counts.writtenRemote + counts.writtenOffice > 0) {
            segments.push(qsTr("%1 written remote \u00b7 %2 written office")
                          .arg(counts.writtenRemote).arg(counts.writtenOffice))
        }
        if (counts.plannedRemote > 0) {
            segments.push(qsTr("%1 remote planned").arg(counts.plannedRemote))
        }
        if (counts.plannedOffice > 0) {
            segments.push(qsTr("%1 office planned").arg(counts.plannedOffice))
        }
        if (counts.unmarkedFuture > 0) {
            segments.push(qsTr("%1 future unmarked").arg(counts.unmarkedFuture))
        }
        return segments.length > 0 ? segments.join(" \u00b7 ")
                                   : qsTr("No days marked in this quarter.")
    }

    function cellName(iso, entry) {
        let name = Qt.formatDate(parseIso(iso), "dddd, MMMM d, yyyy")
        const modeWord = !entry ? qsTr("office (default)")
                                : entry.effective === "remote" ? qsTr("remote")
                                : entry.mode === "office" ? qsTr("office")
                                                          : qsTr("office (default)")
        name += ", " + modeWord
        if (iso > todayStr) {
            name += ", " + qsTr("planned")
        }
        if (iso === todayStr) {
            name += ", " + qsTr("today")
        }
        name += ", " + (entry && entry.written ? qsTr("written") : qsTr("not written"))
        return name
    }

    Column {
        id: calColumn
        width: parent.width
        spacing: theme.dvalue(8)

        Row {
            width: parent.width
            spacing: theme.dvalue(8)

            QuietButton {
                id: prevButton
                objectName: "remoteCalPrev"
                text: "\u2039"
                width: theme.dvalue(28)
                height: theme.dvalue(28)
                leftPadding: theme.dvalue(0)
                rightPadding: theme.dvalue(0)
                anchors.verticalCenter: parent.verticalCenter
                Accessible.name: qsTr("Previous quarter")
                onClicked: cal.shiftQuarter(-1)
            }

            Label {
                objectName: "remoteCalQuarter"
                width: parent.width - prevButton.width - nextButton.width
                       - (currentButton.visible
                          ? currentButton.width + theme.dvalue(16)
                          : theme.dvalue(8))
                anchors.verticalCenter: parent.verticalCenter
                horizontalAlignment: Text.AlignHCenter
                text: cal.calendar ? qsTr("Q%1 %2").arg(cal.shownQuarter).arg(cal.shownYear) : ""
                color: theme.text
                font.pixelSize: theme.scaled(14)
                font.bold: true
            }

            QuietButton {
                id: currentButton
                objectName: "remoteCalCurrent"
                text: qsTr("Current quarter")
                visible: cal.offset !== 0
                anchors.verticalCenter: parent.verticalCenter
                Accessible.name: qsTr("Show the current quarter")
                onClicked: cal.resetQuarter()
            }

            QuietButton {
                id: nextButton
                objectName: "remoteCalNext"
                text: "\u203a"
                width: theme.dvalue(28)
                height: theme.dvalue(28)
                leftPadding: theme.dvalue(0)
                rightPadding: theme.dvalue(0)
                anchors.verticalCenter: parent.verticalCenter
                Accessible.name: qsTr("Next quarter")
                onClicked: cal.shiftQuarter(1)
            }
        }

        Label {
            objectName: "remoteCalSummary"
            width: parent.width
            text: cal.summaryText()
            color: theme.textMuted
            font.pixelSize: theme.scaled(12)
            wrapMode: Text.WordWrap
        }

        Label {
            objectName: "remoteCalLegend"
            width: parent.width
            text: qsTr("Remote \u00b7 Office (marked) \u00b7 Office (default) \u00b7 dot = written \u00b7 ring = today")
            color: theme.textGhost
            font.pixelSize: theme.scaled(11)
            elide: Text.ElideRight
        }

        Item {
            id: station
            width: parent.width
            height: monthsFlow.height
            activeFocusOnTab: true
            onActiveFocusChanged: {
                if (activeFocus) {
                    host.shellFocusTaken()
                    if (cal.focusDate === "") {
                        const fallback = cal.defaultFocusDate()
                        if (fallback !== "") {
                            cal.setFocusDate(fallback)
                        }
                    }
                    Qt.callLater(cal.applyFocusTo, cal.focusDate)
                }
            }
            Keys.onPressed: (event) => cal.handleKey(event, cal.focusDate)

            Flow {
                id: monthsFlow
                width: parent.width
                spacing: theme.dvalue(16)

                Repeater {
                    model: cal.months

                    Column {
                        id: monthColumn
                        property var monthData: modelData
                        width: theme.dvalue(252)
                        spacing: theme.dvalue(4)

                        Label {
                            text: Qt.formatDate(new Date(monthColumn.monthData.year,
                                                         monthColumn.monthData.month0, 1),
                                                "MMMM yyyy")
                            color: theme.text
                            font.pixelSize: theme.scaled(13)
                            font.bold: true
                        }

                        Row {
                            Repeater {
                                model: ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]
                                delegate: Label {
                                    width: theme.dvalue(36)
                                    height: theme.dvalue(22)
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
                            width: theme.dvalue(252)

                            Repeater {
                                model: monthColumn.monthData.totalCells

                                Item {
                                    id: cellItem
                                    property int cellIndex: index
                                    property bool blank: cellIndex < monthColumn.monthData.leading
                                                         || cellIndex >= monthColumn.monthData.leading
                                                            + monthColumn.monthData.dayCount
                                    property string cellIso: blank ? "" : cal.isoOf(new Date(
                                        monthColumn.monthData.year, monthColumn.monthData.month0,
                                        1 + cellIndex - monthColumn.monthData.leading))
                                    property var entry: blank ? null : cal.entryOf(cellIso)
                                    objectName: blank ? "" : "remoteCalCell-" + cellIso
                                    width: theme.dvalue(36)
                                    height: theme.dvalue(32)
                                    activeFocusOnTab: false
                                    focus: !blank && cal.focusDate === cellIso
                                    onActiveFocusChanged: {
                                        if (activeFocus) {
                                            host.shellFocusTaken()
                                            if (cal.pendingFocusDate === cellIso) {
                                                cal.pendingFocusDate = ""
                                                focusRetry.stop()
                                            }
                                        }
                                    }

                                    Accessible.role: Accessible.Button
                                    Accessible.checkable: true
                                    Accessible.checked: !!entry && entry.effective === "remote"
                                    Accessible.focusable: true
                                    Accessible.ignored: blank
                                    Accessible.name: blank ? "" : cal.cellName(cellIso, entry)

                                    Component.onCompleted: if (!blank) cal.cells[cellIso] = cellItem
                                    Component.onDestruction: {
                                        if (!blank && cal.cells[cellIso] === cellItem) {
                                            delete cal.cells[cellIso]
                                        }
                                    }

                                    Keys.onPressed: (event) => {
                                        if (!cellItem.blank) {
                                            cal.handleKey(event, cellItem.cellIso)
                                        }
                                    }

                                    Rectangle {
                                        anchors.fill: parent
                                        radius: theme.dvalue(6)
                                        visible: !cellItem.blank
                                        color: cellItem.entry && cellItem.entry.effective === "remote"
                                               ? theme.accentBg
                                               : (dayMouse.hovered && cellItem.entry
                                                  && cellItem.entry.effective !== "remote"
                                                  ? theme.hover : "transparent")
                                        border.color: cellItem.entry && cellItem.entry.effective === "remote"
                                                      ? theme.accent
                                                      : (cellItem.entry && cellItem.entry.mode === "office"
                                                         ? theme.border : "transparent")
                                        border.width: cellItem.entry
                                                      && (cellItem.entry.effective === "remote"
                                                          || cellItem.entry.mode === "office")
                                                      ? theme.dvalue(1) : 0
                                    }

                                    Rectangle {
                                        anchors.fill: parent
                                        anchors.margins: theme.dvalue(3)
                                        radius: theme.dvalue(4)
                                        visible: !cellItem.blank && cal.todayStr === cellItem.cellIso
                                        color: "transparent"
                                        border.color: theme.accent
                                        border.width: theme.dvalue(1)
                                    }

                                    Rectangle {
                                        anchors.fill: parent
                                        anchors.margins: theme.dvalue(1)
                                        radius: theme.dvalue(5)
                                        visible: !cellItem.blank && cellItem.activeFocus
                                        color: "transparent"
                                        border.color: theme.accent
                                        border.width: theme.dvalue(2)
                                    }

                                    Label {
                                        anchors.centerIn: parent
                                        anchors.verticalCenterOffset: cellItem.entry && cellItem.entry.written
                                                                    ? -theme.dvalue(2) : 0
                                        visible: !cellItem.blank
                                        text: cellItem.blank ? ""
                                                           : Number(cellItem.cellIso.slice(8))
                                        color: theme.text
                                        font.pixelSize: theme.scaled(13)
                                        font.bold: (cellItem.entry && cellItem.entry.effective === "remote")
                                                   || cal.todayStr === cellItem.cellIso
                                    }

                                    Rectangle {
                                        width: theme.dvalue(4)
                                        height: theme.dvalue(4)
                                        radius: theme.dvalue(2)
                                        visible: !cellItem.blank && cellItem.entry && cellItem.entry.written
                                        anchors.horizontalCenter: parent.horizontalCenter
                                        anchors.bottom: parent.bottom
                                        anchors.bottomMargin: theme.dvalue(3)
                                        color: theme.textMuted
                                    }

                                    MouseArea {
                                        id: dayMouse
                                        anchors.fill: parent
                                        hoverEnabled: true
                                        visible: !cellItem.blank
                                        cursorShape: Qt.PointingHandCursor
                                        onClicked: {
                                            cal.requestFocus(cellItem.cellIso)
                                            cal.toggleEntry(cellItem.entry)
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
