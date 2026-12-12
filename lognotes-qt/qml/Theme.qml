import QtQuick

// Every colour in the window, resolved by the bridge: QML binds the active theme's tokens and
// hardcodes no hex. The built-ins keep the colours they had before custom themes; a custom theme
// is its base's table with overrides applied (see theme.rs).
QtObject {
    id: theme
    property bool darkTheme: false
    // The active theme's resolved tokens, set by the window from `journal.themes`.
    property var tokens: ({})
    // The density factor every size in the window scales through; 1 is Comfortable, as before.
    property real densityFactor: 1

    function scaled(value) {
        return Math.max(1, Math.round(value * theme.densityFactor))
    }
    function dvalue(value) {
        return value * theme.densityFactor
    }
    function scaledFor(value, factor) {
        return Math.max(1, Math.round(value * factor))
    }

    readonly property color page: theme.tokens.page || "transparent"
    readonly property color panel: theme.tokens.panel || "transparent"
    readonly property color rule: theme.tokens.rule || "transparent"
    readonly property color border: theme.tokens.border || "transparent"
    readonly property color hover: theme.tokens.hover || "transparent"
    readonly property color chipBg: theme.tokens.chipBg || "transparent"
    readonly property color scrim: theme.tokens.scrim || "transparent"
    readonly property color text: theme.tokens.text || "transparent"
    readonly property color textMuted: theme.tokens.textMuted || "transparent"
    readonly property color textFaint: theme.tokens.textFaint || "transparent"
    readonly property color textGhost: theme.tokens.textGhost || "transparent"
    readonly property color accent: theme.tokens.accent || "transparent"
    readonly property color accentBg: theme.tokens.accentBg || "transparent"
    readonly property color danger: theme.tokens.danger || "transparent"
    readonly property color dangerBg: theme.tokens.dangerBg || "transparent"
    readonly property color dangerText: theme.tokens.dangerText || "transparent"
    readonly property color success: theme.tokens.success || "transparent"
    readonly property color successBg: theme.tokens.successBg || "transparent"
    readonly property color warning: theme.tokens.warning || "transparent"
    readonly property color warningBg: theme.tokens.warningBg || "transparent"
    readonly property color markerIdle: theme.tokens.markerIdle || "transparent"
    readonly property color onMarker: theme.tokens.onMarker || "transparent"
    readonly property color highlight: theme.tokens.highlight || "transparent"
    readonly property color codeKeyword: theme.tokens.codeKeyword || "transparent"
    readonly property color codeString: theme.tokens.codeString || "transparent"
    readonly property color codeComment: theme.tokens.codeComment || "transparent"
    readonly property color codeNumber: theme.tokens.codeNumber || "transparent"
}
