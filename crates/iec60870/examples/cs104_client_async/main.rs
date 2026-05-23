//! CS104 client — background thread runs the same master demo session as `cs104_client`.

#[path = "../common/demo.rs"]
mod demo;

use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use iec60870::cs104::Cs104Config;

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    demo::ctrl_c();
    let config = Cs104Config::client_default();
    demo::print_cs104_client_banner("cs104_client_async", &config);
    println!("Blocking I/O on a worker thread; swap in tokio + Cs104Connection in production.");

    let (tx, rx) = mpsc::channel();
    let cfg = config.clone();
    thread::spawn(move || {
        let result = demo::cs104_master_demo_session(&cfg);
        let _ = tx.send(result);
    });

    match rx.recv_timeout(Duration::from_secs(30)) {
        Ok(Ok(())) => println!("async worker completed successfully"),
        Ok(Err(e)) => eprintln!("async worker error: {e}"),
        Err(mpsc::RecvTimeoutError::Timeout) => println!("async worker timed out"),
        Err(mpsc::RecvTimeoutError::Disconnected) => println!("async worker disconnected"),
    }
    Ok(())
}
