// Development-only helpers that let a test press real keys and look at the window.
// Compiled only when the `driver` feature is on, so the shipped app carries no test hooks.
//
// Free functions at global scope: cxx looks the symbols up unqualified, so a namespace here would need
// repeating in the bridge.

#pragma once

#include <QString>

class QQmlApplicationEngine;

// Remembers the engine's root object; every other call acts on it.
bool lognotes_attach(const QQmlApplicationEngine& engine);

// Types `text` through the window's focus item, as a keyboard would.
bool lognotes_type_text(const QString& text);

// Presses one key with Qt::KeyboardModifiers.
bool lognotes_press_key(int key, int modifiers);

// Writes the rendered window to `path` as PNG.
bool lognotes_save_png(const QString& path);

// Runs the event loop for `ms` so debounced saves and worker replies can land.
void lognotes_wait_ms(int ms);

// Waits until the model has stopped changing — the state a step should read from.
void lognotes_settle();

// Object name (or class name) of whatever holds keyboard focus — where a keystroke would go.
QString lognotes_focus_name();

// How many rows the journal model currently has.
int lognotes_row_count();

// Moves the pointer over the index-th visible block row, without clicking it. How a hover state is
// checked.
bool lognotes_hover_block(int index);

// Moves the pointer out of the window's content, so a hover state left behind cannot select a
// result or menu row that opens under it later.
bool lognotes_clear_pointer();

// Clicks the centre of the window's index-th visible block editor (0-based).
bool lognotes_click_block(int index);

// Clicks that row at `fraction` across its width — so a click meant only to move the caret can be aimed
// away from a link, which would navigate instead.
bool lognotes_click_block_at(int index, double fraction);

// Text currently shown in the index-th visible block editor, or empty if there is none.
QString lognotes_editor_text(int index);

// Caret position in the index-th visible block editor, or -1 if there is none.
int lognotes_editor_cursor(int index);

// Plain text of the index-th block row at rest — what RichText made of the HTML, whitespace
// collapsing included — or empty while it is being edited.
QString lognotes_rendered_text(int index);

// Clicks the index-th resting block at a shown-text position, using the view's own
// position-to-rectangle mapping — how a click after an omitted image reference is aimed at
// the word it should land on.
bool lognotes_click_rendered_position(int index, int position);


// Clicks the centre of the index-th visible item with this objectName.
bool lognotes_click_named(const QString& name, int index);

// Clicks the index-th visible item at fractions (fx, fy) of its size — so a click can be aimed at a
// control's track rather than its centre.
bool lognotes_click_named_at(const QString& name, int index, double fx, double fy);

// Presses the index-th visible item at fractions (fx, fy) and leaves the button down; release it
// with lognotes_release_pressed. Splitting a click lets a scenario read what the press did before
// the button comes up.
bool lognotes_press_named_at(const QString& name, int index, double fx, double fy);
bool lognotes_release_pressed();

// Sets a numeric property on the index-th item with this objectName. Used by the board scenario to
// open an editor without a synthetic double-click.

// Text shown by the index-th visible item with this objectName — a Label's text, an Image's source —
// or an empty string. How a rendered summary row and a drawn diagram are checked.
QString lognotes_named_text(const QString& name, int index);

// Font family of the first block row's editor — proves the note font reached the notes themselves.
QString lognotes_note_font();

// Clicks a link inside the index-th block row at rest, found with the view's own hit test. False when
// that row is being edited or holds no link.
bool lognotes_click_link(int index);

// Moves the pointer over a link inside the index-th block row at rest, without clicking it — the path
// that used to print a cursorShape error. False when that row is being edited or holds no link.
bool lognotes_hover_link(int index);

// Captures Qt's messages (QML warnings included) so the harness can report what a run printed.
void lognotes_capture_messages();
int lognotes_message_count();
QString lognotes_message_at(int index);

// Whether any item with this objectName is on screen — how the sidebar's toggle is checked.
bool lognotes_visible(const QString& name);

// The HTML of every block row currently rendering its markdown, concatenated — so a check about the
// rendering does not depend on which row happens to be at index 0.

// The HTML the index-th block row renders at rest — what the markdown, or a coloured fence, produced.
QString lognotes_row_html(int index);

// How many rows the quick switcher is showing, or -1 when it is not open.
int lognotes_search_count();

