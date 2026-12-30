import QtQuick
import QtQuick.Controls

// The Project digest extra panel under the review body: the explicit Clear-the-brief control.
Column {
    id: panel
    property var host
    property Theme theme
    objectName: "projectDigestPanel"
    width: parent ? parent.width : 0
    spacing: theme.dvalue(3)
    visible: host.digestClearAvailable && host.digestClearAvailable()

    CheckBox {
        id: clearBox
        objectName: "digestClearBrief"
        text: qsTr("Clear the existing brief")
        checked: panel.host.digestClearBrief === true
        Accessible.name: qsTr("Clear the existing brief")
        onToggled: panel.host.handleDigestClearToggle(checked)
    }

    Label {
        objectName: "digestClearHelper"
        width: parent.width
        text: qsTr("Removes the current brief; the timeline and Last consolidated stay.")
        color: theme.textFaint
        font.pixelSize: theme.scaled(11)
        wrapMode: Text.WordWrap
    }
}
