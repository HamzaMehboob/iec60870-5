//! CS104 redundancy A/B listeners — shared interactive outstation on ports N and N+1.

#[path = "../common/command_handler.rs"]
mod command_handler;
#[path = "../common/demo.rs"]
mod demo;

use std::sync::Arc;
use std::thread;

use command_handler::AppCommandHandler;
use iec60870::cs104::{
    print_cs104_outstation_banner, Cs104Config, InteractiveCs104Shared,
};
use iec60870::LicenseManager;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    demo::ctrl_c();
    let license = Arc::new(LicenseManager::from_env_embedded());
    let map = demo::demo_map();
    let reg_len = demo::setup_registry(license.clone(), &map)?;
    let primary = Cs104Config::default();
    let secondary = Cs104Config::with_port(primary.port + 1);
    print_cs104_outstation_banner(
        "cs104_redundancy_server",
        &primary,
        reg_len,
        &map,
        Some(&format!(
            "Backup listener: {}:{}",
            secondary.bind_address, secondary.port
        )),
    );
    let initial = demo::demo_initial(&map);
    let shared = InteractiveCs104Shared::start(license, map, initial);
    let handler = Arc::new(AppCommandHandler);

    let shared_a = shared.clone();
    let handler_a = Arc::clone(&handler);
    let t1 = thread::spawn(move || {
        println!("[A] primary {}:{}", primary.bind_address, primary.port);
        let _ = shared_a.run_cs104_listener(primary, handler_a);
    });

    let handler_b = Arc::clone(&handler);
    let t2 = thread::spawn(move || {
        println!("[B] backup {}:{}", secondary.bind_address, secondary.port);
        let _ = shared.run_cs104_listener(secondary, handler_b);
    });

    let _ = t1.join();
    let _ = t2.join();
    Ok(())
}
