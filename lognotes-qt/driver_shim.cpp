#include <lognotes-qt/driver_shim.h>

#include <QAbstractItemModel>
#include <QAccessible>
#include <QClipboard>
#include <QJsonArray>
#include <QJsonDocument>
#include <QMimeData>
#include <QMetaObject>
#include <QDebug>
#include <QCoreApplication>
#include <QList>
#include <QEventLoop>
#include <QFont>
#include <QGuiApplication>
#include <QImage>
#include <QInputMethodEvent>
#include <QKeyEvent>
#include <QMutex>
#include <QQmlApplicationEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QQuickTextDocument>
#include <QStringList>
#include <QTextBlock>
#include <QTextCharFormat>
#include <QTextDocument>
#include <QTextLayout>
#include <QTimer>
#include <QWheelEvent>
#include <QPointingDevice>
#include <QMouseEvent>

#include <cstdio>

namespace {
QObject* g_root = nullptr;

QQuickWindow* window() {
    return qobject_cast<QQuickWindow*>(g_root);
}

// The Journal instance is a child of the root window in QML.
QAbstractItemModel* journal_model() {
    if (!g_root) {
        return nullptr;
    }
    const auto models = g_root->findChildren<QAbstractItemModel*>();
    return models.isEmpty() ? nullptr : models.first();
}

// Every message Qt's own handler would have printed, kept in the order it arrived. The QML check
// reads this instead of parsing the terminal, so it sees a warning whether or not stderr is a tty.
QMutex g_messageMutex;
QStringList g_messages;
QtMessageHandler g_previousHandler = nullptr;

void capture_message(QtMsgType type, const QMessageLogContext& context, const QString& message) {
    {
        QMutexLocker locker(&g_messageMutex);
        g_messages.append(message);
    }
    if (g_previousHandler) {
        g_previousHandler(type, context, message);
    } else if (type == QtWarningMsg || type == QtCriticalMsg || type == QtFatalMsg) {
        // Keep a human's terminal readable while the harness is running: the default handler prints
        // through a tty only, and there is none here.
        std::fprintf(stderr, "%s\n", message.toLocal8Bit().constData());
    }
}

void collect_named(QQuickItem* item, const QString& name, QList<QQuickItem*>& out);
QList<QQuickItem*> block_rows();

// The link inside `index`'s rendered row, as a point in that item. A row being edited draws no
// anchors; a row at rest with no link answers false.
bool link_point(int index, QQuickItem** item, QPointF* point) {
    const auto rows = block_rows();
    if (index < 0 || index >= rows.size()) {
        return false;
    }
    QList<QQuickItem*> rendered;
    collect_named(rows.at(index), QStringLiteral("blockRendered"), rendered);
    if (rendered.isEmpty()) {
        return false;
    }
    auto* surface = rendered.first();
    for (qreal y = 2; y < surface->height(); y += 4) {
        for (qreal x = 2; x < surface->width(); x += 8) {
            QString link;
            if (!QMetaObject::invokeMethod(surface, "linkAt", Q_RETURN_ARG(QString, link),
                                           Q_ARG(double, x), Q_ARG(double, y))
                || link.isEmpty()) {
                continue;
            }
            *item = surface;
            *point = QPointF(x, y);
            return true;
        }
    }
    return false;
}
} // namespace

bool lognotes_attach(const QQmlApplicationEngine& engine) {
    if (engine.rootObjects().isEmpty()) {
        return false;
    }
    g_root = engine.rootObjects().first();
    // An input method only delivers to an active window, so bring it up before anything composes.
    if (auto* w = window()) {
        w->requestActivate();
    }
    return g_root != nullptr;
}

bool lognotes_type_text(const QString& text) {
    auto* w = window();
    if (!w) {
        return false;
    }
    // One character at a time, as a keyboard would: Qt routes these to the focus item.
    for (const QChar& character : text) {
        const QString keys(character);
        QKeyEvent press(QEvent::KeyPress, 0, Qt::NoModifier, keys);
        QCoreApplication::sendEvent(w, &press);
        QKeyEvent release(QEvent::KeyRelease, 0, Qt::NoModifier, keys);
        QCoreApplication::sendEvent(w, &release);
    }
    return true;
}

