//! CS104 outstation — interactive CLI + accept loop (see `cs104_server` for the reference example).

#[path = "../common/command_handler.rs"]
mod command_handler;
#[path = "../common/demo.rs"]
mod demo;

use std::sync::Arc;

use command_handler::AppCommandHandler;
use iec60870::cs104::{
    print_cs104_outstation_banner, run_interactive_server_with_handler, Cs104Config,
};
use iec60870::LicenseManager;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    demo::ctrl_c();
    let license = Arc::new(LicenseManager::from_env_embedded());
    let map = demo::demo_map();
    let reg_len = demo::setup_registry(license.clone(), &map)?;
    let config = Cs104Config::default();
    print_cs104_outstation_banner(
        "cs104_server_no_threads",
        &config,
        reg_len,
        &map,
        Some("Uses the same interactive server as cs104_server (thread per TCP session)."),
    );
    let initial = demo::demo_initial(&map);
    run_interactive_server_with_handler(config, license, map, AppCommandHandler, initial)?;
    Ok(())
}
