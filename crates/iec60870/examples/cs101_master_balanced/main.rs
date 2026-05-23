//! CS101 balanced master — connect to `cs101_slave` on the TCP simulator port.

#[path = "../common/demo.rs"]
mod demo;

use std::sync::Arc;

use iec60870::cs101::{run_balanced_master_sim, BalancedMode, Cs101Config};
use iec60870::{asdu, LicenseManager};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    demo::ctrl_c();
    let license = Arc::new(LicenseManager::from_env_embedded());
    let config = Cs101Config::default();
    println!(
        "cs101_master_balanced: mode={:?}, connect={}:{}",
        BalancedMode::Master,
        config.bind_address,
        config.sim_port
    );
    let _ = license.check_asdu_type(asdu::M_SP_NA_1);
    println!("Start `cargo run -p iec60870 --example cs101_slave` first.");
    println!("Press Ctrl+C to stop.");
    if let Err(e) = run_balanced_master_sim() {
        eprintln!("Session error: {e}");
    }
    Ok(())
}