bool lognotes_press_key(int key, int modifiers) {
    auto* w = window();
    if (!w) {
        return false;
    }
    const auto mods = static_cast<Qt::KeyboardModifiers>(modifiers);
    QKeyEvent press(QEvent::KeyPress, key, mods);
    QCoreApplication::sendEvent(w, &press);
    QKeyEvent release(QEvent::KeyRelease, key, mods);
    QCoreApplication::sendEvent(w, &release);
    return true;
}

// Positioners (Column, Row, Grid) and bindings that depend on item geometry update during the render
// loop's polish pass rather than synchronously with the QML change. Between two scripted steps there
// may be no frame, so the harness runs the same polish before reading layout or aiming a click.
void polish_tree(QQuickItem* item) {
    if (!item) {
        return;
    }
    item->ensurePolished();
    const auto children = item->childItems();
    for (auto* child : children) {
        polish_tree(child);
    }
}

void polish_window() {
    if (auto* w = window()) {
        polish_tree(w->contentItem());
    }
}

bool lognotes_save_png(const QString& path) {
    auto* w = window();
    if (!w) {
        return false;
    }
    polish_window();
    return w->grabWindow().save(path);
}

void lognotes_settle() {
    // Every save answers with a snapshot that resets the model, and each reset destroys and rebuilds the
    // delegates. Reading state while that is in flight is how a harness lies to itself, so wait until the
    // model has stopped changing for two ticks.
    auto* model = journal_model();
    if (!model) {
        return;
    }
    // An empty column is not a settled one: wait for the store to answer before judging anything.
    for (int spin = 0; spin < 100; ++spin) {
        if (model->property("ready").toBool() || !model->property("error").toString().isEmpty()) {
            break;
        }
        QEventLoop loop;
        QTimer::singleShot(80, &loop, &QEventLoop::quit);
        loop.exec();
    }

    // Just longer than the 250 ms debounce, so the save a keystroke scheduled has had its chance to run
    // before "nothing has changed" is taken to mean "settled".
    {
        QEventLoop loop;
        QTimer::singleShot(280, &loop, &QEventLoop::quit);
        loop.exec();
    }

    QVariant last = model->property("revision");
    for (int tick = 0; tick < 80; ++tick) {
        QEventLoop loop;
        QTimer::singleShot(60, &loop, &QEventLoop::quit);
        loop.exec();
        const QVariant now = model->property("revision");
        if (tick > 0 && now == last) {
            polish_window();
            return;
        }
        last = now;
    }
    polish_window();
}

void lognotes_wait_ms(int ms) {
    QEventLoop loop;
    QTimer::singleShot(ms, &loop, &QEventLoop::quit);
    loop.exec();
    polish_window();
}

QString lognotes_focus_name() {
    auto* w = window();
    if (!w) {
        return {};
    }
    QQuickItem* item = w->activeFocusItem();
    if (!item) {
        return QStringLiteral("<none>");
    }
    return item->objectName().isEmpty() ? QString::fromLatin1(item->metaObject()->className())
                                        : item->objectName();
}

