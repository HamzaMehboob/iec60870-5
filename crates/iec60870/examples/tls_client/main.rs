//! TLS CS104 client demo — same master session as `cs104_client` on port 19998.

#[path = "../common/demo.rs"]
mod demo;

use iec60870::cs104::tls_demo_config;

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    demo::ctrl_c();
    let config = tls_demo_config();
    demo::print_cs104_client_banner("tls_client", &config);
    demo::cs104_master_demo_session(&config)?;
    Ok(())
}
