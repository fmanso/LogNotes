//! Development-only access to the live window: press keys, look at it, count rows.
//!
//! Exists so a test can drive the real QML instead of asserting about it from the outside. Compiled
//! only under the `driver` feature — the shipped application links neither this nor QtTest.

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!(<lognotes-qt/driver_shim.h>);
        include!("cxx-qt-lib/qqmlapplicationengine.h");
        include!("cxx-qt-lib/qstring.h");

        type QQmlApplicationEngine = cxx_qt_lib::QQmlApplicationEngine;
        type QString = cxx_qt_lib::QString;

        #[rust_name = "attach"]
        fn lognotes_attach(engine: &QQmlApplicationEngine) -> bool;
        #[rust_name = "type_text"]
        fn lognotes_type_text(text: &QString) -> bool;
        #[rust_name = "press_key"]
        fn lognotes_press_key(key: i32, modifiers: i32) -> bool;
        #[rust_name = "save_png"]
        fn lognotes_save_png(path: &QString) -> bool;
        #[rust_name = "wait_ms"]
        fn lognotes_wait_ms(ms: i32);
        #[rust_name = "settle"]
        fn lognotes_settle();
        #[rust_name = "focus_name"]
        fn lognotes_focus_name() -> QString;
        #[rust_name = "row_count"]
        fn lognotes_row_count() -> i32;
        #[rust_name = "click_block"]
        fn lognotes_click_block(index: i32) -> bool;
        #[rust_name = "click_block_at"]
        fn lognotes_click_block_at(index: i32, fraction: f64) -> bool;
        #[rust_name = "editor_text"]
        fn lognotes_editor_text(index: i32) -> QString;
        #[rust_name = "editor_cursor"]
        fn lognotes_editor_cursor(index: i32) -> i32;
        #[rust_name = "rendered_text"]
        fn lognotes_rendered_text(index: i32) -> QString;
        #[rust_name = "click_rendered_position"]
        fn lognotes_click_rendered_position(index: i32, position: i32) -> bool;
        #[rust_name = "click_named"]
        fn lognotes_click_named(name: &QString, index: i32) -> bool;
        #[rust_name = "click_named_at"]
        fn lognotes_click_named_at(name: &QString, index: i32, fx: f64, fy: f64) -> bool;
        #[rust_name = "named_text"]
        fn lognotes_named_text(name: &QString, index: i32) -> QString;
        #[rust_name = "note_font"]
        fn lognotes_note_font() -> QString;
        #[rust_name = "click_link"]
        fn lognotes_click_link(index: i32) -> bool;
        #[rust_name = "hover_link"]
        fn lognotes_hover_link(index: i32) -> bool;
        #[rust_name = "hover_block"]
        fn lognotes_hover_block(index: i32) -> bool;
        #[rust_name = "clear_pointer"]
        fn lognotes_clear_pointer() -> bool;
        #[rust_name = "capture_messages"]
        fn lognotes_capture_messages();
        #[rust_name = "message_count"]
        fn lognotes_message_count() -> i32;
        #[rust_name = "message_at"]
        fn lognotes_message_at(index: i32) -> QString;
        #[rust_name = "visible"]
        fn lognotes_visible(name: &QString) -> bool;
        #[rust_name = "row_html"]
        fn lognotes_row_html(index: i32) -> QString;
        #[rust_name = "search_count"]
        fn lognotes_search_count() -> i32;
        #[rust_name = "scroll_to_end"]
        fn lognotes_scroll_to_end() -> bool;
        #[rust_name = "scroll_y"]
        fn lognotes_scroll_y(name: &QString) -> f64;
        #[rust_name = "scroll_named"]
        fn lognotes_scroll_named(name: &QString, y: f64) -> bool;
        #[rust_name = "close_window"]
        fn lognotes_close() -> bool;
        #[rust_name = "journal_property"]
        fn lognotes_journal_property(name: &QString) -> QString;
        #[rust_name = "journal_error"]
        fn lognotes_journal_error() -> QString;
        #[rust_name = "window_visible"]
        fn lognotes_window_visible() -> bool;
        #[rust_name = "window_expands_client_area"]
        fn lognotes_window_expands_client_area() -> bool;
        #[rust_name = "journal_ready"]
        fn lognotes_journal_ready() -> bool;
        #[rust_name = "apply_note_size"]
        fn lognotes_apply_note_size(size: i32) -> bool;
        #[rust_name = "call_journal"]
        fn lognotes_call_journal(method: &QString, argument: &QString) -> bool;
        #[rust_name = "open_named"]
        fn lognotes_open_named(name: &QString) -> bool;
        #[rust_name = "set_agent_busy"]
        fn lognotes_set_agent_busy(busy: bool) -> bool;
        #[rust_name = "close_settings"]
        fn lognotes_close_settings() -> bool;
        #[rust_name = "run_web"]
        fn lognotes_run_web(script: &QString) -> bool;
        #[rust_name = "named_string"]
        fn lognotes_named_string(name: &QString, property: &QString) -> QString;
        #[rust_name = "named_size"]
        fn lognotes_named_size(name: &QString, index: i32) -> QString;
        #[rust_name = "named_bool"]
        fn lognotes_named_bool(name: &QString, property: &QString) -> bool;
        #[rust_name = "click_named_at_drag"]
        fn lognotes_click_named_at_drag(
            name: &QString,
            index: i32,
            fx: f64,
            fy: f64,
            dx: f64,
            dy: f64,
            hold_ms: i32,
        ) -> bool;
        #[rust_name = "press_named_at"]
        fn lognotes_press_named_at(name: &QString, index: i32, fx: f64, fy: f64) -> bool;
        #[rust_name = "release_pressed"]
        fn lognotes_release_pressed() -> bool;
        #[rust_name = "focus_property"]
        fn lognotes_focus_property(property: &QString) -> QString;
        #[rust_name = "named_property"]
        fn lognotes_named_property(name: &QString, property: &QString) -> QString;
        #[rust_name = "accessible"]
        fn lognotes_accessible(name: &QString, index: i32, what: &QString) -> QString;
        #[rust_name = "focus_accessible"]
        fn lognotes_focus_accessible(what: &QString) -> QString;
        #[rust_name = "block_font_size"]
        fn lognotes_block_font_size(index: i32) -> i32;
        #[rust_name = "rendered_font_size"]
        fn lognotes_rendered_font_size(index: i32) -> i32;
        #[rust_name = "named_font_size"]
        fn lognotes_named_font_size(name: &QString, index: i32) -> i32;
        #[rust_name = "set_clipboard_image"]
        fn lognotes_set_clipboard_image(width: i32, height: i32) -> bool;
        #[rust_name = "set_clipboard_text"]
        fn lognotes_set_clipboard_text(text: &QString) -> bool;
        #[rust_name = "clipboard_text"]
        fn lognotes_clipboard_text() -> QString;
        #[rust_name = "set_clipboard_image_and_text"]
        fn lognotes_set_clipboard_image_and_text(text: &QString) -> bool;
        #[rust_name = "call_host"]
        fn lognotes_call_host(method: &QString, args_json: &QString) -> bool;
        #[rust_name = "write_jpeg"]
        fn lognotes_write_jpeg(path: &QString, width: i32, height: i32) -> bool;
    }
}