namespace {
void collect_editors(QQuickItem* item, QList<QQuickItem*>& out) {
    if (!item) {
        return;
    }
    if (item->objectName() == QLatin1String("blockEditor")) {
        out.append(item);
    }
    // Walk the visual tree: ListView delegates live under the content item, not as QObject
    // children of the window.
    for (auto* child : item->childItems()) {
        collect_editors(child, out);
    }
}

// Names, whether or not the item is on screen — a row's rendered view exists even while its editor is the
// one being shown.
void collect_any(QQuickItem* item, const QString& name, QList<QQuickItem*>& out) {
    if (!item) {
        return;
    }
    if (item->objectName() == name) {
        out.append(item);
    }
    for (auto* child : item->childItems()) {
        collect_any(child, name, out);
    }
}

void collect_named(QQuickItem* item, const QString& name, QList<QQuickItem*>& out) {
    if (!item) {
        return;
    }
    if (item->objectName() == name && item->isVisible()) {
        out.append(item);
    }
    for (auto* child : item->childItems()) {
        collect_named(child, name, out);
    }
}

// The column's block rows in document order. A row holds both views of a block — the editor and the
// rendered text — so helpers address a row and then pick the view they need.
QList<QQuickItem*> block_rows() {
    QList<QQuickItem*> rows;
    if (auto* w = window()) {
        collect_named(w->contentItem(), QStringLiteral("blockRow"), rows);
    }
    QList<QQuickItem*> blocks;
    for (auto* row : rows) {
        if (row->property("isBlockRow").toBool()) {
            blocks.append(row);
        }
    }
    return blocks;
}

// Whichever view of the block is on screen — the editor or the rendered text. A row can be much taller
// than its text once a diagram is drawn under it, so a click goes here, not to the row's centre.
QQuickItem* text_surface_of(QQuickItem* row) {
    for (const char* name : {"blockEditor", "blockRendered"}) {
        QList<QQuickItem*> matches;
        collect_named(row, QString::fromLatin1(name), matches);
        if (!matches.isEmpty()) {
            return matches.first();
        }
    }
    return nullptr;
}

// A row's editor, whether or not it is the view currently on screen: its document still holds the raw
// text and its highlighter still styles it.
QQuickItem* editor_of(QQuickItem* row) {
    QList<QQuickItem*> editors;
    collect_editors(row, editors);
    return editors.isEmpty() ? nullptr : editors.first();
}
} // namespace

bool lognotes_click_block(int index) {
    return lognotes_click_block_at(index, 0.5);
}

bool lognotes_click_block_at(int index, double fraction) {
    auto* w = window();
    polish_window();
    const auto rows = block_rows();
    if (!w || index < 0 || index >= rows.size()) {
        return false;
    }
    QQuickItem* item = text_surface_of(rows.at(index));
    if (!item) {
        item = rows.at(index);
    }
    const QPointF centre =
        item->mapToScene(QPointF(item->width() * fraction, item->height() / 2.0));
    const QPointF global = w->mapToGlobal(centre.toPoint());

    QMouseEvent press(QEvent::MouseButtonPress, centre, global, Qt::LeftButton, Qt::LeftButton,
                      Qt::NoModifier);
    QCoreApplication::sendEvent(w, &press);
    QMouseEvent release(QEvent::MouseButtonRelease, centre, global, Qt::LeftButton, Qt::NoButton,
                        Qt::NoModifier);
    QCoreApplication::sendEvent(w, &release);
    return true;
}

QString lognotes_editor_text(int index) {
    const auto rows = block_rows();
    if (index < 0 || index >= rows.size()) {
        return {};
    }
    auto* editor = editor_of(rows.at(index));
    return editor ? editor->property("text").toString() : QString();
}

int lognotes_editor_cursor(int index) {
    const auto rows = block_rows();
    if (index < 0 || index >= rows.size()) {
        return -1;
    }
    auto* editor = editor_of(rows.at(index));
    return editor ? editor->property("cursorPosition").toInt() : -1;
}

namespace {
QQuickItem* rendered_of(QQuickItem* row) {
    QList<QQuickItem*> matches;
    collect_any(row, QStringLiteral("blockRendered"), matches);
    return matches.isEmpty() ? nullptr : matches.first();
}
} // namespace

QString lognotes_rendered_text(int index) {
    const auto rows = block_rows();
    if (index < 0 || index >= rows.size()) {
        return {};
    }
    auto* rendered = rendered_of(rows.at(index));
    if (!rendered) {
        return QString();
    }
    // The RichText document is the authority: plainText stays empty until the item
    // has been laid out on screen, which a tall row above the viewport may not have.
    if (auto* quick = rendered->property("textDocument").value<QQuickTextDocument*>()) {
        if (auto* document = quick->textDocument()) {
            return document->toPlainText();
        }
    }
    return rendered->property("plainText").toString();
}

