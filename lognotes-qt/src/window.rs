//! The window pieces Qt cannot do from QML.

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!(<lognotes-qt/window_shim.h>);
        include!("cxx-qt-lib/qqmlapplicationengine.h");

        type QQmlApplicationEngine = cxx_qt_lib::QQmlApplicationEngine;

        #[rust_name = "prepare"]
        fn lognotes_prepare_window(engine: &QQmlApplicationEngine);
        #[rust_name = "set_dark_frame"]
        fn lognotes_set_dark_frame(dark: bool);
    }
}

pub use ffi::*;
