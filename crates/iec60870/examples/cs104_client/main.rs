//! CS104 TCP client (master) — general interrogation, then print outstation data.

#[path = "../common/demo.rs"]
mod demo;

use iec60870::cs104::Cs104Config;

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    demo::ctrl_c();
    let config = Cs104Config::client_default();
    demo::print_cs104_client_banner("cs104_client", &config);
    demo::cs104_client_session(&config)?;
    Ok(())
}
