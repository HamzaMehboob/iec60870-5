# IEC 60870-5 Library — API Documentation

**Copyright © Core Embedded Labs.** Proprietary — see [`LICENSE`](LICENSE).

This document describes the public API of the `iec60870` Rust crate: types, fields, construction, and how they relate. It reflects the **current** implementation (minimal blocking CS101/CS104 stack plus commercial licensing). It is not a full IEC standard tutorial; refer to the IEC 60870-5 series for normative protocol details.

---

## Table of contents

1. [Overview](#overview)
2. [Crate layout and re-exports](#crate-layout-and-re-exports)
3. [Errors](#errors)
4. [ASDU type identifiers](#asdu-type-identifiers)
5. [Runtime limits and licensing](#runtime-limits-and-licensing)
6. [Information registry](#information-registry)
7. [CS104 (IEC 60870-5-104 over TCP)](#cs104-iec-60870-5-104-over-tcp)
8. [CS101 (IEC 60870-5-101 link layer)](#cs101-iec-60870-5-101-link-layer)
9. [Examples map](#examples-map)
10. [Vendor tooling](#vendor-tooling)

---

## Overview

The workspace provides:

| Component | Purpose |
|-----------|---------|
| `iec60870` crate | Protocol building blocks, license enforcement, blocking CS104 client/server, CS101 FT1.2-style frames over a TCP simulator |
| Examples | Runnable demos for each communication style (see repository `examples/`) |
| `iec60870-license-gen` (feature `vendor-tools`) | Offline Ed25519 key generation and license signing — **vendor only** |

**Integration pattern:**

1. Create a [`LicenseManager`](#licensemanager) (embed public key at build or runtime).
2. Optionally call [`apply_license`](#licensemanager) with a customer token.
3. Register points via [`InformationRegistry`](#informationregistry) or your own model, calling [`check_can_add_point`](#licensemanager) / [`check_asdu_type`](#licensemanager).
4. Use [`Cs104Client`](#cs104client) / [`Cs104Server`](#cs104server) or CS101 helpers for I/O.

**Dependency:**

```toml
[dependencies]
iec60870 = { path = "crates/iec60870" }
```

**Build:** Rust **1.74+** (see workspace `Cargo.toml`). From the repo root:

```bash
cargo build -p iec60870
cargo run -p iec60870 --example cs104_server
```

---

## Crate layout and re-exports

Root module: `iec60870::` (see [`crates/iec60870/src/lib.rs`](crates/iec60870/src/lib.rs)).

| Module | Contents |
|--------|----------|
| `iec60870::asdu` | Standard ASDU type ID constants |
| `iec60870::limits` | [`RuntimeLimits`](#runtimelimits) |
| `iec60870::license` | License types and [`LicenseManager`](#licensemanager) |
| `iec60870::registry` | [`IoAddress`](#ioaddress), [`InformationRegistry`](#informationregistry) |
| `iec60870::cs104` | TCP/104 stack (re-exports client, server, connection, ASDU, APCI) |
| `iec60870::cs101` | 101 balanced/unbalanced demos and frame helpers |

**Re-exported at crate root:**

- `Error`, `LicenseError`, `ProtocolError`
- `LicenseManager`, `LicensePayload`, `VerifiedLicense`
- `RuntimeLimits`
- `VERSION` — package version string (`env!("CARGO_PKG_VERSION")`)

---

## Errors

### `Error`

Top-level error for the public API (`thiserror`).

| Variant | Meaning |
|---------|---------|
| `License(LicenseError)` | License parse, verify, or limit violation |
| `Protocol(ProtocolError)` | Protocol-layer failure (e.g. wrapped I/O message from `send_asdu_licensed`) |
| `Config(String)` | Configuration error |
| `Io(std::io::Error)` | Standard I/O error |

### `LicenseError`

| Variant | Meaning |
|---------|---------|
| `InvalidFormat` | Malformed token or public key hex |
| `InvalidEncoding` | Base64 decode failure |
| `InvalidPayload` | JSON does not match [`LicensePayload`](#licensepayload) |
| `BadSignature` | Ed25519 verification failed |
| `Expired` | `not_after` is in the past |
| `LimitExceeded(String)` | Point count would exceed `max_information_objects` |
| `AsduTypeNotAllowed(u8)` | ASDU type ID not in allowed list |
| `MissingPublicKey` | No verifying key configured for `apply_license` |

### `ProtocolError`

| Variant | Meaning |
|---------|---------|
| `Message(String)` | Generic protocol message (placeholder for future stack) |

---

## ASDU type identifiers

Module: `iec60870::asdu`.

These are the standard **type identification** octets (IEC 60870-5-101/104). The license layer can restrict which IDs you may encode or decode.

| Constant | Value | Description |
|----------|-------|-------------|
| `M_SP_NA_1` | 1 | Single-point information, without time tag |
| `M_DP_NA_1` | 3 | Double-point information, without time tag |
| `M_ME_NA_1` | 9 | Measured value, normalized |
| `M_ME_NB_1` | 11 | Measured value, scaled |
| `M_ME_NC_1` | 13 | Measured value, short floating point |
| `M_IT_NA_1` | 15 | Integrated totals |

**Usage with licensing:**

```rust
use iec60870::{asdu, LicenseManager};

let license = LicenseManager::from_env_embedded();
license.check_asdu_type(asdu::M_SP_NA_1)?; // Ok on evaluation tier
license.check_asdu_type(asdu::M_ME_NA_1)?; // Err(AsduTypeNotAllowed) on evaluation tier
```

---

## Runtime limits and licensing

### `RuntimeLimits`

**Fields:**

| Field | Type | Description |
|-------|------|-------------|
| `max_information_objects` | `u32` | Max points that may be registered |
| `allowed_asdu_type_ids` | `Vec<u8>` | Permitted ASDU type IDs |

**Methods:**

| Method | Description |
|--------|-------------|
| `RuntimeLimits::evaluation()` | Built-in unlicensed tier: **32** points, ASDU types **`[1, 3]`** (`M_SP_NA_1`, `M_DP_NA_1`) |
| `unrestricted_for_tests()` | `#[cfg(test)]` only — do not use as production default |

### `LicensePayload`

JSON signed by vendor tooling. Serializable with `serde`.

| Field | Type | Description |
|-------|------|-------------|
| `max_information_objects` | `u32` | Commercial point cap |
| `allowed_asdu_type_ids` | `Vec<u8>` | Allowed type IDs (empty = deny all unless you handle specially) |
| `not_after` | `Option<DateTime<Utc>>` | Optional expiry; `None` = no expiry |
| `customer_id` | `Option<String>` | Optional customer/order reference |

### `VerifiedLicense`

Result of successful verification (not constructed by applications directly).

| Field | Type |
|-------|------|
| `limits` | `RuntimeLimits` |
| `not_after` | `Option<DateTime<Utc>>` |
| `customer_id` | `Option<String>` |

### `LicenseManager`

Thread-safe license state (`RwLock` internally). Share via `Arc<LicenseManager>` in servers.

| Method | Returns | Description |
|--------|---------|-------------|
| `from_env_embedded()` | `Self` | Uses compile-time `IEC60870_LICENSE_PUBLIC_HEX` (64 hex chars) if set; else no embedded key |
| `with_public_key_hex(hex)` | `Result<Self, LicenseError>` | Runtime public key (32 bytes = 64 hex chars) |
| `apply_license(token)` | `Result<(), LicenseError>` | Parse and verify `BASE64(json)."."BASE64(sig)` |
| `clear_license()` | `()` | Revert to evaluation limits |
| `runtime_limits()` | `RuntimeLimits` | Active limits (verified license or evaluation) |
| `asdu_type_allowed(type_id)` | `bool` | Whether type ID is allowed |
| `check_can_add_point(current_count)` | `Result<(), LicenseError>` | Enforce point cap (`current_count` = existing count before add) |
| `check_asdu_type(type_id)` | `Result<(), LicenseError>` | Enforce ASDU allow-list |

**Example — startup and license:**

```rust
use std::sync::Arc;
use iec60870::LicenseManager;

let license = Arc::new(LicenseManager::from_env_embedded());

if let Ok(token) = std::env::var("IEC60870_LICENSE") {
    license.apply_license(&token)?;
}

println!("limits: {:?}", license.runtime_limits());
```

**Embed public key at build (Windows):**

```bat
set IEC60870_LICENSE_PUBLIC_HEX=<64 hex chars>
cargo build -p iec60870 --release
```

Without a public key, `apply_license` returns `MissingPublicKey`; evaluation limits still apply via `runtime_limits()`.

---

## Information registry

Template for enforcing point limits against a shared [`LicenseManager`](#licensemanager).

### `IoAddress`

| Field | Type | Description |
|-------|------|-------------|
| `common_address` | `u16` | ASDU common address (CA) |
| `ioa` | `u32` | Information object address (3-byte IOA in wire format) |

`Debug`, `Clone`, `PartialEq`, `Eq`, `Hash`.

### `InformationRegistry`

| Field / method | Description |
|----------------|-------------|
| `new(license: Arc<LicenseManager>)` | Empty registry |
| `register(addr: IoAddress)` | `check_can_add_point` then push; returns `LicenseError` if over cap |
| `len()` | Number of registered points |
| `points()` | `&[IoAddress]` |
| `license()` | `&Arc<LicenseManager>` |

**Example:**

```rust
use std::sync::Arc;
use iec60870::registry::{InformationRegistry, IoAddress};
use iec60870::LicenseManager;

let license = Arc::new(LicenseManager::from_env_embedded());
let mut reg = InformationRegistry::new(license);
reg.register(IoAddress {
    common_address: 1,
    ioa: 10001,
})?;
```

---

## CS104 (IEC 60870-5-104 over TCP)

Module: `iec60870::cs104`.

### `Role`

| Variant | Use |
|---------|-----|
| `Client` | Master / controlling station |
| `Server` | Outstation / slave |

Used in examples for logging only; not passed into constructors.

### `Cs104Config`

| Field | Default | Description |
|-------|---------|-------------|
| `bind_address` | `"127.0.0.1"` | Server bind address (`IEC60870_BIND`; use `0.0.0.0` for LAN) |
| `port` | `2404` | TCP port (standard CS104) |

| Method | Description |
|--------|-------------|
| `Default` | Default bind and port |
| `with_port(port: u16)` | Override port, keep default bind |

**Helpers:**

| Function | Returns | Description |
|----------|---------|-------------|
| `tls_demo_config()` | `Cs104Config` | Port **19998** for TLS examples (wrap stream with your TLS library) |
| `cs101_sim_port()` | `u16` | **2406** — CS101-over-TCP simulator port (not an IEC 104 standard port) |

---

### APCI (`cs104::apci`)

Application Protocol Control Information for IEC 60870-5-104.

**Constants:**

| Name | Value | Meaning |
|------|-------|---------|
| `START_BYTE` | `0x68` | APCI start |
| `U_STARTDT_ACT` | `0x07` | Start data transfer (activate) |
| `U_STARTDT_CON` | `0x0B` | Start data transfer confirm |
| `U_STOPDT_ACT` | `0x13` | Stop data transfer (activate) |
| `U_STOPDT_CON` | `0x23` | Stop data transfer confirm |
| `U_TESTFR_ACT` | `0x43` | Test frame (activate) |
| `U_TESTFR_CON` | `0x83` | Test frame confirm |

**`Apdu` enum:**

| Variant | Fields | Description |
|---------|--------|-------------|
| `U { function }` | `function: u8` | Unnumbered control (STARTDT, TESTFR, …) |
| `S { recv_seq }` | `recv_seq: u16` | Supervisory (receive sequence) |
| `I { send_seq, recv_seq, asdu }` | sequences + ASDU bytes | Information transfer |

| Method / function | Description |
|-------------------|-------------|
| `Apdu::is_i_format` / `is_s_format` / `is_u_format` | Classify 4-byte control field |
| `Apdu::parse_payload(payload)` | Parse control + optional ASDU body |
| `read_apdu(reader)` | Read one APDU from `Read` |
| `build_u_frame(function)` | Build U-format frame |
| `build_s_frame(recv_seq)` | Build S-format frame |
| `build_i_frame(send_seq, recv_seq, asdu)` | Build I-format frame (panics if ASDU > 253 bytes APDU payload) |
| `write_frame(writer, frame)` | Write and flush |

---

### ASDU encoding and parsing (`cs104::asdu`)

Re-exported at `cs104` level: `encode_m_sp_na_1`, `encode_m_me_na_1`, `ReceivedAsdu`, `COT_*`.

**Cause of transmission constants:**

| Constant | Value |
|----------|-------|
| `COT_SPONTANEOUS` | 3 |
| `COT_INTERROGATED` | 20 |
| `COT_ACTIVATION` | 6 |

**Encoding functions** (return raw ASDU `Vec<u8>` suitable for `send_asdu`):

#### `encode_m_sp_na_1(common_address, ioa, value, cot)`

| Parameter | Type | Description |
|-----------|------|-------------|
| `common_address` | `u16` | CA |
| `ioa` | `u32` | Information object address (3 LE octets on wire) |
| `value` | `bool` | Single-point on/off |
| `cot` | `u16` | Cause of transmission |

Type ID: `asdu::M_SP_NA_1` (1). Variable structure qualifier: 1 object.

#### `encode_m_me_na_1(common_address, ioa, normalized, quality, cot)`

| Parameter | Type | Description |
|-----------|------|-------------|
| `normalized` | `i16` | Normalized value (NVA) |
| `quality` | `u8` | Quality descriptor |

Type ID: `asdu::M_ME_NA_1` (9).

#### `ReceivedAsdu`

Parsed ASDU header + first object (receive path).

| Field | Type |
|-------|------|
| `type_id` | `u8` |
| `cot` | `u16` |
| `common_address` | `u16` |
| `ioa` | `u32` |
| `payload` | `Vec<u8>` |

| Method | Description |
|--------|-------------|
| `parse(raw: &[u8])` | `Option<Self>` if buffer ≥ 10 bytes |
| `single_point_value()` | `Option<bool>` when `type_id == M_SP_NA_1` |

**Example — encode and send:**

```rust
use iec60870::cs104::asdu::{encode_m_sp_na_1, COT_SPONTANEOUS};

let asdu = encode_m_sp_na_1(1, 10001, true, COT_SPONTANEOUS);
conn.send_asdu(&asdu)?;
```

---

### `Cs104Connection<S>`

Generic 104 link over any `S: Read + Write` (plain `TcpStream` or TLS-wrapped stream).

**State (internal):** `send_seq`, `recv_seq`, `started` flag.

| Method | Description |
|--------|-------------|
| `new(stream)` | New connection, sequences 0, not started |
| `is_started()` | Data transfer active after STARTDT handshake |
| `stream_mut()` | `&mut S` for timeouts etc. |
| `send_start_dt_act()` | Master: send U STARTDT ACT |
| `send_start_dt_con()` | Slave: send U STARTDT CON and mark started |
| `send_test_fr_act()` / `send_test_fr_con()` | Test frame U-format |
| `send_asdu(asdu: &[u8])` | I-format; increments `send_seq` |
| `poll_once()` | Read one APDU; handle U/S; return `Option<ReceivedAsdu>` for I-format |
| `send_asdu_licensed(license, type_id, asdu)` | `check_asdu_type` then `send_asdu`; maps I/O to `Error::Protocol` |

**`poll_once` U-format handling:**

- Receives `U_STARTDT_ACT` → sends `U_STARTDT_CON`
- Receives `U_STARTDT_CON` → sets `started = true`
- Receives `U_TESTFR_ACT` → sends `U_TESTFR_CON`

---

### `Cs104Client`

Blocking TCP **master** wrapping `Cs104Connection<TcpStream>`.

| Method | Description |
|--------|-------------|
| `connect(host, config)` | `TcpStream::connect` to `host:config.port` |
| `connect_local(config)` | `127.0.0.1` |
| `set_read_timeout(timeout)` | On underlying stream |
| `connection_mut()` | `&mut Cs104Connection<TcpStream>` for manual poll |
| `start_dt()` | Send STARTDT ACT, poll until `is_started()` |
| `read_asdu_batch(max, idle_timeout)` | Poll until `max` ASDUs or read timeout |

**Example — client:**

```rust
use std::time::Duration;
use iec60870::cs104::{Cs104Client, Cs104Config};

let config = Cs104Config::default();
let mut client = Cs104Client::connect_local(&config)?;
client.start_dt()?;
let batch = client.read_asdu_batch(8, Duration::from_secs(15))?;
for asdu in &batch {
    println!("IOA={} SP={:?}", asdu.ioa, asdu.single_point_value());
}
```

**Threadless client** — use `connection_mut().send_start_dt_act()` and `poll_once()` in your own loop (see `cs104_client_no_threads` example).

---

### `Cs104Server`

Blocking TCP **listener** (outstation).

| Method | Description |
|--------|-------------|
| `new(config)` | Store `Cs104Config` |
| `bind()` | `TcpListener` on `bind_address:port` |
| `local_addr(listener)` | Bound socket address |
| `run(handler)` | Accept loop; `handler(Cs104Connection, SocketAddr)` per session (same thread) |
| `run_threaded(handler)` | Spawn thread per accepted connection (`handler` must be `Send + Sync + 'static`) |

### Session helpers

| Function | Description |
|----------|-------------|
| `handle_outstation_session(conn, peer, license, points, extra_asdu)` | Poll loop: after STARTDT, send sample `M_SP_NA_1` per point; optional extra ASDU slice |
| `send_sample_points(conn, license, points)` | Spontaneous `M_SP_NA_1` for each point (skips if license denies type 1) |
| `run_poll_server(config, license, reg)` | Accept **one** client, then `handle_outstation_session` with `reg.points()` |

**Example — server:**

```rust
use std::sync::Arc;
use iec60870::cs104::{Cs104Config, Cs104Server, handle_outstation_session};
use iec60870::registry::{InformationRegistry, IoAddress};
use iec60870::LicenseManager;

let license = Arc::new(LicenseManager::from_env_embedded());
let mut reg = InformationRegistry::new(license.clone());
reg.register(IoAddress { common_address: 1, ioa: 10001 })?;
let points = reg.points().to_vec();
let config = Cs104Config::default();

Cs104Server::new(config).run(move |conn, peer| {
    handle_outstation_session(conn, peer, license.clone(), &points, None)
})?;
```

**Licensed send on connection:**

```rust
use iec60870::{asdu, Error};

conn.send_asdu_licensed(&license, asdu::M_SP_NA_1, &encoded)?;
```

---

## CS101 (IEC 60870-5-101 link layer)

Module: `iec60870::cs101`.

Examples use **TCP port 2406** (`cs101_sim_port()`) as a serial link simulator when no COM port is available. Real serial integration would replace `TcpStream` with your UART driver but can reuse [`frame`](#cs101-frame-helpers) helpers.

### `BalancedMode` / `UnbalancedMode`

| Enum | Variants | Notes |
|------|----------|-------|
| `BalancedMode` | `Master`, `Slave` | Used in example logging |
| `UnbalancedMode` | `Master`, `Slave` | Unbalanced demo delegates to balanced TCP simulator |

### `Cs101Config`

| Field | Default | Description |
|-------|---------|-------------|
| `port_hint` | `"COM1"` | Human-readable serial hint for logs |
| `sim_port` | `cs101_sim_port()` (2406) | TCP simulator listen/connect port |

### High-level simulation functions

| Function | Role | Description |
|----------|------|-------------|
| `run_balanced_slave_sim(points: &[IoAddress])` | Slave | Listen on `127.0.0.1:sim_port`, read one balanced frame, reply with `M_SP_NA_1` per point |
| `run_balanced_master_sim()` | Master | Connect to simulator, send ping ASDU, read responses until timeout |
| `run_unbalanced_master_sim()` | Master | Logs unbalanced mode; calls `run_balanced_master_sim()` |

### CS101 frame helpers (`cs101::frame`)

Re-exported at `cs101` level: `build_balanced_frame`, `read_balanced_frame`, `write_frame`, `START_BYTE`, `END_BYTE`.

| Constant | Value |
|----------|-------|
| `START_BYTE` | `0x68` |
| `END_BYTE` | `0x16` |

#### `build_balanced_frame(link_addr, control, user_data) -> Vec<u8>`

FT1.2-style variable frame: start, length, repeated start, control, 16-bit LE link address, user data, checksum, end.

#### `read_balanced_frame(reader) -> io::Result<(u8, u16, Vec<u8>)>`

Returns `(control, link_addr, user_data)`.

#### `write_frame(writer, frame)`

Write all bytes and flush.

**Example — custom CS101 session:**

```rust
use iec60870::cs101::{build_balanced_frame, read_balanced_frame, write_frame};
use iec60870::cs104::asdu::{encode_m_sp_na_1, COT_SPONTANEOUS};

let asdu = encode_m_sp_na_1(1, 1001, true, COT_SPONTANEOUS);
let frame = build_balanced_frame(1, 0x73, &asdu); // 0x73 = slave response control in examples
write_frame(&mut stream, &frame)?;
```

---

## Examples map

Run with `cargo run -p iec60870 --example <name>`.

| Example | API highlights |
|---------|----------------|
| `cs104_server` | `Cs104Server::run`, `handle_outstation_session`, `InformationRegistry` |
| `cs104_client` | Passive listener: `connect_local`, `start_dt`, `read_asdu_batch`, print `ReceivedAsdu::summary()` |
| `cs104_client_no_threads` | `connection_mut().poll_once()` manual loop |
| `cs104_client_async` | Active master demo (`cs104_master_demo_session`) on a background thread |
| `cs104_server_no_threads` | `run_poll_server` |
| `multi_client_server` | `Cs104Server::run_threaded` |
| `cs104_redundancy_server` | Two `Cs104Config` ports (`port` and `port+1`) |
| `cs104_server_files` | `encode_m_me_na_1`, `extra_asdu` in `handle_outstation_session` |
| `tls_client` / `tls_server` | `tls_demo_config()` — plain TCP on port 19998; add `rustls` in production |
| `cs101_slave` | `run_balanced_slave_sim` |
| `cs101_master_balanced` | `run_balanced_master_sim`, `BalancedMode` |
| `cs101_master_unbalanced` | `run_unbalanced_master_sim` |
| `cs101_slave_files` | CS101 + file service placeholder |

Typical pairs: `cs104_server` + `cs104_client`; `cs101_slave` + `cs101_master_balanced`.

---

## Vendor tooling

Binary: `iec60870-license-gen` (requires `--features vendor-tools`). **Do not ship to customers.**

```bash
cargo run -p iec60870 --features vendor-tools --bin iec60870-license-gen -- Keygen
cargo run -p iec60870 --features vendor-tools --bin iec60870-license-gen -- Sign --payload license.json --secret_hex <PRIVATE_HEX>
cargo run -p iec60870 --features vendor-tools --bin iec60870-license-gen -- SamplePayload
```

| Subcommand | Output |
|------------|--------|
| `Keygen` | `IEC60870_LICENSE_PUBLIC_HEX` and `IEC60870_LICENSE_PRIVATE_HEX` |
| `Sign` | Single-line token to stdout |
| `SamplePayload` | Pretty-printed sample `LicensePayload` JSON |

Wire token format: `BASE64(payload_json) "." BASE64(signature)` (Ed25519 over raw JSON bytes).

---

## Type relationship diagram

```mermaid
flowchart TB
    subgraph licensing
        LM[LicenseManager]
        RL[RuntimeLimits]
        LP[LicensePayload]
        LM --> RL
        LP --> LM
    end

    subgraph registry
        IR[InformationRegistry]
        IOA[IoAddress]
        IR --> LM
        IR --> IOA
    end

    subgraph cs104
        CFG[Cs104Config]
        CLI[Cs104Client]
        SRV[Cs104Server]
        CONN[Cs104Connection]
        RASDU[ReceivedAsdu]
        CLI --> CONN
        SRV --> CONN
        CONN --> RASDU
        CONN --> LM
    end

    subgraph asdu_layer
        TID[asdu::M_* constants]
        ENC[encode_m_sp_na_1 / encode_m_me_na_1]
        TID --> ENC
        ENC --> CONN
    end

    subgraph cs101
        C101[Cs101Config]
        FR[build_balanced_frame]
        FR --> ENC
    end
```

---

## Implementation notes

- This crate provides a **product-shaped** API boundary; it is **not** a full protocol implementation. File transfer, command ASDUs, clock sync, and full sequence supervision are left to application code or future work.
- **TLS:** use `Cs104Connection` over a TLS `Read + Write` stream; examples use separate port `19998` with plain TCP.
- **Async:** use `Cs104Connection` with `tokio::net::TcpStream` (or a worker thread as in `cs104_client_async`).
- Tune evaluation limits in [`RuntimeLimits::evaluation`](crates/iec60870/src/limits.rs) before shipping evaluation builds.

For build and licensing workflow, see [`README.md`](README.md).
