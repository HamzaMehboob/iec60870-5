//! CS104 client — manual poll loop: STARTDT, general interrogation, then read.

#[path = "../common/demo.rs"]
mod demo;

use std::time::Duration;

use iec60870::cs104::asdu::QOI_STATION;
use iec60870::cs104::{is_peer_disconnect, Cs104Client, Cs104Config};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    demo::ctrl_c();
    let config = Cs104Config::client_default();
    demo::print_cs104_client_banner("cs104_client_no_threads", &config);

    let mut client = match Cs104Client::connect_local(&config) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Could not connect (is cs104_server running?): {e}");
            return Ok(());
        }
    };

    client.connection_mut().send_start_dt_act()?;
    while !client.connection_mut().is_started() {
        match client.connection_mut().poll_once()? {
            Some(_) => {
                if !client.connection_mut().is_started() {
                    client.connection_mut().note_data_transfer_started();
                }
            }
            None => {}
        }
    }
    println!("STARTDT active");

    let spontaneous = client.drain_inbound(64, Duration::from_millis(800))?;
    for asdu in &spontaneous {
        println!("  <- {}", asdu.summary());
    }

    client.send_general_interrogation(1, QOI_STATION)?;
    println!("  -> C_IC_NA_1 general interrogation (QOI={QOI_STATION})");

    client.set_read_timeout(Some(Duration::from_secs(15)))?;
    let mut count = 0usize;
    loop {
        match client.connection_mut().poll_once() {
            Ok(Some(asdu)) => {
                println!("  <- {}", asdu.summary());
                count += 1;
                if count >= 24 {
                    break;
                }
            }
            Ok(None) => continue,
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => break,
            Err(e) if is_peer_disconnect(&e) => {
                println!("Outstation closed connection.");
                return Ok(());
            }
            Err(e) => return Err(e.into()),
        }
    }
    println!("manual poll finished ({count} ASDUs after GI)");
    Ok(())
}
