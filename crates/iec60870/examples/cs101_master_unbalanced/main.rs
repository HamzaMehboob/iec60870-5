//! CS101 unbalanced master — same TCP simulator as balanced master.

#[path = "../common/demo.rs"]
mod demo;

use std::sync::Arc;

use iec60870::cs101::{run_unbalanced_master_sim, Cs101Config, UnbalancedMode};
use iec60870::LicenseManager;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    demo::ctrl_c();
    let license = Arc::new(LicenseManager::from_env_embedded());
    let config = Cs101Config::default();
    println!(
        "cs101_master_unbalanced: mode={:?}, connect={}:{}",
        UnbalancedMode::Master,
        config.bind_address,
        config.sim_port
    );
    println!("{:?}", license.runtime_limits());
    println!("Start `cargo run -p iec60870 --example cs101_slave` first.");
    println!("Press Ctrl+C to stop.");
    if let Err(e) = run_unbalanced_master_sim() {
        eprintln!("Session error: {e}");
    }
    Ok(())
}
