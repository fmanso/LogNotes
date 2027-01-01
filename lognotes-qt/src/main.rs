//! The shipped LogNotes binary: everything lives in the library so the live-test harness can
//! drive the same window from its own crate.

fn main() {
    lognotes_qt::run();
}
