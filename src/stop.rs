use std::process::exit;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::thread;

use signal_hook::consts::{SIGINT, SIGTERM};
use signal_hook::flag;
use signal_hook::iterator::Signals;

use crate::output::clear_progress;
use crate::temp_folder::remove_all_folders;

static IS_STOPPED: LazyLock<Arc<AtomicBool>> = LazyLock::new(Arc::default);

pub(crate) fn clean_up_when_stopped() -> Result<(), String> {
    listen().map_err(|error| format!("could not prepare for Ctrl-C: {error}"))
}

fn listen() -> std::io::Result<()> {
    for signal in [SIGINT, SIGTERM] {
        // The second Ctrl-C stops at once, in case cleaning up takes too long.
        flag::register_conditional_shutdown(signal, exit_code(signal), Arc::clone(&IS_STOPPED))?;
        flag::register(signal, Arc::clone(&IS_STOPPED))?;
    }
    let mut signals = Signals::new([SIGINT, SIGTERM])?;
    thread::spawn(move || {
        if let Some(signal) = signals.forever().next() {
            let _display = clear_progress();
            let _folders = remove_all_folders();
            exit(exit_code(signal));
        }
    });
    Ok(())
}

// Ctrl-C also stops the programs that pnix runs, which must not look like failed pins.
pub(crate) fn wait_if_stopped() {
    while IS_STOPPED.load(Ordering::SeqCst) {
        thread::park();
    }
}

fn exit_code(signal: i32) -> i32 {
    128 + signal
}