bool lognotes_click_rendered_position(int index, int position) {
    auto* w = window();
    polish_window();
    const auto rows = block_rows();
    if (!w || index < 0 || index >= rows.size()) {
        return false;
    }
    auto* rendered = rendered_of(rows.at(index));
    if (!rendered) {
        return false;
    }
    QRectF rect;
    if (!QMetaObject::invokeMethod(rendered, "positionToRectangle",
                                   Q_RETURN_ARG(QRectF, rect), Q_ARG(int, position))) {
        return false;
    }
    const QPointF point =
        rendered->mapToScene(QPointF(rect.x() + 1.0, rect.y() + rect.height() / 2.0));
    const QPointF global = w->mapToGlobal(point.toPoint());
    QMouseEvent press(QEvent::MouseButtonPress, point, global, Qt::LeftButton, Qt::LeftButton,
                      Qt::NoModifier);
    QCoreApplication::sendEvent(w, &press);
    QMouseEvent release(QEvent::MouseButtonRelease, point, global, Qt::LeftButton, Qt::NoButton,
                        Qt::NoModifier);
    QCoreApplication::sendEvent(w, &release);
    return true;
}


bool lognotes_click_named(const QString& name, int index) {
    auto* w = window();
    if (!w) {
        return false;
    }
    polish_window();
    QList<QQuickItem*> matches;
    collect_named(w->contentItem(), name, matches);

    if (index < 0 || index >= matches.size()) {
        return false;
    }
    auto* item = matches.at(index);
    const QPointF centre = item->mapToScene(QPointF(item->width() / 2.0, item->height() / 2.0));
    const QPointF global = w->mapToGlobal(centre.toPoint());
    QMouseEvent press(QEvent::MouseButtonPress, centre, global, Qt::LeftButton, Qt::LeftButton,
                      Qt::NoModifier);
    QCoreApplication::sendEvent(w, &press);
    QMouseEvent release(QEvent::MouseButtonRelease, centre, global, Qt::LeftButton, Qt::NoButton,
                        Qt::NoModifier);
    QCoreApplication::sendEvent(w, &release);
    return true;
}

bool lognotes_click_named_at(const QString& name, int index, double fx, double fy) {
    auto* w = window();
    if (!w) {
        return false;
    }
    polish_window();
    QList<QQuickItem*> matches;
    collect_named(w->contentItem(), name, matches);

    if (index < 0 || index >= matches.size()) {
        return false;
    }
    auto* item = matches.at(index);
    const QPointF point =
        item->mapToScene(QPointF(item->width() * fx, item->height() * fy));
    const QPointF global = w->mapToGlobal(point.toPoint());
    QMouseEvent press(QEvent::MouseButtonPress, point, global, Qt::LeftButton, Qt::LeftButton,
                      Qt::NoModifier);
    QCoreApplication::sendEvent(w, &press);
    QMouseEvent release(QEvent::MouseButtonRelease, point, global, Qt::LeftButton, Qt::NoButton,
                        Qt::NoModifier);
    QCoreApplication::sendEvent(w, &release);
    return true;
}

QString lognotes_named_text(const QString& name, int index) {
    auto* w = window();
    if (!w) {
        return QString();
    }
    QList<QQuickItem*> matches;
    collect_named(w->contentItem(), name, matches);

    if (index < 0 || index >= matches.size()) {
        return QString();
    }
    auto* item = matches.at(index);
    // A Label carries `text`, an Image carries `source`; read whichever this item has.
    const QVariant text = item->property("text");
    if (text.isValid() && !text.toString().isEmpty()) {
        return text.toString();
    }
    return item->property("source").toString();
}

QString lognotes_note_font() {
    const auto rows = block_rows();
    if (rows.isEmpty()) {
        return {};
    }
    auto* editor = editor_of(rows.first());
    return editor ? editor->property("font").value<QFont>().family() : QString();
}

namespace {
void move_pointer(QQuickWindow* w, const QPointF& scene) {
    QMouseEvent move(QEvent::MouseMove, scene, w->mapToGlobal(scene.toPoint()), Qt::NoButton,
                     Qt::NoButton, Qt::NoModifier);
    QCoreApplication::sendEvent(w, &move);
}
} // namespace

