# Quickstart

Run all commands from the repository root.

## Prerequisites

1. Install Rust 1.74+ ([rustup](https://rustup.rs/)).
2. On Windows, install [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) if the linker is missing.

## Build

```bash
cargo build -p iec60870
```

Build every example:

```bash
cargo build -p iec60870 --examples
```

Optional vendor tools (license signing only):

```bash
cargo build -p iec60870 --features vendor-tools
```

## CS104 (TCP port 2404)

By default the server binds to **`127.0.0.1:2404`** (loopback only). To accept masters on your LAN:

```bash
# PowerShell
$env:IEC60870_BIND = "0.0.0.0"
cargo run -p iec60870 --example cs104_server
```

**Terminal 1 — server (leave running):**

```bash
cargo run -p iec60870 --example cs104_server
```

**Terminal 2 — client (master):**

```bash
cargo run -p iec60870 --example cs104_client
```

The client connects, sends **STARTDT**, then **general interrogation** (`C_IC_NA_1`, QOI=20), prints spontaneous and interrogated data, and keeps listening for outstation updates (e.g. after `sp on` or `send` on the server).

With the default `cs104_server` map (6 points), a full GI reply is **8 ASDUs**: `C_IC_NA_1` ACT_CON, one monitored ASDU per IOA (10001–10004 plus extras 10005–10006) with COT=20, then `C_IC_NA_1` ACT_TERM. If you only see 3–4, run `cargo build -p iec60870` before the client so the library APCI parser is up to date.

You should see lines like:

```text
STARTDT active
Initial outstation data (6 ASDU(s)):
  <- M_SP_NA_1 CA=1 IOA=10001 COT=3 (spontaneous) — value=true
  ...
  -> C_IC_NA_1 general interrogation (QOI=20)
General interrogation response (8 ASDU(s)):
  <- M_SP_NA_1 CA=1 IOA=10001 COT=20 (interrogated) — value=true
  ...
Listening for outstation updates (Ctrl+C to exit)...
```

In **Terminal 1**, change a point (`sp off`, `me 500`) or type `send` — updates appear on the client as new `<-` lines. Stop either process with `Ctrl+C`.

### Interactive CLI (while server runs)

In the **same terminal** as `cs104_server`, type commands at the `iec60870>` prompt:

| Command | Action |
|--------|--------|
| `help` | List commands |
| `show` | Print all point values |
| `sp on` / `sp off` / `sp toggle` | Single point (IOA 10001) |
| `dp 0` … `dp 3` | Double point (IOA 10002) |
| `me 1200` | Measured normalized value (IOA 10003) |
| `it 500` | Set integral total (IOA 10004) |
| `i 4` | Add 4 to integral total |
| `send` | Push spontaneous updates to all connected masters |

Example: `i 4` increments the integrated total by 4 and sends `M_IT_NA_1` to every active master.

When a master sends commands (general interrogation, single/double command, clock sync, etc.), the server prints lines like:

```text
<<< master APCI: STARTDT act
<<< MASTER COMMAND from 127.0.0.1:...: C_IC_NA_1 CA=1 IOA=0 COT=6 (activation) — QOI=20
```

### Master command handler (extend in your app)

`cs104_server` routes each master command through **`examples/cs104_server/command_handler.rs`**. Implement `MasterCommandHandler` (`iec60870::cs104`) and override one method per command type:

| Trait method | IEC type |
|--------------|----------|
| `on_general_interrogation` | `C_IC_NA_1` |
| `on_counter_interrogation` | `C_CI_NA_1` |
| `on_clock_sync` | `C_CS_NA_1` |
| `on_single_command` | `C_SC_NA_1` |
| `on_double_command` | `C_DC_NA_1` |
| `on_regulating_step_command` | `C_RC_NA_1` |
| `on_setpoint_command` | `C_SE_NA_1` |

Use `classify_master_command(&asdu)` if you prefer a single `match` on `MasterCommand`. Call `default_*` helpers (e.g. `default_clock_sync`) when you want standard ACT_CON replies.

On every activation command the stack sends **ACT_CON immediately** (`send_instant_activation_confirm`), then runs your handler (interrogated data, ACT_TERM, etc.). You should see `ACT_CON (instant)` in the server log before bulk data.

Other server examples use the same pattern (`command_handler.rs` or `DefaultCommandHandler`).

### Add points to the demo map

In `cs104_server` `main.rs`:

```rust
let map = DemoPointMap::default()
    .add_single_point(10_005)
    .add_measured(10_006);
register_demo_points(&mut reg, &map)?;
```

Set initial values for extra IOAs with `OutstationState::with_map_extras(&map)` and `set_extra`. Register the same IOAs in your IEC 104 master.

### Third-party IEC 104 master (client)

`cs104_server` is the **outstation (slave)**. Your test tool must act as **IEC 104 master (client)** and connect to this outstation—not as another server on the same port.

1. Stop any other program listening on port **2404** (including another 104 server simulator).
2. Start this outstation: `cargo run -p iec60870 --example cs104_server`
3. In the master/client tool configuration:
   - **Server IP:** `127.0.0.1` (default bind) or your PC LAN IP if you set `IEC60870_BIND=0.0.0.0`
   - **Port:** `2404`
   - **Connection mode:** Data (not Test-only)
   - **Common address / station:** `1`
   - Add a monitored point: **M_SP_NA_1**, **IOA 10001**
4. Run general interrogation if points stay stale (the stack answers `C_IC_NA_1`).

When the link works, the server terminal prints `CS104 session active: ...`.

If Windows Firewall blocks inbound TCP 2404, allow `cs104_server.exe` or test with `127.0.0.1` only.

**Connection troubleshooting**

1. Rebuild and restart: `cargo run -p iec60870 --example cs104_server` (stop any old `cs104_server` process first).
2. Default listen is **127.0.0.1** — use that as the master “server IP” on the same PC. For remote masters, set `IEC60870_BIND=0.0.0.0` and use your LAN IP.
3. When the master connects you must see **`TCP accepted from …`** in the server terminal.
   - If this never appears: wrong IP/port, firewall, or another program owns port 2404.
   - If it appears but not **`CS104 session active`**: master is not sending IEC 104 STARTDT; check **Data** mode and master (client) role.
4. Optional trace: `set IEC60870_VERBOSE=1` (Windows) then run the server again.
5. Sanity check: with the server running, `cargo run -p iec60870 --example cs104_client` in a second terminal should complete STARTDT, send general interrogation, and print data for IOAs 10001–10006.
6. **APCI framing:** `cs104_client` defaults to **short** STARTDT (`68 04 07 00 00 00`). Some tools show **standard** (`68 04 68 07 00 00 00`) — both are valid; the stack auto-detects on the server and retries the other style on the client if needed. Set `IEC60870_APCI=standard` to force the double-`0x68` form.

### Other CS104 examples

Run the server (or variant) in one terminal, then the matching client in another when noted.

| Example | Command |
|--------|---------|
| Threadless server | `cargo run -p iec60870 --example cs104_server_no_threads` |
| Passive listener (same as quickstart client) | `cs104_client` — receive only |
| Active master demo (GI + clock + CI) | `cs104_client_async`, `tls_client` — sends commands then reads replies |
| Threadless client | `cargo run -p iec60870 --example cs104_client_no_threads` (server on 2404 first) |
| Async-style active master | `cargo run -p iec60870 --example cs104_client_async` (server on 2404 first) |
| Server + file demo ASDU | `cargo run -p iec60870 --example cs104_server_files` |
| Multi-client server | `cargo run -p iec60870 --example multi_client_server` |
| Redundant A/B servers | `cargo run -p iec60870 --example cs104_redundancy_server` (ports 2404 and 2405) |

## CS101 (TCP simulator port 2406)

`cs101_slave` now matches `cs104_server`: **DemoPointMap** (IOAs 10001–10006), **interactive CLI** (`sp`, `dp`, `me`, `it`, `send`), **MasterCommandHandler** in `command_handler.rs`, instant **ACT_CON**, and **Ctrl+C** exit. Listen address: `IEC60870_BIND` (default `127.0.0.1`), port `IEC60870_CS101_PORT` (default `2406`).

**Terminal 1 — slave:**

```bash
cargo run -p iec60870 --example cs101_slave
```

**Terminal 2 — master (balanced):**

```bash
cargo run -p iec60870 --example cs101_master_balanced
```

**Terminal 2 — master (unbalanced):**

```bash
cargo run -p iec60870 --example cs101_master_unbalanced
```

**Slave with file-service demo:**

```bash
cargo run -p iec60870 --example cs101_slave_files
```

(Run a master example in a second terminal after the slave is listening.)

## TLS demo (plain TCP port 19998)

**Terminal 1:**

```bash
cargo run -p iec60870 --example tls_server
```

**Terminal 2:**

```bash
cargo run -p iec60870 --example tls_client
```

## Run any example by name

```bash
cargo run -p iec60870 --example <name>
```

Replace `<name>` with one of:

`cs101_master_balanced`, `cs101_master_unbalanced`, `cs101_slave`, `cs101_slave_files`, `cs104_client`, `cs104_client_async`, `cs104_client_no_threads`, `cs104_redundancy_server`, `cs104_server`, `cs104_server_files`, `cs104_server_no_threads`, `multi_client_server`, `tls_client`, `tls_server`
