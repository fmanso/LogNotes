//! The scripted live-test harness as its own crate, so building or linting the app never
//! compiles the scenario code, and toggling the driver feature does not invalidate the app
//! binary's crate. It drives the real window from `lognotes-qt` through the driver hooks;
//! nothing here can reach a user's app.

mod livetest;

fn main() {
    lognotes_qt::init_qt();
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|argument| argument == "--livetest") {
        livetest::run();
    }
    if args
        .iter()
        .any(|argument| argument == "--livetest-diagnostics")
    {
        livetest::run_diagnostics();
    }
    if args.iter().any(|argument| argument == "--livetest-error") {
        livetest::run_error();
    }
    if args
        .iter()
        .any(|argument| argument == "--livetest-backup-warning")
    {
        livetest::run_backup_warning();
    }
    if args.iter().any(|argument| argument == "--livetest-scroll") {
        livetest::run_scroll();
    }
    if args
        .iter()
        .any(|argument| argument == "--livetest-navigation")
    {
        livetest::run_navigation();
    }
    eprintln!(
        "usage: lognotes-livetest --livetest|--livetest-diagnostics|--livetest-error|--livetest-backup-warning|--livetest-scroll|--livetest-navigation"
    );
    std::process::exit(2);
}