bool lognotes_click_link(int index) {
    auto* w = window();
    QQuickItem* item = nullptr;
    QPointF point;
    if (!w || !link_point(index, &item, &point)) {
        return false;
    }
    const QPointF scene = item->mapToScene(point);
    const QPointF global = w->mapToGlobal(scene.toPoint());
    QMouseEvent press(QEvent::MouseButtonPress, scene, global, Qt::LeftButton, Qt::LeftButton,
                      Qt::NoModifier);
    QCoreApplication::sendEvent(w, &press);
    QMouseEvent release(QEvent::MouseButtonRelease, scene, global, Qt::LeftButton, Qt::NoButton,
                        Qt::NoModifier);
    QCoreApplication::sendEvent(w, &release);
    // A click does not move the pointer, so a mouse left standing over the link would hover whatever
    // opens there later — the slash menu's rows select themselves on hover. Move it out of the column.
    move_pointer(w, QPointF(2, 2));
    return true;
}

bool lognotes_hover_link(int index) {
    auto* w = window();
    QQuickItem* item = nullptr;
    QPointF point;
    if (!w || !link_point(index, &item, &point)) {
        return false;
    }
    move_pointer(w, item->mapToScene(point));
    return true;
}

bool lognotes_hover_block(int index) {
    auto* w = window();
    if (!w) {
        return false;
    }
    polish_window();
    const auto rows = block_rows();
    if (index < 0 || index >= rows.size()) {
        return false;
    }
    QQuickItem* item = text_surface_of(rows.at(index));
    if (!item) {
        item = rows.at(index);
    }
    move_pointer(w, item->mapToScene(QPointF(2, item->height() / 2.0)));
    return true;
}

bool lognotes_clear_pointer() {
    auto* w = window();
    if (!w) {
        return false;
    }
    move_pointer(w, QPointF(2, 2));
    return true;
}

void lognotes_capture_messages() {
    if (g_previousHandler) {
        return;
    }
    g_previousHandler = qInstallMessageHandler(capture_message);
}

int lognotes_message_count() {
    QMutexLocker locker(&g_messageMutex);
    return g_messages.size();
}

QString lognotes_message_at(int index) {
    QMutexLocker locker(&g_messageMutex);
    if (index < 0 || index >= g_messages.size()) {
        return {};
    }
    return g_messages.at(index);
}

bool lognotes_visible(const QString& name) {
    auto* w = window();
    if (!w) {
        return false;
    }
    QList<QQuickItem*> matches;
    collect_named(w->contentItem(), name, matches);
    return !matches.isEmpty();
}


QString lognotes_row_html(int row) {
    const auto rows = block_rows();
    if (row < 0 || row >= rows.size()) {
        return QString();
    }
    QList<QQuickItem*> rendered;
    collect_any(rows.at(row), QStringLiteral("blockRendered"), rendered);
    return rendered.isEmpty() ? QString() : rendered.first()->property("text").toString();
}

int lognotes_search_count() {
    auto* w = window();
    if (!w) {
        return -1;
    }
    QList<QQuickItem*> matches;
    collect_named(w->contentItem(), QStringLiteral("searchList"), matches);
    if (matches.isEmpty()) {
        return -1;
    }
    return matches.first()->property("count").toInt();
}

bool lognotes_scroll_to_end() {
    auto* w = window();
    if (!w) {
        return false;
    }
    QList<QQuickItem*> columns;
    collect_named(w->contentItem(), QStringLiteral("column"), columns);
    if (columns.isEmpty()) {
        return false;
    }
    return QMetaObject::invokeMethod(columns.first(), "positionViewAtEnd");
}

double lognotes_scroll_y(const QString& name) {
    auto* w = window();
    if (!w) {
        return -1.0;
    }
    QList<QQuickItem*> matches;
    collect_named(w->contentItem(), name, matches);
    if (matches.isEmpty()) {
        return -1.0;
    }
    return matches.first()->property("contentY").toDouble();
}

