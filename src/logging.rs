use std::sync::atomic::{AtomicBool, Ordering};

static QUIET: AtomicBool = AtomicBool::new(false);

pub fn set_quiet(quiet: bool) {
    QUIET.store(quiet, Ordering::Relaxed);
}

pub fn is_quiet() -> bool {
    QUIET.load(Ordering::Relaxed)
}

/// Print a status message (suppressed in quiet mode).
pub fn info(msg: &str) {
    if !is_quiet() {
        eprintln!(">> {msg}");
    }
}
