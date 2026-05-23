# IEC 60870-5 library (Rust)

**Copyright © Core Embedded Labs.** This software and its documentation are proprietary; see [`LICENSE`](LICENSE).

Rust library and examples for IEC 60870-5-101 and IEC 60870-5-104.

This repository provides:

- **`iec60870` crate** — library intended for embedding in customer SCADA, gateway, or IED projects.
- **Examples** — one runnable example per communication style (CS101 balanced/unbalanced, CS104 client/server, TLS, redundancy, file services, multi-client, threadless variants).
- **Commercial licensing hooks** — evaluation limits on information objects and ASDU types; full capacity unlocked with a vendor-signed license token.

---

## Build

Requirements:

- **Rust** toolchain (see `rust-version` in the workspace `Cargo.toml`; currently **1.74+**).
- On Windows, install [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) (or full VS) if a native dependency prompts for a linker.

From the repository root:

```bash
cargo build -p iec60870
```

Build with vendor-only tooling (key generation and signing — **do not ship to end customers**):

```bash
cargo build -p iec60870 --features vendor-tools
```

Build all examples (from the repository root):

```bash
cargo build -p iec60870 --examples
```

Run the CS104 outstation (listens on `127.0.0.1:2404` by default):

```bash
cargo run -p iec60870 --example cs104_server
```

If `cargo build --examples` fails on Windows with **LNK1104** / *cannot open cs104_server.exe*, a server is still running and locking the file. Stop it first (`Ctrl+C` in its terminal, or `Stop-Process -Name cs104_server -Force` in PowerShell), then build again.

Step-by-step run instructions: [`quickstart.md`](quickstart.md).

Examples:

| Example | Role |
|--------|------|
| `cs101_master_balanced` | CS101 master, balanced link |
| `cs101_master_unbalanced` | CS101 master, unbalanced link |
| `cs101_slave` | CS101 slave |
| `cs101_slave_files` | CS101 + file service |
| `cs104_client` | CS104 passive listener — prints outstation data only |
| `cs104_client_async` | CS104 active master demo (GI, clock sync, CI) on a background thread |
| `cs104_client_no_threads` | CS104 client, manual / threadless loop |
| `cs104_redundancy_server` | Redundant server pair |
| `cs104_server` | CS104 TCP server + interactive CLI (`i 4`, `sp on`, …) |
| `cs104_server_files` | CS104 + file service |
| `cs104_server_no_threads` | CS104 server, threadless |
| `multi_client_server` | Many clients, one outstation |
| `tls_client` | TLS transport (integrate `rustls` / platform TLS) |
| `tls_server` | TLS server |

---

## Use in your project

Add a path or registry dependency (after you publish or vendor the crate):

```toml
[dependencies]
iec60870 = { path = "crates/iec60870" }
```

Typical integration pattern:

1. Construct a [`LicenseManager`](crates/iec60870/src/license.rs) (embed your **public** Ed25519 key — see below).
2. On startup, load a license string from env, file, or KMS and call `apply_license`.
3. Whenever you register points or encode ASDUs, call `check_can_add_point` / `check_asdu_type` (or use [`InformationRegistry`](crates/iec60870/src/registry.rs) as a template).

Evaluation tier limits are defined in [`RuntimeLimits::evaluation`](crates/iec60870/src/limits.rs) — adjust before release.

---

## Commercial licensing model

**Goal:** binaries without a valid license only expose a **small** subset of points and ASDU types; paying customers receive a **signed license file** you generate offline.

### Mechanism (implemented)

- **Ed25519** asymmetric signatures: the product ships with only the **public** key baked in (or loaded from secure storage).
- License payload is JSON ([`LicensePayload`](crates/iec60870/src/license.rs)): max information objects, allowed ASDU type IDs, optional expiry, optional customer id.
- Wire form: `BASE64(payload_json) "." BASE64(signature)`.

### Embed the public key

**Recommended:** compile-time env (CI injects the hex public key for each product line):

```bash
set IEC60870_LICENSE_PUBLIC_HEX=<64 hex chars>
cargo build -p iec60870 --release
```

Or at runtime:

```rust
let mgr = LicenseManager::with_public_key_hex("...64 hex chars...")?;
```

Without a public key, `apply_license` returns `MissingPublicKey` — evaluation limits still apply for local development if you only use `runtime_limits()` defaults, but customers cannot unlock a commercial token until you ship a build that contains your public key.

### Generate keys and sign licenses (vendor only)

```bash
cargo run -p iec60870 --features vendor-tools --bin iec60870-license-gen -- Keygen
```

Store the **private** hex offline (HSM, vault, or air-gapped machine). Distribute only the **public** hex to build pipelines.

Create a payload JSON file (fields match `LicensePayload`), then:

```bash
cargo run -p iec60870 --features vendor-tools --bin iec60870-license-gen -- Sign --payload license.json --secret_hex <PRIVATE_HEX>
```

Send the printed single-line token to the customer; they configure your application to pass it to `apply_license`.

### Legal and product packaging

- Ship a **proprietary license agreement** (see `LICENSE`) with evaluation vs. commercial terms.
- Optionally add a **license server** later (online activation) — the same signed payload can be delivered by an HTTP API instead of a static file; the verification code in this crate stays the same.
- For tamper resistance, combine signing with **obfuscation**, **secure boot attestation**, or **hardware binding** as your threat model requires; cryptography here is a baseline, not a silver bullet.

---

## Support

For licensing and support, contact **Core Embedded Labs** (add your public email or ticket URL here when you publish).
