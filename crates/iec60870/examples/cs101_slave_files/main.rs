//! CS101 slave with file-service stub — same interactive stack as `cs101_slave`.

#[path = "../common/command_handler.rs"]
mod command_handler;
#[path = "../common/demo.rs"]
mod demo;

use std::sync::Arc;

use command_handler::AppCommandHandler;
use iec60870::cs101::{
    print_cs101_outstation_banner, run_interactive_balanced_slave_with_handler, Cs101Config,
};
use iec60870::LicenseManager;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    demo::ctrl_c();
    let license = Arc::new(LicenseManager::from_env_embedded());
    let map = demo::demo_map();
    let reg_len = demo::setup_registry(license.clone(), &map)?;
    let config = Cs101Config::default();
    print_cs101_outstation_banner(
        "cs101_slave_files",
        &config,
        reg_len,
        &map,
        Some("File service: directory-ready flag only in this demo."),
    );
    let initial = demo::demo_initial(&map);
    run_interactive_balanced_slave_with_handler(
        &config,
        license,
        map,
        AppCommandHandler,
        initial,
    )?;
    Ok(())
}