pub use ffi::*;

/// Qt's own key codes, so a scenario reads like the keymap instead of like numbers.
pub mod key {
    pub const RETURN: i32 = 0x0100_0004;
    pub const TAB: i32 = 0x0100_0001;
    pub const BACKTAB: i32 = 0x0100_0002;
    pub const UP: i32 = 0x0100_0013;
    pub const DOWN: i32 = 0x0100_0015;
    pub const LEFT: i32 = 0x0100_0012;
    pub const RIGHT: i32 = 0x0100_0014;
    pub const Z: i32 = 0x5A;
    pub const V: i32 = 0x56;
    pub const A: i32 = 0x41;
    // Qt::Key_Home/Key_End sit at 0x01000010/0x01000011 — 0x01000007 is Delete.
    pub const END: i32 = 0x0100_0011;
    pub const HOME: i32 = 0x0100_0010;
    pub const PAGEDOWN: i32 = 0x0100_0017;
    pub const S: i32 = 0x53;
    pub const K: i32 = 0x4B;
    pub const B: i32 = 0x42;
    pub const R: i32 = 0x52;
    pub const T: i32 = 0x54;
    pub const SLASH: i32 = 0x2F;
    pub const PERIOD: i32 = 0x2E;
    pub const QUESTION: i32 = 0x3F;
    pub const SPACE: i32 = 0x20;
    pub const ESCAPE: i32 = 0x0100_0000;
}

pub mod modifier {
    pub const NONE: i32 = 0x0000_0000;
    pub const CTRL: i32 = 0x0400_0000;
    pub const SHIFT: i32 = 0x0200_0000;
    pub const ALT: i32 = 0x0800_0000;
}
