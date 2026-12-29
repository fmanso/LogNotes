import QtQuick
import QtQuick.Controls

// Renders one feature setting from the registry schema: bool, text, number, enum, schedule or list.
Column {
    id: control
    property var host
    property var journal
    property var feature
    property var spec
    property Theme theme
    property bool controlsEnabled: true
    property var localList: []
    property int focusListIndex: -1
    property string timeError: ""

    component QuietButton: QuietButtonBase {
        host: control.host
        theme: control.theme
    }
    component QuietField: QuietFieldBase {
        theme: control.theme
    }

    width: parent ? parent.width : 0
    spacing: theme.dvalue(6)
    objectName: spec ? "aiSetting_" + feature.id + "_" + spec.key : ""

    onSpecChanged: resetList()
    Component.onCompleted: resetList()

    function settingKey(suffix) {
        return "ai.feature." + feature.id + "." + suffix
    }

    function save(key, value) {
        control.journal.set_ai_setting(key, String(value))
    }

    function resetList() {
        if (spec && spec.type === "list") {
            localList = (spec.value || []).slice()
        }
    }

    function saveListValues(values) {
        if (!spec) return
        const cleaned = []
        for (let i = 0; i < values.length; i++) {
            const text = String(values[i]).trim()
            if (text !== "") cleaned.push(text)
        }
        save(settingKey(spec.key), JSON.stringify(cleaned))
        localList = cleaned
    }

    function commitList() {
        saveListValues(localList)
    }

    function commitListField(index, text) {
        const next = localList.slice()
        next[index] = text
        saveListValues(next)
    }

    function addListItem() {
        const next = localList.slice()
        next.push("")
        localList = next
        const index = next.length - 1
        focusListIndex = -1
        Qt.callLater(function () { control.focusListIndex = index })
    }


    function removeListItem(index) {
        const next = localList.slice()
        next.splice(index, 1)
        saveListValues(next)
    }

    function editListItem(index, text) {
        const next = localList.slice()
        next[index] = text
        localList = next
    }

    function schedulePart(part) {
        return spec && spec.value && spec.value[part] !== undefined ? spec.value[part] : ""
    }

    function saveSchedule(part, value) {
        save(settingKey("schedule." + part), value)
    }

    function commitTime(field) {
        const text = String(field.text).trim()
        if (!/^([01][0-9]|2[0-3]):[0-5][0-9]$/.test(text)) {
            timeError = qsTr("Write the time as 24 hours, like 07:30.")
            field.text = schedulePart("time")
            return
        }
        timeError = ""
        saveSchedule("time", text)
    }

    function commitText(field) {
        save(settingKey(spec.key), String(field.text).trim())
    }

    function stepNumber(delta) {
        const step = spec.step !== null && spec.step !== undefined ? spec.step : 1
        const min = spec.min !== null && spec.min !== undefined ? spec.min : -Infinity
        const max = spec.max !== null && spec.max !== undefined ? spec.max : Infinity
        const next = Math.min(max, Math.max(min, Number(spec.value || 0) + delta * step))
        save(settingKey(spec.key), next)
    }

    // ---- bool ---------------------------------------------------------------------------
    Row {
        width: parent.width
        spacing: theme.dvalue(10)
        visible: spec && spec.type === "bool"

        Column {
            width: parent.width - boolSwitch.width - theme.dvalue(10)
            spacing: theme.dvalue(2)

            Label {
                width: parent.width
                text: spec ? spec.label : ""
                color: theme.text
                font.pixelSize: theme.scaled(13)
            }

            Label {
                width: parent.width
                visible: spec && spec.description !== ""
                text: spec ? spec.description : ""
                color: theme.textMuted
                font.pixelSize: theme.scaled(11)
                wrapMode: Text.WordWrap
            }
        }

        AiSwitch {
            id: boolSwitch
            objectName: control.objectName + "_control"
            theme: control.theme
            checked: spec && spec.value === true
            switchEnabled: control.controlsEnabled
            switchName: spec ? spec.label : ""
            anchors.verticalCenter: parent.verticalCenter
            onToggled: control.save(control.settingKey(control.spec.key), !checked)
        }
    }

    // ---- text ---------------------------------------------------------------------------
    Column {
        width: parent.width
        spacing: theme.dvalue(4)
        visible: spec && spec.type === "text"

        Label {
            text: spec ? spec.label : ""
            color: theme.text
            font.pixelSize: theme.scaled(12)
        }

        QuietField {
            id: textField
            objectName: control.objectName + "_field"
            width: parent.width
            enabled: control.controlsEnabled
            text: spec && spec.type === "text" ? String(spec.value || "") : ""
            placeholderText: spec ? (spec.placeholder || "") : ""
            onEditingFinished: control.commitText(textField)
            onAccepted: control.commitText(textField)
        }

        Label {
            width: parent.width
            visible: spec && spec.description !== ""
            text: spec ? spec.description : ""
            color: theme.textMuted
            font.pixelSize: theme.scaled(11)
            wrapMode: Text.WordWrap
        }
    }

    // ---- number -------------------------------------------------------------------------
    Column {
        width: parent.width
        spacing: theme.dvalue(4)
        visible: spec && spec.type === "number"

        Label {
            text: spec ? spec.label + (spec.unit ? " (" + spec.unit + ")" : "") : ""
            color: theme.text
            font.pixelSize: theme.scaled(12)
        }

        Row {
            spacing: theme.dvalue(8)

            QuietButton {
                objectName: control.objectName + "_dec"
                width: theme.dvalue(28)
                height: theme.dvalue(28)
                leftPadding: 0
                rightPadding: 0
                text: "\u2212"
                enabled: control.controlsEnabled
                         && !(spec && spec.min !== null && spec.min !== undefined
                              && Number(spec.value) <= spec.min)
                Accessible.name: qsTr("Decrease %1").arg(spec ? spec.label : "")
                onClicked: control.stepNumber(-1)
            }

            Label {
                anchors.verticalCenter: parent.verticalCenter
                width: theme.dvalue(36)
                text: spec && spec.type === "number" ? String(spec.value) : ""
                color: theme.text
                font.pixelSize: theme.scaled(13)
                horizontalAlignment: Text.AlignHCenter
                Accessible.name: qsTr("%1: %2").arg(spec ? spec.label : "").arg(spec && spec.type === "number" ? String(spec.value) : "")
            }

            QuietButton {
                objectName: control.objectName + "_inc"
                width: theme.dvalue(28)
                height: theme.dvalue(28)
                leftPadding: 0
                rightPadding: 0
                text: "+"
                enabled: control.controlsEnabled
                         && !(spec && spec.max !== null && spec.max !== undefined
                              && Number(spec.value) >= spec.max)
                Accessible.name: qsTr("Increase %1").arg(spec ? spec.label : "")
                onClicked: control.stepNumber(1)
            }
        }

        Label {
            width: parent.width
            visible: spec && spec.description !== ""
            text: spec ? spec.description : ""
            color: theme.textMuted
            font.pixelSize: theme.scaled(11)
            wrapMode: Text.WordWrap
        }
    }

    // ---- enum ---------------------------------------------------------------------------
    Column {
        width: parent.width
        spacing: theme.dvalue(4)
        visible: spec && spec.type === "enum"

        Label {
            text: spec ? spec.label : ""
            color: theme.text
            font.pixelSize: theme.scaled(12)
        }

        Flow {
            width: parent.width
            spacing: theme.dvalue(6)

            Repeater {
                model: spec ? spec.options : []

                QuietButton {
                    objectName: control.objectName + "_option_" + modelData.value
                    text: modelData.label
                    variant: spec && spec.value === modelData.value ? "active" : "default"
                    enabled: control.controlsEnabled
                    onClicked: control.save(
                                   control.settingKey(control.spec.key), modelData.value)
                }
            }
        }

        Label {
            width: parent.width
            visible: spec && spec.description !== ""
            text: spec ? spec.description : ""
            color: theme.textMuted
            font.pixelSize: theme.scaled(11)
            wrapMode: Text.WordWrap
        }
    }

    // ---- schedule -----------------------------------------------------------------------
    Column {
        width: parent.width
        spacing: theme.dvalue(6)
        visible: spec && spec.type === "schedule"

        Label {
            text: spec ? spec.label : qsTr("Schedule")
            color: theme.text
            font.pixelSize: theme.scaled(12)
        }

        Label {
            text: qsTr("Mode")
            color: theme.textMuted
            font.pixelSize: theme.scaled(11)
        }

        Flow {
            width: parent.width
            spacing: theme.dvalue(6)

            Repeater {
                model: spec ? spec.options : []

                QuietButton {
                    objectName: control.objectName + "_mode_" + modelData.value
                    text: modelData.label
                    variant: control.schedulePart("mode") === modelData.value
                             ? "active" : "default"
                    enabled: control.controlsEnabled
                    onClicked: control.saveSchedule("mode", modelData.value)
                }
            }
        }

        Column {
            width: parent.width
            spacing: theme.dvalue(4)
            visible: control.schedulePart("mode") === "weekly"

            Label {
                text: qsTr("Day")
                color: theme.textMuted
                font.pixelSize: theme.scaled(11)
            }

            Flow {
                width: parent.width
                spacing: theme.dvalue(6)

                Repeater {
                    model: control.spec && control.feature
                           ? [["mon", qsTr("Mon")], ["tue", qsTr("Tue")],
                              ["wed", qsTr("Wed")], ["thu", qsTr("Thu")],
                              ["fri", qsTr("Fri")], ["sat", qsTr("Sat")],
                              ["sun", qsTr("Sun")]] : []

                    QuietButton {
                        objectName: control.objectName + "_day_" + modelData[0]
                        text: modelData[1]
                        variant: control.schedulePart("day") === modelData[0]
                                 ? "active" : "default"
                        enabled: control.controlsEnabled
                        onClicked: control.saveSchedule("day", modelData[0])
                    }
                }
            }
        }

        Column {
            width: parent.width
            spacing: theme.dvalue(4)

            Label {
                text: qsTr("Time")
                color: theme.textMuted
                font.pixelSize: theme.scaled(11)
            }

            QuietField {
                id: timeField
                objectName: "aiScheduleTime_" + (control.feature ? control.feature.id : "")
                width: theme.dvalue(110)
                enabled: control.controlsEnabled
                text: control.schedulePart("time")
                placeholderText: "08:00"
                onEditingFinished: control.commitTime(timeField)
                onAccepted: control.commitTime(timeField)
            }

            Label {
                objectName: "aiScheduleTimeError_" + (control.feature ? control.feature.id : "")
                width: parent.width
                visible: control.timeError !== ""
                text: control.timeError
                color: theme.dangerText
                font.pixelSize: theme.scaled(11)
                wrapMode: Text.WordWrap
            }
        }

        Label {
            width: parent.width
            visible: control.feature && control.feature.schedule
            text: control.feature && control.feature.schedule
                  ? control.feature.schedule.summary : ""
            color: theme.textMuted
            font.pixelSize: theme.scaled(11)
            wrapMode: Text.WordWrap
        }
    }

    // ---- list ---------------------------------------------------------------------------
    Column {
        width: parent.width
        spacing: theme.dvalue(6)
        visible: spec && spec.type === "list"

        Label {
            text: spec ? spec.label : ""
            color: theme.text
            font.pixelSize: theme.scaled(12)
        }

        Label {
            visible: control.localList.length === 0
            text: qsTr("Nothing listed.")
            color: theme.textFaint
            font.pixelSize: theme.scaled(11)
        }

        Repeater {
            model: control.localList

            Row {
                width: parent.width
                spacing: theme.dvalue(6)

                Component.onCompleted: {
                    if (control.focusListIndex === index) {
                        listField.forceActiveFocus()
                        control.focusListIndex = -1
                    }
                }
                Connections {
                    target: control
                    function onFocusListIndexChanged() {
                        if (control.focusListIndex === index) {
                            listField.forceActiveFocus()
                            control.focusListIndex = -1
                        }
                    }
                }

                QuietField {
                    id: listField
                    objectName: "aiListField_" + (control.feature ? control.feature.id : "")
                                 + "_" + (control.spec ? control.spec.key : "")
                    width: parent.width - removeButton.width - theme.dvalue(6)
                    enabled: control.controlsEnabled
                    text: modelData
                    onEditingFinished: control.commitListField(index, text)
                    onAccepted: control.commitListField(index, text)
                }

                QuietButton {
                    id: removeButton
                    objectName: "aiListRemove_" + (control.feature ? control.feature.id : "")
                                 + "_" + (control.spec ? control.spec.key : "")
                    text: qsTr("Remove")
                    enabled: control.controlsEnabled
                    Accessible.name: qsTr("Remove %1").arg(modelData)
                    onClicked: control.removeListItem(index)
                }
            }
        }

        QuietButton {
            objectName: "aiListAdd_" + (control.feature ? control.feature.id : "")
                      + "_" + (control.spec ? control.spec.key : "")
            text: qsTr("Add")
            enabled: control.controlsEnabled
            Accessible.name: qsTr("Add %1").arg(control.spec ? control.spec.label : "")
            onClicked: control.addListItem()
        }

        Label {
            width: parent.width
            visible: spec && spec.description !== ""
            text: spec ? spec.description : ""
            color: theme.textMuted
            font.pixelSize: theme.scaled(11)
            wrapMode: Text.WordWrap
        }
    }
}
