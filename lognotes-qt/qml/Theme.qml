import QtQuick

// Every colour in the window, in one place and keyed by theme: a third theme would be another table
// of these roles, not a sweep through the file.
QtObject {
    id: theme
    property bool darkTheme: false

    readonly property color page: theme.darkTheme ? "#17181a" : "#faf9f7"
    readonly property color panel: theme.darkTheme ? "#1f2124" : "#f2efe9"
    readonly property color rule: theme.darkTheme ? "#2c2f33" : "#ece7de"
    readonly property color border: theme.darkTheme ? "#34383d" : "#ddd8ce"
    readonly property color text: theme.darkTheme ? "#e6e3dc" : "#242424"
    readonly property color textMuted: theme.darkTheme ? "#b8b2a6" : "#5b5b5b"
    readonly property color textFaint: theme.darkTheme ? "#a39c90" : "#8a857c"
    readonly property color textGhost: theme.darkTheme ? "#8f8a80" : "#a39c90"
    readonly property color hover: theme.darkTheme ? "#26292d" : "#ece7de"
    readonly property color accent: theme.darkTheme ? "#8fb6e8" : "#3a6ea5"
    readonly property color accentBg: theme.darkTheme ? "#253347" : "#e8eff7"
    readonly property color danger: theme.darkTheme ? "#e0948a" : "#a4443c"
    readonly property color dangerBg: theme.darkTheme ? "#3d2624" : "#f7e6e4"
    readonly property color dangerText: theme.darkTheme ? "#e8b0a8" : "#7a3a3a"
    readonly property color success: theme.darkTheme ? "#8fc79c" : "#4a7c59"
    readonly property color successBg: theme.darkTheme ? "#223829" : "#e4f0e7"
    readonly property color warning: theme.darkTheme ? "#d8b076" : "#b07d3a"
    readonly property color warningBg: theme.darkTheme ? "#3b3020" : "#f5ebd9"
    readonly property color chipBg: theme.darkTheme ? "#25282c" : "#eeeae2"
    readonly property color markerIdle: theme.darkTheme ? "#3a3f45" : "#e4e0d8"
    readonly property color scrim: theme.darkTheme ? "#000000" : "#3c3223"
    readonly property color onMarker: "#ffffff"
}
