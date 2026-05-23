//! Shared setup for all `iec60870` examples (parity with `cs104_server`).
#![allow(dead_code)]

use std::sync::Arc;
use std::time::Duration;

use iec60870::cs104::asdu::{encode_c_ci_na_1, encode_c_cs_na_1, COT_ACTIVATION, QOI_STATION};
use iec60870::cs104::{
    is_peer_disconnect, register_demo_points, standard_demo_initial_state, standard_demo_map,
    Cs104Client, Cs104Config, DemoPointMap, OutstationState,
};
use iec60870::registry::InformationRegistry;
use iec60870::{install_ctrl_c_exit, LicenseError, LicenseManager};

pub fn ctrl_c() {
    install_ctrl_c_exit();
}

pub fn demo_map() -> DemoPointMap {
    standard_demo_map()
}

pub fn demo_initial(map: &DemoPointMap) -> OutstationState {
    standard_demo_initial_state(map)
}

pub fn setup_registry(license: Arc<LicenseManager>, map: &DemoPointMap) -> Result<usize, LicenseError> {
    let mut reg = InformationRegistry::new(license);
    register_demo_points(&mut reg, map)?;
    Ok(reg.len())
}

pub fn print_cs104_client_banner(name: &str, config: &Cs104Config) {
    use iec60870::cs104::Role;
    println!(
        "{name}: role={:?}, connect={}:{}",
        Role::Client,
        config.bind_address,
        config.port
    );
    println!("Press Ctrl+C to exit.");
    println!("Set IEC60870_VERBOSE=1 for APCI trace on stderr.");
    println!(
        "Master APCI: {:?} (set IEC60870_APCI=standard for 68 04 68 07…)",
        config.apci_style
    );
}

fn print_asdu_batch(label: &str, batch: &[iec60870::cs104::ReceivedAsdu]) {
    if batch.is_empty() {
        return;
    }
    println!("{label} ({} ASDU(s)):", batch.len());
    for asdu in batch {
        println!("  <- {}", asdu.summary());
    }
}

fn on_peer_disconnect(e: std::io::Error) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    if is_peer_disconnect(&e) {
        println!("Outstation closed connection.");
        Ok(())
    } else {
        Err(e.into())
    }
}

/// Connect, STARTDT, general interrogation, then print all outstation ASDUs (incl. spontaneous updates).
pub fn cs104_client_session(
    config: &Cs104Config,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut client = match Cs104Client::connect_local(config) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Could not connect (is the outstation example running?): {e}");
            return Ok(());
        }
    };
    match cs104_client_session_body(&mut client) {
        Ok(()) => Ok(()),
        Err(e) => on_peer_disconnect(e),
    }
}

fn cs104_client_session_body(client: &mut Cs104Client) -> std::io::Result<()> {
    client.start_dt()?;
    println!("STARTDT active");

    let stall = Duration::from_millis(50);
    let spontaneous = client.pump_inbound(64, stall)?;
    print_asdu_batch("Initial outstation data", &spontaneous);

    let ca = 1u16;
    client.send_general_interrogation(ca, QOI_STATION)?;
    println!("  -> C_IC_NA_1 general interrogation (QOI={QOI_STATION})");

    let gi = client.pump_inbound_idle(64, stall, 32)?;
    print_asdu_batch("General interrogation response", &gi);
    if gi.is_empty() {
        println!("(no GI response ASDUs — check outstation data transfer and CA=1)");
    } else if gi.len() < 8 {
        println!(
            "(expected ~8 GI ASDUs with default server: ACT_CON + 6 points + ACT_TERM; \
             got {} — rebuild library: cargo build -p iec60870)",
            gi.len()
        );
    }

    println!("Listening for outstation updates (Ctrl+C to exit)...");
    loop {
        match client.pump_inbound_idle(64, stall, 4) {
            Ok(batch) => {
                for asdu in &batch {
                    println!("  <- {}", asdu.summary());
                }
            }
            Err(e) if is_peer_disconnect(&e) => {
                return Err(e);
            }
            Err(e) => return Err(e),
        }
    }
}

/// Connect, STARTDT, GI + clock sync + counter interrogation, then read responses.
pub fn cs104_master_demo_session(
    config: &Cs104Config,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut client = match Cs104Client::connect_local(config) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Could not connect (is the outstation example running?): {e}");
            return Ok(());
        }
    };
    match cs104_master_demo_session_body(&mut client) {
        Ok(()) => Ok(()),
        Err(e) => on_peer_disconnect(e),
    }
}

fn cs104_master_demo_session_body(client: &mut Cs104Client) -> std::io::Result<()> {
    client.start_dt()?;
    println!("STARTDT active");

    let stall = Duration::from_millis(50);
    let spontaneous = client.pump_inbound(64, stall)?;
    print_asdu_batch("Initial outstation data", &spontaneous);

    let ca = 1u16;
    client.send_general_interrogation(ca, QOI_STATION)?;
    println!("  -> C_IC_NA_1 general interrogation (QOI={QOI_STATION})");

    let gi = client.pump_inbound_idle(64, stall, 32)?;
    print_asdu_batch("General interrogation response", &gi);
    if gi.is_empty() {
        println!("(no GI response ASDUs — check outstation data transfer and CA=1)");
    } else if gi.len() < 8 {
        println!(
            "(expected ~8 GI ASDUs with default server: ACT_CON + 6 points + ACT_TERM; \
             got {} — rebuild library: cargo build -p iec60870)",
            gi.len()
        );
    }

    println!("Sending additional demo master commands...");
    client
        .connection_mut()
        .send_asdu(&encode_c_cs_na_1(ca, 0, COT_ACTIVATION, &[0u8; 7]))?;
    println!("  -> C_CS_NA_1 activation");
    client
        .connection_mut()
        .send_asdu(&encode_c_ci_na_1(ca, 0, COT_ACTIVATION, 5))?;
    println!("  -> C_CI_NA_1 activation (QOI=5)");

    let responses = client.pump_inbound_idle(64, stall, 16)?;
    print_asdu_batch("Additional command responses", &responses);

    if spontaneous.is_empty() && gi.is_empty() && responses.is_empty() {
        println!("No ASDUs received within timeout.");
    }
    Ok(())
}