// Puts the column at its end, which is what pulls in an older chunk. Qt Quick ignores synthetic wheel
// events under this compositor, so the harness drives the same end-of-column path directly.
bool lognotes_scroll_to_end();

// Closes the window, running its close handlers.
bool lognotes_close();

// Any string property of the journal model, by name — how the theme, the sidebar and the current page's
// star are checked.
QString lognotes_journal_property(const QString& name);

// The journal model's `error` text, empty when it opened fine.
QString lognotes_journal_error();

// Whether the window is actually shown — grabWindow() happily captures a hidden one, so this is checked.
bool lognotes_window_visible();

// Whether the window asked for an expanded client area — lets a test prove which frame the platform asked for.
bool lognotes_window_expands_client_area();

// The vertical scroll offset of a named Flickable, for asserting that a load did not move it.
double lognotes_scroll_y(const QString& name);

// Sets a named Flickable's vertical scroll offset, so a step can reach a control the settings
// column has scrolled past. Synthetic wheel events do not reach Qt Quick here.
bool lognotes_scroll_named(const QString& name, double y);

// Whether the journal model reports itself ready.
bool lognotes_journal_ready();

// Calls `apply_note_size` on the journal model, the Settings size row's action, without clicking.
bool lognotes_apply_note_size(int size);

// Calls an invokable on the journal model with one string argument — what the settings page's file
// dialogs do once they return. A native folder dialog cannot be driven headlessly, so the step after it
// is driven here instead.
bool lognotes_call_journal(const QString& method, const QString& argument);

// Opens the QML object with this objectName through its own open() slot — how a dialog that normally
// follows a native file picker is shown to the harness.
bool lognotes_open_named(const QString& name);

// Sets the app's agent-busy flag from the harness, as a focused block editor would.
bool lognotes_set_agent_busy(bool busy);

// Calls the window's closeSettings() function; Settings has no visible close control.
bool lognotes_close_settings();
bool lognotes_run_web(const QString& script);
QString lognotes_named_string(const QString& name, const QString& property);

// Any property of the current keyboard-focus item, as text: whether the focus ring is the theme one,
// and which control holds the caret.
QString lognotes_focus_property(const QString& property);

// Any property of the first visible item with this objectName, as text.
QString lognotes_named_property(const QString& name, const QString& property);

// An accessible fact about the first visible item with this objectName: "name", "role", "disabled",
// "focusable", "checked" or "selected". "<no interface>" when Qt exposes none.
QString lognotes_accessible(const QString& name, int index, const QString& what);

// An accessible fact about the current keyboard-focus item, same vocabulary.
QString lognotes_focus_accessible(const QString& what);

// Pixel size of the index-th block row's editor font, and of its rendered view. -1 when absent.
int lognotes_block_font_size(int index);
int lognotes_rendered_font_size(int index);

// Pixel size of the first visible item with this objectName, read from its `font`.
int lognotes_named_font_size(const QString& name, int index);

// Size ("<width>x<height>") of the index-th visible item with this objectName, or empty. Delegate
// items are not QObject children findChild can reach, so a delegate's size is read through the
// visual tree the way clicks are.
QString lognotes_named_size(const QString& name, int index);
bool lognotes_named_bool(const QString& name, const QString& property);

// Clicks the index-th named item at (fx, fy) while drifting by (dx, dy) between press and release,
// holding the press for `holdMs` first — the small movement a hand makes during a real click, which a
// press-and-release at one point never shows.
bool lognotes_click_named_at_drag(const QString& name, int index, double fx, double fy, double dx,
                                  double dy, int holdMs);

// Puts an image-only clipboard in place, as a screenshot tool leaves one.
bool lognotes_set_clipboard_image(int width, int height);

// A plain-text clipboard.
bool lognotes_set_clipboard_text(const QString& text);
QString lognotes_clipboard_text();

// An image with plain text beside it, as copying from a browser leaves.
bool lognotes_set_clipboard_image_and_text(const QString& text);

// Calls a window function with JSON-array arguments — how a step drives the pick/drop halves
// that follow a native dialog or a drag no harness can perform.
bool lognotes_call_host(const QString& method, const QString& argsJson);

// Writes a solid JPEG of the given size — a real file for the /Image pick to attach.
bool lognotes_write_jpeg(const QString& path, int width, int height);
