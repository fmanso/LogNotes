import QtQuick
import QtQuick.Controls

// The remote-work statistics page: a place over the column in Settings style, not a dialog. The
// hero is the fact — written days up to today only — the forecast block is the known days (written
// plus planned), and the next fourteen days can be planned right here without opening each day.
Rectangle {
    id: statsPage
    property var host
    property var journal
    property Theme theme
    objectName: "remoteStatsPage"
    color: theme.page
    visible: host.remoteStatsOpen
    focus: host.remoteStatsOpen

    component QuietButton: QuietButtonBase {
        host: statsPage.host
        theme: statsPage.theme
    }

    Keys.onPressed: (event) => {
        if (event.key === Qt.Key_Escape) {
            host.closeRemoteStats()
            event.accepted = true
        }
    }

    readonly property var current: host.remoteValue(journal.remote_current)
    readonly property var forecast: host.remoteValue(journal.remote_forecast)
    readonly property var nextDays: host.remoteValue(journal.remote_next_days) || []
    readonly property var history: host.remoteValue(journal.remote_history) || []
    readonly property var totals: host.remoteValue(journal.remote_totals)

    function fractionOf(percent) {
        return percent ? Math.min(1, Math.max(0, parseFloat(percent) / 100)) : 0
    }

    Flickable {
        id: statsScroll
        objectName: "remoteStatsFlickable"
        anchors.fill: parent
        anchors.margins: 28
        contentHeight: statsColumn.height
        clip: true
        boundsBehavior: Flickable.StopAtBounds

        Column {
            id: statsColumn
            width: parent.width
            spacing: theme.dvalue(18)

            Row {
                spacing: theme.dvalue(12)

                QuietButton {
                    objectName: "remoteStatsBack"
                    text: qsTr("Back")
                    Accessible.name: qsTr("Back to the journal")
                    onClicked: host.closeRemoteStats()
                }

                Label {
                    objectName: "remoteStatsTitle"
                    anchors.verticalCenter: parent.verticalCenter
                    text: qsTr("Remote work")
                    color: theme.text
                    font.pixelSize: theme.scaled(22)
                    font.bold: true
                }
            }

            Label {
                objectName: "remoteStatsNote"
                width: parent.width
                visible: journal.note !== ""
                text: journal.note
                color: theme.textMuted
                font.pixelSize: theme.scaled(12)
                wrapMode: Text.WordWrap
            }

            // ---- the fact, current quarter ------------------------------------------------
            Column {
                width: parent.width
                spacing: theme.dvalue(8)

                Label {
                    objectName: "remoteStatsQuarter"
                    text: statsPage.current ? statsPage.current.label : ""
                    color: theme.textMuted
                    font.pixelSize: theme.scaled(13)
                    font.bold: true
                }

                Label {
                    objectName: "remoteStatsPercent"
                    text: statsPage.current
                          ? (statsPage.current.percent
                             ? statsPage.current.percent + "%"
                             : qsTr("no written days"))
                          : ""
                    color: theme.text
                    font.pixelSize: theme.scaled(40)
                    font.bold: true
                }

                Label {
                    objectName: "remoteStatsCounts"
                    text: statsPage.current
                          ? qsTr("%1 remote \u00b7 %2 office \u00b7 %3 unclassified \u00b7 %4 written days")
                            .arg(statsPage.current.remote).arg(statsPage.current.office)
                            .arg(statsPage.current.unclassified).arg(statsPage.current.written)
                          : ""
                    color: theme.textMuted
                    font.pixelSize: theme.scaled(13)
                }

                Rectangle {
                    width: Math.min(parent.width, theme.dvalue(420))
                    height: theme.dvalue(10)
                    radius: theme.dvalue(5)
                    color: theme.hover

                    Rectangle {
                        objectName: "remoteStatsBar"
                        width: parent.width * statsPage.fractionOf(
                                   statsPage.current ? statsPage.current.percent : null)
                        height: parent.height
                        radius: theme.dvalue(5)
                        color: theme.accent
                    }
                }
            }

            Rectangle { width: parent.width; height: 1; color: theme.rule }

            // ---- the forecast -------------------------------------------------------------
            Column {
                width: parent.width
                spacing: theme.dvalue(8)

                Label {
                    text: qsTr("FORECAST")
                    color: theme.textGhost
                    font.pixelSize: theme.scaled(10)
                    font.letterSpacing: 1.2
                    font.bold: true
                }

                Label {
                    objectName: "remoteForecastPercent"
                    width: parent.width
                    text: statsPage.forecast
                          ? (statsPage.forecast.percent
                             ? qsTr("Remote share of known days: %1%").arg(statsPage.forecast.percent)
                             : qsTr("Remote share of known days: no known days yet"))
                          : ""
                    color: theme.text
                    font.pixelSize: theme.scaled(15)
                    font.bold: true
                    wrapMode: Text.WordWrap
                }

                Label {
                    objectName: "remoteForecastKnown"
                    width: parent.width
                    text: statsPage.forecast
                          ? qsTr("Known days: %1 (%2 remote, %3 office)")
                            .arg(statsPage.forecast.known).arg(statsPage.forecast.remote)
                            .arg(statsPage.forecast.office)
                          : ""
                    color: theme.textMuted
                    font.pixelSize: theme.scaled(13)
                    wrapMode: Text.WordWrap
                }

                Label {
                    objectName: "remoteForecastPlanned"
                    width: parent.width
                    text: statsPage.forecast
                          ? qsTr("%1 remote planned \u00b7 %2 office planned")
                            .arg(statsPage.forecast.plannedRemote)
                            .arg(statsPage.forecast.plannedOffice)
                          : ""
                    color: theme.textMuted
                    font.pixelSize: theme.scaled(13)
                    wrapMode: Text.WordWrap
                }

                Label {
                    objectName: "remoteForecastRemaining"
                    width: parent.width
                    text: statsPage.forecast
                          ? qsTr("%1 unclassified days to quarter end, counted as calendar days")
                            .arg(statsPage.forecast.unclassifiedRemaining)
                          : ""
                    color: theme.textMuted
                    font.pixelSize: theme.scaled(13)
                    wrapMode: Text.WordWrap
                }
            }

            Rectangle { width: parent.width; height: 1; color: theme.rule }

            // ---- the next fourteen days -----------------------------------------------------
            Column {
                width: parent.width
                spacing: theme.dvalue(6)

                Label {
                    text: qsTr("NEXT 14 DAYS")
                    color: theme.textGhost
                    font.pixelSize: theme.scaled(10)
                    font.letterSpacing: 1.2
                    font.bold: true
                }

                Repeater {
                    model: statsPage.nextDays

                    Row {
                        width: parent.width
                        height: theme.dvalue(30)
                        spacing: theme.dvalue(12)

                        Label {
                            objectName: "remoteNextRow-" + modelData.date
                            width: theme.dvalue(230)
                            anchors.verticalCenter: parent.verticalCenter
                            text: Qt.formatDate(new Date(modelData.date + "T12:00:00"),
                                                "dddd, MMMM d, yyyy")
                            color: theme.text
                            font.pixelSize: theme.scaled(13)
                            elide: Text.ElideRight
                        }

                        DayModeControl {
                            host: statsPage.host
                            journal: statsPage.journal
                            theme: statsPage.theme
                            anchors.verticalCenter: parent.verticalCenter
                            dayDate: modelData.date
                            mode: modelData.mode || ""
                            remoteName: "dayModeRemote-" + modelData.date
                            officeName: "dayModeOffice-" + modelData.date
                        }
                    }
                }
            }

            Rectangle { width: parent.width; height: 1; color: theme.rule }

            // ---- every quarter's fact --------------------------------------------------------
            Column {
                width: parent.width
                spacing: theme.dvalue(6)

                Label {
                    text: qsTr("QUARTERS")
                    color: theme.textGhost
                    font.pixelSize: theme.scaled(10)
                    font.letterSpacing: 1.2
                    font.bold: true
                }

                Label {
                    visible: statsPage.history.length === 0
                    text: qsTr("No written days yet.")
                    color: theme.textFaint
                    font.pixelSize: theme.scaled(12)
                }

                Repeater {
                    model: statsPage.history

                    Rectangle {
                        width: parent.width
                        height: theme.dvalue(34)
                        radius: theme.dvalue(6)
                        color: statsPage.current
                               && modelData.year === statsPage.current.year
                               && modelData.quarter === statsPage.current.quarter
                               ? theme.hover : "transparent"

                        Row {
                            anchors.fill: parent
                            anchors.leftMargin: theme.dvalue(8)
                            anchors.rightMargin: theme.dvalue(8)
                            spacing: theme.dvalue(12)

                            Label {
                                objectName: "remoteQuarterRow"
                                width: parent.width - theme.dvalue(132)
                                anchors.verticalCenter: parent.verticalCenter
                                text: modelData.label + " \u00b7 "
                                      + (modelData.percent ? modelData.percent + "%"
                                                           : qsTr("no written days"))
                                      + " \u00b7 "
                                      + qsTr("%1 remote, %2 office, %3 unclassified of %4 written")
                                        .arg(modelData.remote).arg(modelData.office)
                                        .arg(modelData.unclassified).arg(modelData.written)
                                color: theme.text
                                font.pixelSize: theme.scaled(12)
                                elide: Text.ElideRight
                            }

                            Rectangle {
                                width: theme.dvalue(120)
                                height: theme.dvalue(6)
                                radius: theme.dvalue(3)
                                color: theme.rule
                                anchors.verticalCenter: parent.verticalCenter

                                Rectangle {
                                    width: parent.width * statsPage.fractionOf(modelData.percent)
                                    height: parent.height
                                    radius: theme.dvalue(3)
                                    color: theme.accent
                                }
                            }
                        }
                    }
                }
            }

            Rectangle { width: parent.width; height: 1; color: theme.rule }

            Column {
                width: parent.width
                spacing: theme.dvalue(6)

                Label {
                    objectName: "remoteStatsTotal"
                    width: parent.width
                    text: statsPage.totals
                          ? (statsPage.totals.percent
                             ? qsTr("All quarters: %1% remote \u00b7 %2 of %3 written days")
                               .arg(statsPage.totals.percent).arg(statsPage.totals.remote)
                               .arg(statsPage.totals.written)
                             : qsTr("All quarters: no written days yet"))
                          : ""
                    color: theme.text
                    font.pixelSize: theme.scaled(13)
                    font.bold: true
                    wrapMode: Text.WordWrap
                }

                Label {
                    objectName: "remoteStatsFootnote"
                    width: parent.width
                    text: qsTr("Only written days count toward the fact.")
                    color: theme.textFaint
                    font.pixelSize: theme.scaled(12)
                    wrapMode: Text.WordWrap
                }
            }
        }
    }
}
