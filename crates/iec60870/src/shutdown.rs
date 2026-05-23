//! Graceful exit on Ctrl+C for long-running examples and servers.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Once;

static INSTALL: Once = Once::new();
static STOP_REQUESTED: AtomicBool = AtomicBool::new(false);

/// Install a process-wide handler: first Ctrl+C prints a message and exits with code 0.
///
/// Safe to call multiple times (only the first call registers the handler).
pub fn install_ctrl_c_exit() {
    INSTALL.call_once(|| {
        let _ = ctrlc::set_handler(|| {
            if STOP_REQUESTED.swap(true, Ordering::SeqCst) {
                eprintln!("\nForce exit.");
                std::process::exit(1);
            }
            eprintln!("\nCtrl+C — shutting down.");
            std::process::exit(0);
        });
    });
}

/// Whether Ctrl+C was pressed (only set if [`install_ctrl_c_exit`] was called first).
#[allow(dead_code)]
pub fn stop_requested() -> bool {
    STOP_REQUESTED.load(Ordering::SeqCst)
}
