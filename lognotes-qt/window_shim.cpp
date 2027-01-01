#include <lognotes-qt/window_shim.h>

#include <QQmlApplicationEngine>
#include <QQuickWindow>
#include <QSurfaceFormat>

#ifdef _WIN32
#include <qt_windows.h>
#include <dwmapi.h>

// The final link is the app's, not Qt's, and its default libraries do not include dwmapi.
#pragma comment(lib, "dwmapi.lib")
#endif

namespace {
#ifdef _WIN32
QQuickWindow* window_of(const QQmlApplicationEngine& engine)
{
    if (engine.rootObjects().isEmpty())
        return nullptr;
    return qobject_cast<QQuickWindow*>(engine.rootObjects().first());
}

HWND window_handle = nullptr;
#endif
} // namespace

void lognotes_prepare_window(const QQmlApplicationEngine& engine)
{
#ifdef _WIN32
    QQuickWindow* window = window_of(engine);
    if (!window)
        return;
    // ExpandedClientAreaHint gives the surface an alpha channel; without an alpha buffer size in
    // the format Qt warns on every swapchain recreation.
    QSurfaceFormat format = window->format();
    if (format.alphaBufferSize() < 8) {
        format.setAlphaBufferSize(8);
        window->setFormat(format);
    }
    window_handle = reinterpret_cast<HWND>(window->winId());

    // The style is set after the window exists, so Qt built it and its system menu without these bits.
    const LONG_PTR style = GetWindowLongPtr(window_handle, GWL_STYLE);
    SetWindowLongPtr(window_handle, GWL_STYLE, style | WS_MINIMIZEBOX | WS_MAXIMIZEBOX);

    GetSystemMenu(window_handle, TRUE);
    if (HMENU menu = GetSystemMenu(window_handle, FALSE)) {
        EnableMenuItem(menu, SC_MINIMIZE, MF_BYCOMMAND | MF_ENABLED);
        EnableMenuItem(menu, SC_MAXIMIZE, MF_BYCOMMAND | MF_ENABLED);
        EnableMenuItem(menu, SC_CLOSE, MF_BYCOMMAND | MF_ENABLED);
    }
#else
    Q_UNUSED(engine);
#endif
}

void lognotes_set_dark_frame(bool dark)
{
#ifdef _WIN32
    if (!window_handle)
        return;
    const BOOL value = dark ? TRUE : FALSE;
    DwmSetWindowAttribute(window_handle, DWMWA_USE_IMMERSIVE_DARK_MODE, &value, sizeof(value));
#else
    Q_UNUSED(dark);
#endif
}
