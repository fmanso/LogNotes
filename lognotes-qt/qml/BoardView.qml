import QtQuick
import QtWebEngine
import QtWebChannel

// The canvas is Excalidraw in a local, offline bundle. The journal object is the only bridge: the
// page asks for blocks and saves the document, and QML pushes the answers back in.
WebEngineView {
    id: blockWeb
    property var host
    property var journal

    WebChannel {
        id: blockChannel
    }

    function registerBridge(bridge) {
        blockChannel.registerObjects({ "bridge": bridge })
    }

    function loadDocument() {
        if (!blockWeb.loaded || !blockWeb.visible || journal.view !== "board"
                || journal.board === "") {
            return
        }
        const document = JSON.stringify(journal.board)
        const theme = JSON.stringify(host.boardThemeObject())
        if (!blockWeb.initialized) {
            blockWeb.initialized = true
            blockWeb.runJavaScript("window.lognotesInit(" + document + "," + theme + ")")
        } else {
            blockWeb.runJavaScript("window.lognotesLoad(" + document + ")")
        }
    }
    objectName: "boardView"
    visible: journal.ready && journal.error === "" && journal.view === "board"
    url: journal.board_web_url()
    webChannel: blockChannel
    settings.localContentCanAccessFileUrls: true
    settings.localContentCanAccessRemoteUrls: false
    settings.javascriptCanOpenWindows: false
    settings.fullScreenSupportEnabled: false

    property bool loaded: false
    property bool initialized: false

    onLoadingChanged: function(loadRequest) {
        if (loadRequest.status === WebEngineView.LoadSucceededStatus) {
            loaded = true
            blockWeb.loadDocument()
        } else if (loadRequest.status === WebEngineView.LoadFailedStatus) {
            loaded = false
        }
    }

    Connections {
        target: journal

        function onBoard_blocksChanged() {
            if (blockWeb.loaded) {
                blockWeb.runJavaScript("window.lognotesBlocks(" + JSON.stringify(journal.board_blocks) + ")")
            }
        }

        function onThemeChanged() {
            if (blockWeb.loaded && blockWeb.initialized) {
                blockWeb.runJavaScript("window.lognotesTheme(" + JSON.stringify(host.boardThemeObject()) + ")")
            }
        }

        function onThemesChanged() {
            if (blockWeb.loaded && blockWeb.initialized) {
                blockWeb.runJavaScript("window.lognotesTheme(" + JSON.stringify(host.boardThemeObject()) + ")")
            }
        }

        function onBoardChanged() {
            if (blockWeb.loaded) {
                blockWeb.loadDocument()
            }
        }

        function onBoard_pickChanged() {
            host.openBlockPicker(journal.board_pick)
        }

        // A card click names a block to open. Rust publishes the request; the window records the
        // board as the previous destination here, where the stacks live, then runs the real open.
        function onBoard_openChanged() {
            if (journal.board_open === "") {
                return
            }
            let request = null
            try {
                request = JSON.parse(journal.board_open)
            } catch (error) {
                request = null
            }
            journal.board_clear_open()
            if (request !== null) {
                host.pendingTerm = ""
                host.openBlockFrom(request.blockId, request.page || "", request.date || "")
            }
        }
    }
}
