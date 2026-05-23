//! Vendor-only tool: generate Ed25519 key material and sign [`iec60870::LicensePayload`] JSON.
//!
//! Do **not** ship this binary or your private key to customers.

use std::fs;
use std::path::PathBuf;

use base64::Engine;
use clap::{Parser, Subcommand};
use ed25519_dalek::{Signer, SigningKey};
use rand::rngs::OsRng;
use serde_json::json;

#[derive(Parser)]
#[command(name = "iec60870-license-gen")]
#[command(about = "Generate keys and sign commercial license tokens for iec60870")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Print a new Ed25519 keypair as hex (store the secret offline).
    Keygen,
    /// Sign a license JSON file and print the token string.
    Sign {
        /// Path to JSON matching LicensePayload (see crate docs).
        #[arg(long)]
        payload: PathBuf,
        /// 64-char hex secret seed (from Keygen output).
        #[arg(long)]
        secret_hex: String,
    },
    /// Emit a sample evaluation payload JSON (for documentation/tests).
    SamplePayload,
}

fn main() {
    let cli = Cli::parse();
    match cli.command {
        Commands::Keygen => {
            let mut csprng = OsRng;
            let signing_key = SigningKey::generate(&mut csprng);
            let public = signing_key.verifying_key();
            println!(
                "IEC60870_LICENSE_PUBLIC_HEX={}",
                hex::encode(public.as_bytes())
            );
            println!(
                "IEC60870_LICENSE_PRIVATE_HEX={}",
                hex::encode(signing_key.to_bytes())
            );
        }
        Commands::Sign { payload, secret_hex } => {
            let bytes = parse_hex32(&secret_hex).expect("secret must be 64 hex chars (32 bytes)");
            let signing_key = SigningKey::from_bytes(&bytes);
            let body = fs::read_to_string(&payload).expect("read payload");
            // Validate JSON shape early.
            let _: iec60870::LicensePayload =
                serde_json::from_str(&body).expect("payload JSON must match LicensePayload");
            let sig = signing_key.sign(body.as_bytes());
            let token = format!(
                "{}.{}",
                base64::engine::general_purpose::STANDARD.encode(body.as_bytes()),
                base64::engine::general_purpose::STANDARD.encode(sig.to_bytes()),
            );
            println!("{token}");
        }
        Commands::SamplePayload => {
            let sample = json!({
                "max_information_objects": 100_000u32,
                "allowed_asdu_type_ids": [1u8, 3, 9, 11, 13, 15],
                "not_after": null,
                "customer_id": "DEMO-CUSTOMER"
            });
            println!("{}", serde_json::to_string_pretty(&sample).unwrap());
        }
    }
}

fn parse_hex32(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, chunk) in s.as_bytes().chunks(2).enumerate() {
        let hi = hex_val(chunk[0])?;
        let lo = hex_val(chunk[1])?;
        out[i] = (hi << 4) | lo;
    }
    Some(out)
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(10 + (b - b'a')),
        b'A'..=b'F' => Some(10 + (b - b'A')),
        _ => None,
    }
}
