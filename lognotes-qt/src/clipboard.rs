//! The clipboard route for a pasted screenshot. QML has no clipboard, so the shell asks here:
//! the shim answers PNG bytes for an image-only clipboard and nothing for any other, which is
//! what keeps a text paste — and an image-plus-text paste — exactly as it was.

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!(<lognotes-qt/clipboard_shim.h>);

        /// PNG bytes when the clipboard holds an image and no plain text, empty otherwise.
        #[rust_name = "image_png"]
        fn lognotes_clipboard_image_png() -> Vec<u8>;
    }
}

pub use ffi::*;
