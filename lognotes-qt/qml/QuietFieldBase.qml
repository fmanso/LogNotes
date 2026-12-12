import QtQuick
import QtQuick.Controls

// A text field inside a dialog, drawn like the bar's search field: the page surface, a hairline
// border that takes the accent on focus, and the theme's text and placeholder colours.
TextField {
    id: control
    property Theme theme
    color: theme.text
    placeholderTextColor: theme.textGhost
    selectionColor: theme.accent
    selectedTextColor: theme.page
    leftPadding: theme.dvalue(10)
    rightPadding: theme.dvalue(10)
    topPadding: theme.dvalue(7)
    bottomPadding: theme.dvalue(7)

    background: Rectangle {
        color: theme.page
        border.color: control.activeFocus ? theme.accent : theme.border
        radius: theme.dvalue(6)
    }
}
