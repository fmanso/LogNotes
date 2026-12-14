import QtQuick
import QtQuick.Controls

// The one Remote switch a day gets, in a journal heading and on a day page. Office is what a day
// already is unless it is saved remote, so only remote has a control: off means "no saved mode",
// on means remote. Every press flips the day, and the flip is spoken, because the note line that
// carries the keyboard toggle's result is a plain Label and is never announced. The track and the
// thumb keep their geometry in both states, so the date beside them never reflows.
Item {
    id: control
    property var host
    property var journal
    property Theme theme
    // The ISO date this control marks, and its saved mode: "", "remote", or "office".
    property string dayDate: ""
    property string mode: ""
    // The one effective-mode rule: office unless a saved remote mode exists.
    readonly property bool remote: mode === "remote"
    readonly property string longDate: Qt.formatDate(new Date(dayDate + "T12:00:00"),
                                                    "dddd, MMMM d, yyyy")
    // A future day's remote mark is a plan, not a done day; the journal column ends at today.
    readonly property bool planned: remote && dayDate > host.isoToday()
    property int focusRetries: 0

    objectName: "dayModeSwitch"
    // The caption goes bold when on, and bold is wider; measuring the bold word keeps the fixed
    // width — and so the date — the same in both states.
    implicitWidth: Math.max(caption.implicitWidth, boldCaption.implicitWidth)
                   + theme.dvalue(6) + track.width
    implicitHeight: theme.dvalue(24)
    activeFocusOnTab: true
    onActiveFocusChanged: {
        if (activeFocus) {
            host.shellFocusTaken()
            host.dayModeFocusDate = control.dayDate
            if (host.dayModeFocusPending) {
                host.dayModeFocusPending = false
            }
        }
    }

    // Qt 6.12 has the switch role and the release build still pins Qt 6.10, which lacks it: there a
    // checkable control's closest role is CheckBox, so the state still reaches assistive technology.
    Accessible.role: Accessible.Switch !== undefined ? Accessible.Switch : Accessible.CheckBox
    Accessible.checkable: true
    Accessible.checked: control.remote
    Accessible.name: control.planned
                     ? qsTr("Remote, %1, planned").arg(control.longDate)
                     : qsTr("Remote, %1").arg(control.longDate)

    // The write rebuilds the column, so the switch that held the focus is gone by the time the new
    // one appears. The window remembers this control's date and the new delegate takes the focus
    // back — the same way the calendar remembers its focused date. A bounded retry leaves the
    // restore alone if the rebuild never comes.
    Timer {
        id: focusRestore
        interval: 50
        repeat: true
        onTriggered: {
            if (!control.visible || !host.dayModeFocusPending
                    || host.dayModeFocusDate !== control.dayDate) {
                stop()
                return
            }
            control.forceActiveFocus()
            if (control.activeFocus) {
                stop()
                return
            }
            control.focusRetries -= 1
            if (control.focusRetries <= 0) {
                host.dayModeFocusPending = false
                stop()
            }
        }
    }

    Component.onCompleted: {
        if (host.dayModeFocusPending && host.dayModeFocusDate === control.dayDate
                && control.visible) {
            control.focusRetries = 20
            focusRestore.start()
        }
    }

    // The target, not the state bound above: the write lands in a snapshot from the worker, so the
    // control still reads its old mode when the result is announced.
    function announce(target) {
        let text = target === "remote" ? qsTr("%1 remote").arg(control.longDate)
                                       : qsTr("%1 office").arg(control.longDate)
        if (target === "remote" && control.dayDate > host.isoToday()) {
            text += qsTr(", planned")
        }
        Accessible.announce(text)
    }

    function activate() {
        const target = control.remote ? "" : "remote"
        host.holdDayModeFocus(control.dayDate)
        host.rebuilding = true
        journal.set_day_mode(control.dayDate, target)
        control.announce(target)
    }

    Keys.onPressed: (event) => {
        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter
                || event.key === Qt.Key_Space) {
            control.activate()
            event.accepted = true
        }
    }

    HoverHandler {
        id: switchHover
    }

    // The measuring twin of the caption at its bold weight: invisible, never in the a11y tree,
    // and the same Label type so its metrics match the caption's exactly.
    Label {
        id: boldCaption
        visible: false
        text: qsTr("Remote")
        font.pixelSize: theme.scaled(12)
        font.bold: true
        Accessible.ignored: true
    }

    // The focus ring hugs the track, `theme.dvalue(2)` outside it, so it marks the switch rather
    // than the caption; drawing outside the track leaves the control's width, and the date, alone.
    Rectangle {
        anchors.fill: track
        anchors.margins: -theme.dvalue(2)
        radius: theme.dvalue(11)
        color: "transparent"
        border.color: theme.accent
        border.width: theme.dvalue(2)
        visible: control.activeFocus
    }

    Label {
        id: caption
        objectName: "dayModeSwitchCaption"
        anchors.left: parent.left
        anchors.verticalCenter: parent.verticalCenter
        text: qsTr("Remote")
        color: control.remote || switchHover.hovered || control.activeFocus
               ? theme.text : theme.textMuted
        font.pixelSize: theme.scaled(12)
        font.bold: control.remote
        Accessible.ignored: true
    }

    Rectangle {
        id: track
        objectName: "dayModeSwitchTrack"
        width: theme.dvalue(34)
        height: theme.dvalue(18)
        radius: theme.dvalue(9)
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        color: control.remote ? theme.accent
                              : (switchHover.hovered ? theme.hover : "transparent")
        border.color: control.remote ? theme.accent : theme.border
        border.width: theme.dvalue(1)

        Rectangle {
            id: thumb
            objectName: "dayModeSwitchThumb"
            width: theme.dvalue(12)
            height: theme.dvalue(12)
            radius: theme.dvalue(6)
            y: theme.dvalue(3)
            // 3 inset each side, 16 travelled: the track's 34 minus two 3-DIP insets and the thumb.
            x: control.remote ? theme.dvalue(19) : theme.dvalue(3)
            // A knockout: theme.page, not theme.onMarker, which is white in every built-in theme
            // and would vanish on the Dark accent.
            color: control.remote ? theme.page : theme.textFaint
        }
    }

    // Activation is on the press, not the release: inside the flickable column, a hand that
    // drifts a few DIP during the click releases outside this area (at the track's right end,
    // into the scrollbar lane) or loses the grab to the flick, and a release-only switch then
    // does nothing — measured on Windows, where 3 DIP rightward from the track's right end
    // already misses. The spec's rule is that a press flips the day.
    MouseArea {
        anchors.fill: parent
        cursorShape: Qt.PointingHandCursor
        onPressed: {
            host.holdSwitchPress()
            control.forceActiveFocus()
            control.activate()
        }
    }
}