bool lognotes_scroll_named(const QString& name, double y) {
    auto* w = window();
    if (!w) {
        return false;
    }
    QList<QQuickItem*> matches;
    collect_named(w->contentItem(), name, matches);
    if (matches.isEmpty()) {
        return false;
    }
    // A request past the end means the end: Flickable does not clamp a programmatic
    // contentY on its own, and an unclamped overshoot puts every item off screen. When the
    // content fits the viewport there is nowhere to scroll, so every request lands at 0;
    // passing the request through there overshoots by the full amount.
    const double limit = matches.first()->property("contentHeight").toDouble()
                         - matches.first()->height();
    const double clamped = limit <= 0.0 ? 0.0 : (y < 0.0 ? 0.0 : (y > limit ? limit : y));
    matches.first()->setProperty("contentY", clamped);
    return true;
}

bool lognotes_close() {
    auto* w = window();
    return w ? w->close() : false;
}

QString lognotes_journal_property(const QString& name) {
    auto* model = journal_model();
    return model ? model->property(name.toUtf8().constData()).toString() : QString();
}

QString lognotes_journal_error() {
    auto* model = journal_model();
    return model ? model->property("error").toString() : QStringLiteral("<no model>");
}

bool lognotes_window_visible() {
    auto* w = window();
    return w && w->isVisible();
}

bool lognotes_window_expands_client_area() {
    auto* w = window();
    return w && w->flags().testFlag(Qt::ExpandedClientAreaHint);
}

bool lognotes_journal_ready() {
    auto* model = journal_model();
    return model && model->property("ready").toBool();
}

bool lognotes_apply_note_size(int size) {
    auto* model = journal_model();
    if (!model) {
        return false;
    }
    return QMetaObject::invokeMethod(model, "apply_note_size", Q_ARG(int, size));
}

bool lognotes_call_journal(const QString& method, const QString& argument) {
    auto* model = journal_model();
    if (!model) {
        return false;
    }
    return QMetaObject::invokeMethod(model,
                                     method.toUtf8().constData(),
                                     Q_ARG(QString, argument));
}

bool lognotes_set_agent_busy(bool busy) {
    auto* model = journal_model();
    if (!model) {
        return false;
    }
    return QMetaObject::invokeMethod(model, "set_agent_busy", Q_ARG(bool, busy));
}

bool lognotes_close_settings() {
    if (!g_root) {
        return false;
    }
    return QMetaObject::invokeMethod(g_root, "closeSettings");
}

bool lognotes_run_web(const QString& script) {
    if (!g_root) {
        return false;
    }
    auto* view = g_root->findChild<QObject*>("boardView");
    if (!view) {
        return false;
    }
    return QMetaObject::invokeMethod(view, "runJavaScript", Q_ARG(QString, script));
}

QString lognotes_named_string(const QString& name, const QString& property) {
    if (!g_root) {
        return QString();
    }
    // The root window is not its own child; allow `mainWindow` to name it so window-level state
    // (history stacks, Settings) can be read.
    auto* view = g_root->objectName() == name ? g_root : g_root->findChild<QObject*>(name);
    if (!view) {
        return QString();
    }
    return view->property(property.toUtf8().constData()).toString();
}

namespace {
QString accessible_fact(QQuickItem* item, const QString& what) {
    if (!item) {
        return QStringLiteral("<no item>");
    }
    QAccessibleInterface* iface = QAccessible::queryAccessibleInterface(item);
    if (!iface) {
        return QStringLiteral("<no interface>");
    }
    if (what == QLatin1String("name")) {
        return iface->text(QAccessible::Name);
    }
    if (what == QLatin1String("description")) {
        return iface->text(QAccessible::Description);
    }
    if (what == QLatin1String("role")) {
        return QString::number(static_cast<int>(iface->role()));
    }
    const QAccessible::State state = iface->state();
    if (what == QLatin1String("disabled")) {
        return state.disabled ? QStringLiteral("true") : QStringLiteral("false");
    }
    if (what == QLatin1String("focusable")) {
        return state.focusable ? QStringLiteral("true") : QStringLiteral("false");
    }
    if (what == QLatin1String("checked")) {
        return state.checked ? QStringLiteral("true") : QStringLiteral("false");
    }
    if (what == QLatin1String("selected")) {
        return state.selected ? QStringLiteral("true") : QStringLiteral("false");
    }
    return QStringLiteral("<unknown fact>");
}

QQuickItem* visible_named(const QString& name, int index) {
    if (!g_root) {
        return nullptr;
    }
    QList<QQuickItem*> matches;
    collect_named(window()->contentItem(), name, matches);
    return index >= 0 && index < matches.size() ? matches.at(index) : nullptr;
}
} // namespace

