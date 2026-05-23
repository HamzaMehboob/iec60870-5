//! IEC 60870-5-101 — minimal balanced/unbalanced API for examples.
//!
//! Examples use **TCP port 2406** as a serial link simulator when no COM port is present.

mod balanced_link;
mod frame;
pub mod interactive;

pub use balanced_link::Cs101BalancedLink;
pub use frame::{build_balanced_frame, read_balanced_frame, write_frame};
pub use interactive::{
    print_cs101_outstation_banner, register_demo_points, run_cs101_cli_loop,
    run_interactive_balanced_slave, run_interactive_balanced_slave_with_handler, Cs101SessionHub,
};
pub use crate::cs104::interactive::{standard_demo_initial_state, standard_demo_map};

use std::io;
use std::net::TcpStream;
use std::time::Duration;

use crate::cs104::asdu::ReceivedAsdu;
use crate::registry::IoAddress;

/// Balanced link-layer operating mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BalancedMode {
    Master,
    Slave,
}

/// Unbalanced link-layer operating mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnbalancedMode {
    Master,
    Slave,
}

/// CS101 stack configuration.
#[derive(Debug, Clone)]
pub struct Cs101Config {
    pub bind_address: String,
    pub port_hint: String,
    pub sim_port: u16,
}

impl Default for Cs101Config {
    fn default() -> Self {
        Self::from_env()
    }
}

impl Cs101Config {
    /// `IEC60870_BIND` (default `127.0.0.1`), `IEC60870_CS101_PORT` (default `2406`).
    pub fn from_env() -> Self {
        let bind_address = std::env::var("IEC60870_BIND").unwrap_or_else(|_| "127.0.0.1".into());
        let sim_port = std::env::var("IEC60870_CS101_PORT")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or_else(crate::cs104::cs101_sim_port);
        Self {
            bind_address,
            port_hint: "COM1".into(),
            sim_port,
        }
    }
}

const CTRL_MASTER_SEND: u8 = 0x53;

/// Legacy one-shot slave (single connect, one frame, then exit).
///
/// Prefer [`run_interactive_balanced_slave`] for parity with `cs104_server`.
pub fn run_balanced_slave_sim(points: &[IoAddress]) -> io::Result<()> {
    use crate::cs104::interactive::DemoPointMap;

    let mut map = DemoPointMap::new(1);
    for p in points {
        if p.ioa != map.sp_ioa && !map.contains_ioa(p.ioa) {
            map = map.add_single_point(p.ioa);
        }
    }
    let license = std::sync::Arc::new(crate::LicenseManager::from_env_embedded());
    run_interactive_balanced_slave(&Cs101Config::default(), license, map)
}

/// Balanced master: connect to slave simulator and read responses.
pub fn run_balanced_master_sim() -> io::Result<()> {
    crate::shutdown::install_ctrl_c_exit();
    let port = Cs101Config::default().sim_port;
    let addr = format!("127.0.0.1:{port}");
    println!("CS101 balanced master connecting to {addr} (Ctrl+C to exit)");
    let mut stream = TcpStream::connect(&addr)?;
    stream.set_read_timeout(Some(Duration::from_secs(30)))?;

    use crate::cs104::asdu::{encode_c_ic_na_1, COT_ACTIVATION, QOI_STATION};
    let gi = encode_c_ic_na_1(1, 0, COT_ACTIVATION, QOI_STATION);
    let frame = build_balanced_frame(1, CTRL_MASTER_SEND, &gi);
    write_frame(&mut stream, &frame)?;
    println!("  -> C_IC_NA_1 general interrogation (QOI={QOI_STATION})");

    loop {
        match read_balanced_frame(&mut stream) {
            Ok((_ctrl, _link, user_data)) => {
                if let Some(asdu) = ReceivedAsdu::parse(&user_data) {
                    println!("  <- {}", asdu.summary());
                }
            }
            Err(e) if e.kind() == io::ErrorKind::TimedOut => break,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// Unbalanced master demo: same simulator with different control field label.
pub fn run_unbalanced_master_sim() -> io::Result<()> {
    println!("CS101 unbalanced master (FCB/FCV simplified) — using TCP simulator");
    run_balanced_master_sim()
}
