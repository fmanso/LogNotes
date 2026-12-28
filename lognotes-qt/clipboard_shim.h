// The clipboard, which QML cannot read: what a screenshot tool leaves there, as PNG bytes.
// Free functions at global scope, like the other shims: cxx looks the symbols up unqualified.

#pragma once

#include <cstdint>

#include <rust/cxx.h>

// The clipboard's image encoded as PNG, but only when the clipboard holds an image and no plain
// text — a screenshot tool's clipboard. An image copied from a browser carries plain text beside
// the pixels and pastes the text, as it always has, so that clipboard answers empty here, as
// does a text-only or empty one.
rust::Vec<std::uint8_t> lognotes_clipboard_image_png();