QString lognotes_focus_property(const QString& property) {
    auto* w = window();
    if (!w || !w->activeFocusItem()) {
        return QStringLiteral("<no focus>");
    }
    return w->activeFocusItem()
        ->property(property.toUtf8().constData())
        .toString();
}

QString lognotes_named_property(const QString& name, const QString& property) {
    auto* item = visible_named(name, 0);
    if (!item) {
        return QString();
    }
    return item->property(property.toUtf8().constData()).toString();
}

QString lognotes_accessible(const QString& name, int index, const QString& what) {
    return accessible_fact(visible_named(name, index), what);
}

QString lognotes_focus_accessible(const QString& what) {
    auto* w = window();
    return accessible_fact(w ? w->activeFocusItem() : nullptr, what);
}

int lognotes_block_font_size(int index) {
    const auto rows = block_rows();
    if (index < 0 || index >= rows.size()) {
        return -1;
    }
    auto* editor = editor_of(rows.at(index));
    return editor ? editor->property("font").value<QFont>().pixelSize() : -1;
}

int lognotes_rendered_font_size(int index) {
    const auto rows = block_rows();
    if (index < 0 || index >= rows.size()) {
        return -1;
    }
    QList<QQuickItem*> rendered;
    collect_any(rows.at(index), QStringLiteral("blockRendered"), rendered);
    return rendered.isEmpty() ? -1 : rendered.first()->property("font").value<QFont>().pixelSize();
}

int lognotes_named_font_size(const QString& name, int index) {
    auto* item = visible_named(name, index);
    return item ? item->property("font").value<QFont>().pixelSize() : -1;
}

QString lognotes_named_size(const QString& name, int index) {
    QQuickItem* item = visible_named(name, index);
    if (!item) {
        return QString();
    }
    return QStringLiteral("%1x%2").arg(item->width()).arg(item->height());
}

bool lognotes_named_bool(const QString& name, const QString& property) {
    if (!g_root) {
        return false;
    }
    auto* view = g_root->objectName() == name ? g_root : g_root->findChild<QObject*>(name);
    if (!view) {
        return false;
    }
    return view->property(property.toUtf8().constData()).toBool();
}

bool lognotes_open_named(const QString& name) {
    if (!g_root) {
        return false;
    }
    const auto matches = g_root->findChildren<QObject*>(name);
    if (matches.isEmpty()) {
        return false;
    }
    return QMetaObject::invokeMethod(matches.first(), "open");
}

namespace {
QPointF g_press_scene;
bool g_press_down = false;

void spin_ms(int ms) {
    QEventLoop loop;
    QTimer::singleShot(ms, &loop, &QEventLoop::quit);
    loop.exec();
}

bool press_at(QQuickWindow* w, const QPointF& scene) {
    const QPointF global = w->mapToGlobal(scene.toPoint());
    QMouseEvent press(QEvent::MouseButtonPress, scene, global, Qt::LeftButton, Qt::LeftButton,
                      Qt::NoModifier);
    QCoreApplication::sendEvent(w, &press);
    return true;
}

bool release_at(QQuickWindow* w, const QPointF& scene) {
    const QPointF global = w->mapToGlobal(scene.toPoint());
    QMouseEvent release(QEvent::MouseButtonRelease, scene, global, Qt::LeftButton, Qt::NoButton,
                        Qt::NoModifier);
    QCoreApplication::sendEvent(w, &release);
    return true;
}
} // namespace

