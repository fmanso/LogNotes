import QtQuick
import QtQuick.Controls

// A feature-owned body fixture for #101. Real feature bodies (#105–#111) replace this slot with
// their own row semantics; the shared frame keeps title, sentence, states, counters and actions.
Item {
    id: fixture
    objectName: "aiFixtureBody"
    property Theme theme
    property string text: ""
    property string bodyKind: ""
    readonly property real preferredHeight: fixtureText.implicitHeight + theme.dvalue(12)
    implicitHeight: preferredHeight
    height: preferredHeight

    Accessible.role: Accessible.ListItem
    Accessible.name: text
    focus: true
    Keys.onEscapePressed: (event) => {
        fixture.rejectRequested()
        event.accepted = true
    }
    signal rejectRequested()
    signal acceptRequested()

    Label {
        id: fixtureText
        objectName: "aiFixtureBodyText"
        width: parent.width
        text: fixture.text
        color: theme.text
        font.pixelSize: theme.scaled(13)
        wrapMode: Text.WordWrap
    }
}
