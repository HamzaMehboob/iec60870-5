//! TLS-wrapped CS104 server demo — interactive outstation on port 19998 (plain TCP; add TLS in production).

#[path = "../common/command_handler.rs"]
mod command_handler;
#[path = "../common/demo.rs"]
mod demo;

use std::sync::Arc;

use command_handler::AppCommandHandler;
use iec60870::cs104::{
    print_cs104_outstation_banner, run_interactive_server_with_handler, tls_demo_config,
};
use iec60870::LicenseManager;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    demo::ctrl_c();
    let license = Arc::new(LicenseManager::from_env_embedded());
    let map = demo::demo_map();
    let reg_len = demo::setup_registry(license.clone(), &map)?;
    let config = tls_demo_config();
    print_cs104_outstation_banner(
        "tls_server",
        &config,
        reg_len,
        &map,
        Some("Wrap accepted TcpStream with rustls (or similar) in production."),
    );
    let initial = demo::demo_initial(&map);
    run_interactive_server_with_handler(config, license, map, AppCommandHandler, initial)?;
    Ok(())
}