bool lognotes_press_named_at(const QString& name, int index, double fx, double fy) {
    auto* w = window();
    auto* item = visible_named(name, index);
    if (!w || !item) {
        return false;
    }
    g_press_scene = item->mapToScene(QPointF(item->width() * fx, item->height() * fy));
    g_press_down = press_at(w, g_press_scene);
    return g_press_down;
}

bool lognotes_release_pressed() {
    auto* w = window();
    if (!w || !g_press_down) {
        return false;
    }
    g_press_down = false;
    return release_at(w, g_press_scene);
}

bool lognotes_click_named_at_drag(const QString& name, int index, double fx, double fy, double dx,
                                  double dy, int holdMs) {
    auto* w = window();
    auto* item = visible_named(name, index);
    if (!w || !item) {
        return false;
    }
    const QPointF start =
        item->mapToScene(QPointF(item->width() * fx, item->height() * fy));
    press_at(w, start);
    if (holdMs > 0) {
        spin_ms(holdMs);
    }
    // Four small moves, as a hand settling on a small target makes them, then the release there.
    for (int step = 1; step <= 4; ++step) {
        const QPointF at(start.x() + dx * step / 4.0, start.y() + dy * step / 4.0);
        const QPointF global = w->mapToGlobal(at.toPoint());
        QMouseEvent move(QEvent::MouseMove, at, global, Qt::LeftButton, Qt::LeftButton,
                         Qt::NoModifier);
        QCoreApplication::sendEvent(w, &move);
    }
    return release_at(w, QPointF(start.x() + dx, start.y() + dy));
}

int lognotes_row_count() {
    auto* model = journal_model();
    return model ? model->rowCount() : -1;
}


namespace {
QImage clipboard_picture(int width, int height) {
    QImage image(width, height, QImage::Format_RGB32);
    for (int y = 0; y < height; ++y) {
        for (int x = 0; x < width; ++x) {
            image.setPixel(x, y, qRgb(x * 255 / qMax(1, width), y * 255 / qMax(1, height), 128));
        }
    }
    return image;
}
} // namespace

bool lognotes_set_clipboard_image(int width, int height) {
    auto* mime = new QMimeData();
    mime->setImageData(clipboard_picture(width, height));
    QGuiApplication::clipboard()->setMimeData(mime);
    return true;
}

bool lognotes_set_clipboard_text(const QString& text) {
    QGuiApplication::clipboard()->setText(text);
    return true;
}

QString lognotes_clipboard_text() {
    if (auto* clipboard = QGuiApplication::clipboard()) {
        return clipboard->text();
    }
    return QString();
}

bool lognotes_set_clipboard_image_and_text(const QString& text) {
    auto* mime = new QMimeData();
    mime->setImageData(clipboard_picture(64, 48));
    mime->setText(text);
    QGuiApplication::clipboard()->setMimeData(mime);
    return true;
}

bool lognotes_call_host(const QString& method, const QString& argsJson) {
    if (!g_root) {
        return false;
    }
    const QJsonArray args = QJsonDocument::fromJson(argsJson.toUtf8()).array();
    QList<QVariant> values;
    for (const QJsonValue& arg : args) {
        values.append(arg.toVariant());
    }
    const QByteArray name = method.toUtf8();
    switch (values.size()) {
    case 0:
        return QMetaObject::invokeMethod(g_root, name.constData());
    case 1:
        return QMetaObject::invokeMethod(g_root, name.constData(), Q_ARG(QVariant, values.at(0)));
    case 2:
        return QMetaObject::invokeMethod(g_root, name.constData(), Q_ARG(QVariant, values.at(0)),
                                         Q_ARG(QVariant, values.at(1)));
    case 3:
        return QMetaObject::invokeMethod(g_root, name.constData(), Q_ARG(QVariant, values.at(0)),
                                         Q_ARG(QVariant, values.at(1)),
                                         Q_ARG(QVariant, values.at(2)));
    default:
        return false;
    }
}

bool lognotes_write_jpeg(const QString& path, int width, int height) {
    QImage image(width, height, QImage::Format_RGB32);
    image.fill(QColor(70, 120, 180));
    return image.save(path, "JPEG");
}
