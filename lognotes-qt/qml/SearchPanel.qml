import QtQuick
import QtQuick.Controls

// The results of what is typed in the bar, hanging under the field. Not a Popup: a popup lives in the
// overlay and is positioned by hand, which put it outside the window when the numbers did not agree.
// Anchored inside the window, clipped, and never focused — the field keeps the caret, and Esc, Enter
// and the arrows are handled there.
Rectangle {
    id: searchPanel
    property var host
    property Theme theme
    property var hits
    objectName: "searchPopup"
    visible: host.searchOpen
    z: 20
    height: Math.min(host.height - y - 12, body.implicitHeight)

    function move(step) {
        if (hits.count === 0) {
            return
        }
        host.searchSelected = (host.searchSelected + step + hits.count) % hits.count
        searchList.positionViewAtIndex(host.searchSelected, ListView.Contain)
    }
    color: theme.page
    border.color: theme.border
    radius: theme.dvalue(10)
    clip: true

    Column {
        id: body
        width: parent.width
        spacing: theme.dvalue(0)

        ListView {
            id: searchList
            objectName: "searchList"
            width: parent.width
            height: {
                // Each group's first row carries a small heading above it.
                let total = 0
                for (let i = 0; i < hits.count; i++) {
                    total += 30 + ((i === 0 || i === host.searchFirstBlock) ? 20 : 0)
                }
                return Math.min(320, total)
            }
            model: hits
            clip: true
            interactive: false
            boundsBehavior: Flickable.StopAtBounds

            delegate: Item {
                width: searchList.width
                height: 30 + (labelsGroup ? 20 : 0)
                property bool labelsGroup: index === 0 || index === host.searchFirstBlock

                Accessible.role: Accessible.ListItem
                Accessible.name: model.kind === "page" && host.isBoardName(model.title)
                                ? qsTr("%1, board").arg(model.title) : model.title
                Accessible.selected: host.searchOpen && index === host.searchSelected

                Label {
                    id: groupLabel
                    visible: parent.labelsGroup
                    anchors.top: parent.top
                    anchors.left: parent.left
                    anchors.leftMargin: 14
                    height: 20
                    verticalAlignment: Text.AlignBottom
                    text: model.kind === "page" ? qsTr("Pages") : qsTr("Blocks")
                    color: theme.textFaint
                    font.pixelSize: theme.scaled(10)
                    font.capitalization: Font.AllUppercase
                    font.letterSpacing: 0.4
                }

                Rectangle {
                    id: rowBody
                    anchors.top: parent.labelsGroup ? groupLabel.bottom : parent.top
                    width: parent.width
                    height: 30
                    color: index === host.searchSelected ? theme.hover : "transparent"

                    Label {
                        objectName: "searchTitle"
                        anchors.verticalCenter: parent.verticalCenter
                        anchors.left: parent.left
                        anchors.leftMargin: 14
                        anchors.right: searchBoardMark.visible ? searchBoardMark.left : hitWhere.left
                        anchors.rightMargin: 10
                        height: parent.height
                        verticalAlignment: Text.AlignVCenter
                        clip: true
                        // A block hit is already rendered from the scan; a page name is a plain name.
                        text: model.title
                        textFormat: model.kind === "block" ? Text.RichText : Text.PlainText
                        color: theme.text
                        font.pixelSize: theme.scaled(14)
                        elide: Text.ElideRight
                    }

                    Label {
                        id: searchBoardMark
                        objectName: "searchBoardMark:" + model.title
                        anchors.verticalCenter: parent.verticalCenter
                        anchors.right: hitWhere.left
                        anchors.rightMargin: 6
                        visible: model.kind === "page" && host.isBoardName(model.title)
                        text: visible ? "▦" : ""
                        color: theme.textGhost
                        font.pixelSize: theme.scaled(10)
                        Accessible.ignored: true
                    }

                    Label {
                        id: hitWhere
                        anchors.verticalCenter: parent.verticalCenter
                        anchors.right: parent.right
                        anchors.rightMargin: 14
                        text: model.kind === "page" ? qsTr("page") : host.searchWhere(model)
                        color: theme.textFaint
                        font.pixelSize: theme.scaled(12)
                    }

                    MouseArea {
                        anchors.fill: parent
                        hoverEnabled: true
                        onEntered: host.searchSelected = index
                        onClicked: host.searchActivate(index)
                    }
                }
            }
        }

        Label {
            visible: host.searchMessage !== ""
            width: parent.width - 28
            x: 14
            topPadding: theme.dvalue(10)
            bottomPadding: theme.dvalue(12)
            text: host.searchMessage
            color: theme.dangerText
            font.pixelSize: theme.scaled(13)
            wrapMode: Text.WrapAtWordBoundaryOrAnywhere
        }

        Label {
            visible: host.searchMessage === "" && hits.count > 0
            width: parent.width - 28
            x: 14
            topPadding: theme.dvalue(8)
            bottomPadding: theme.dvalue(10)
            text: qsTr("↑↓ to move · Enter to open · Esc to close")
            color: theme.textGhost
            font.pixelSize: theme.scaled(11)
        }
    }
}
