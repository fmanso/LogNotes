#include "webengine_shim.h"

#include <QtWebEngineQuick/QtWebEngineQuick>

extern "C" void lognotes_webengine_init() {
    QtWebEngineQuick::initialize();
}
