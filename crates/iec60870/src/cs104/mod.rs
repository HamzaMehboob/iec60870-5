//! IEC 60870-5-104 (TCP) — minimal blocking implementation for examples and integration.

mod apci;
pub mod asdu;
mod client;
mod commands;
mod connection;
pub mod handler;
pub mod interactive;
mod server;

pub use apci::{log_master_u_pdu, read_apdu, u_format_name, ApciFrameStyle, Apdu};
pub use asdu::{
    encode_m_dp_na_1, encode_m_it_na_1, encode_m_me_na_1, encode_m_sp_na_1, ReceivedAsdu,
    COT_ACTIVATION, COT_SPONTANEOUS, QOI_STATION,
};
pub use client::{is_peer_disconnect, Cs104Client};
pub use commands::{
    default_clock_sync, default_command_activation_confirm, default_counter_interrogation,
    default_general_interrogation, respond_to_master_command, send_instant_activation_confirm,
};
pub use connection::Cs104Connection;
pub use handler::{
    classify_master_command, dispatch_master_command, CommandContext, DefaultCommandHandler,
    MasterCommand, MasterCommandHandler,
};
pub use interactive::{
    print_cs104_outstation_banner, register_demo_points, run_interactive_server,
    run_interactive_server_with_handler, standard_demo_initial_state, standard_demo_map,
    DemoPoint, DemoPointKind, DemoPointMap, DemoPointValue, InteractiveCs104Shared,
    OutstationState, SessionHub,
};
pub use server::{
    handle_outstation_session, handle_outstation_session_with_handler, run_poll_server,
    run_poll_server_with_handler, send_sample_points, Cs104Server, SessionOutcome,
};

/// Client / server role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Client,
    Server,
}

/// Runtime configuration for CS104.
#[derive(Debug, Clone)]
pub struct Cs104Config {
    pub bind_address: String,
    pub port: u16,
    /// APCI on the wire for masters (`IEC60870_APCI`, default **short** `68 04 07…`).
    pub apci_style: apci::ApciFrameStyle,
}

impl Default for Cs104Config {
    fn default() -> Self {
        Self::from_env()
    }
}

impl Cs104Config {
    /// Read `IEC60870_BIND` (default `127.0.0.1`) and `IEC60870_PORT` (default `2404`).
    pub fn from_env() -> Self {
        let bind_address = std::env::var("IEC60870_BIND").unwrap_or_else(|_| "127.0.0.1".into());
        let port = std::env::var("IEC60870_PORT")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(2404);
        Self {
            bind_address,
            port,
            apci_style: apci_style_from_env(),
        }
    }

    /// Default master APCI: short (`68 04 07 00 00 00`), not `68 04 68 07…`.
    pub fn client_default() -> Self {
        Self {
            apci_style: apci::ApciFrameStyle::Short,
            ..Self::from_env()
        }
    }

    pub fn with_port(port: u16) -> Self {
        Self {
            port,
            ..Self::from_env()
        }
    }
}

/// TLS examples use a separate port; wrap `TcpStream` with your TLS provider.
pub fn tls_demo_config() -> Cs104Config {
    Cs104Config {
        port: 19998,
        ..Cs104Config::client_default()
    }
}

/// CS101-over-TCP simulation port (not part of the 104 standard).
pub fn cs101_sim_port() -> u16 {
    2406
}

fn apci_style_from_env() -> apci::ApciFrameStyle {
    match std::env::var("IEC60870_APCI")
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "standard" | "std" | "dual" => apci::ApciFrameStyle::Standard,
        _ => apci::ApciFrameStyle::Short,
    }
}
