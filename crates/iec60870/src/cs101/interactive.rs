//! Interactive CS101 balanced slave — same outstation model as [`crate::cs104::interactive`].

use std::collections::HashMap;
use std::io::{self, Write};
use std::net::{SocketAddr, TcpListener};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub use crate::cs104::interactive::{
    register_demo_points, DemoPoint, DemoPointKind, DemoPointMap, DemoPointValue, OutstationState,
};
use crate::cs104::asdu::COT_SPONTANEOUS;
use crate::cs104::handler::{
    dispatch_master_command, CommandContext, DefaultCommandHandler, MasterCommandHandler,
};
use crate::cs104::interactive::{print_cli_help, send_all_points};
use crate::cs101::balanced_link::Cs101BalancedLink;
use crate::cs101::Cs101Config;
use crate::shutdown::install_ctrl_c_exit;
use crate::LicenseManager;

struct LiveSession {
    conn: Arc<Mutex<Cs101BalancedLink>>,
    ready: Arc<AtomicBool>,
}

/// Active CS101 TCP sessions (thread-safe).
pub struct Cs101SessionHub {
    next_id: AtomicU64,
    sessions: Mutex<HashMap<u64, LiveSession>>,
}

impl Cs101SessionHub {
    pub fn new() -> Self {
        Self {
            next_id: AtomicU64::new(1),
            sessions: Mutex::new(HashMap::new()),
        }
    }

    pub fn register(&self, conn: Cs101BalancedLink) -> (u64, Arc<Mutex<Cs101BalancedLink>>) {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let conn = Arc::new(Mutex::new(conn));
        self.sessions.lock().unwrap().insert(
            id,
            LiveSession {
                conn: conn.clone(),
                ready: Arc::new(AtomicBool::new(false)),
            },
        );
        (id, conn)
    }

    pub fn unregister(&self, id: u64) {
        self.sessions.lock().unwrap().remove(&id);
    }

    pub fn set_ready(&self, id: u64, ready: bool) {
        if let Some(s) = self.sessions.lock().unwrap().get(&id) {
            s.ready.store(ready, Ordering::Release);
        }
    }

    pub fn session_count(&self) -> usize {
        self.sessions.lock().unwrap().len()
    }

    pub fn broadcast<F>(&self, mut send: F) -> usize
    where
        F: FnMut(&mut Cs101BalancedLink) -> io::Result<()>,
    {
        let sessions = self.sessions.lock().unwrap();
        let mut ok = 0usize;
        for live in sessions.values() {
            if !live.ready.load(Ordering::Acquire) {
                continue;
            }
            if let Ok(mut conn) = live.conn.lock() {
                if send(&mut conn).is_ok() {
                    ok += 1;
                }
            }
        }
        ok
    }
}

pub fn broadcast_spontaneous(
    hub: &Cs101SessionHub,
    license: &Arc<LicenseManager>,
    state: &OutstationState,
    map: &DemoPointMap,
) -> usize {
    let state = state.clone();
    let map = map.clone();
    hub.broadcast(move |conn| {
        send_all_points(conn, license.as_ref(), &state, &map, COT_SPONTANEOUS).map(|_| ())
    })
}

fn handle_cs101_session<H: MasterCommandHandler>(
    conn: Arc<Mutex<Cs101BalancedLink>>,
    peer: SocketAddr,
    session_id: u64,
    hub: Arc<Cs101SessionHub>,
    state: Arc<Mutex<OutstationState>>,
    license: Arc<LicenseManager>,
    map: Arc<DemoPointMap>,
    handler: &H,
) -> io::Result<()> {
    let _ = conn.lock().unwrap().set_read_timeout(Some(Duration::from_millis(500)));

    let mut samples_sent = false;
    let mut announced = false;

    loop {
        let poll = {
            let mut guard = conn.lock().unwrap();
            guard.poll_once()
        };
        match poll {
            Ok(Some(asdu)) => {
                if !announced {
                    println!("CS101 session active: {peer} (balanced link)");
                    hub.set_ready(session_id, true);
                    announced = true;
                    let _ = conn
                        .lock()
                        .unwrap()
                        .set_read_timeout(Some(Duration::from_secs(120)));
                }
                asdu.log_from_master(peer);
                if asdu.is_control_command() {
                    let snap = state.lock().unwrap().clone();
                    let mut guard = conn.lock().unwrap();
                    let mut ctx =
                        CommandContext::new(&mut *guard, &license, &snap, map.as_ref(), &asdu);
                    dispatch_master_command(handler, &mut ctx)?;
                }
            }
            Ok(None) => {
                let active = conn.lock().unwrap().active;
                if active && !announced {
                    println!("CS101 session active: {peer} (balanced link)");
                    hub.set_ready(session_id, true);
                    announced = true;
                }
                if active && !samples_sent {
                    let snap = state.lock().unwrap().clone();
                    let mut guard = conn.lock().unwrap();
                    send_all_points(&mut *guard, &license, &snap, map.as_ref(), COT_SPONTANEOUS)?;
                    samples_sent = true;
                    println!("initial sample data sent to {peer}");
                }
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock || e.kind() == io::ErrorKind::TimedOut => {
                let active = conn.lock().unwrap().active;
                if active && !samples_sent {
                    let snap = state.lock().unwrap().clone();
                    let mut guard = conn.lock().unwrap();
                    send_all_points(&mut *guard, &license, &snap, map.as_ref(), COT_SPONTANEOUS)?;
                    samples_sent = true;
                }
                continue;
            }
            Err(e) => return Err(e),
        }
    }
}

fn push_spontaneous(
    state: &Arc<Mutex<OutstationState>>,
    hub: &Arc<Cs101SessionHub>,
    license: &Arc<LicenseManager>,
    map: &Arc<DemoPointMap>,
    note: &str,
) {
    let snap = state.lock().unwrap().clone();
    let n = broadcast_spontaneous(hub, license, &snap, map.as_ref());
    println!("{note} — sent to {n} active master(s)");
}

/// Blocking stdin loop for CS101 interactive demo.
pub fn run_cs101_cli_loop(
    state: Arc<Mutex<OutstationState>>,
    hub: Arc<Cs101SessionHub>,
    license: Arc<LicenseManager>,
    map: Arc<DemoPointMap>,
) {
    print_cli_help(map.as_ref());
    let stdin = io::stdin();
    loop {
        print!("iec60870> ");
        let _ = io::stdout().flush();
        let mut line = String::new();
        if stdin.read_line(&mut line).is_err() {
            break;
        }
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let cmd = parts.next().unwrap_or("").to_ascii_lowercase();
        match cmd.as_str() {
            "help" | "h" | "?" => print_cli_help(map.as_ref()),
            "show" | "s" => state.lock().unwrap().show(map.as_ref()),
            "sp" => match parts.next() {
                Some("on" | "1") => {
                    state.lock().unwrap().single_point = true;
                    push_spontaneous(&state, &hub, &license, &map, "single point ON");
                }
                Some("off" | "0") => {
                    state.lock().unwrap().single_point = false;
                    push_spontaneous(&state, &hub, &license, &map, "single point OFF");
                }
                Some("toggle") => {
                    let mut g = state.lock().unwrap();
                    g.single_point = !g.single_point;
                    push_spontaneous(&state, &hub, &license, &map, "single point toggled");
                }
                _ => println!("usage: sp on|off|toggle|0|1"),
            },
            "dp" => {
                if let Some(v) = parts.next().and_then(|s| s.parse::<u8>().ok()) {
                    if v > 3 {
                        println!("DPI must be 0..3");
                        continue;
                    }
                    state.lock().unwrap().double_point = v;
                    push_spontaneous(&state, &hub, &license, &map, "double point updated");
                } else {
                    println!("usage: dp 0|1|2|3");
                }
            }
            "me" => {
                if let Some(v) = parts.next().and_then(|s| s.parse::<i16>().ok()) {
                    state.lock().unwrap().measured_normalized = v;
                    push_spontaneous(&state, &hub, &license, &map, "measured value updated");
                } else {
                    println!("usage: me <int16>");
                }
            }
            "it" => {
                if let Some(v) = parts.next().and_then(|s| s.parse::<i32>().ok()) {
                    state.lock().unwrap().integrated_total = v;
                    push_spontaneous(&state, &hub, &license, &map, "integral total set");
                } else {
                    println!("usage: it <value>");
                }
            }
            "i" => {
                if let Some(v) = parts.next().and_then(|s| s.parse::<i32>().ok()) {
                    let mut g = state.lock().unwrap();
                    g.integrated_total = g.integrated_total.saturating_add(v);
                    let total = g.integrated_total;
                    drop(g);
                    push_spontaneous(
                        &state,
                        &hub,
                        &license,
                        &map,
                        &format!("integral total +{v} => {total}"),
                    );
                } else {
                    println!("usage: i <delta>   (example: i 4)");
                }
            }
            "send" => {
                let n = broadcast_spontaneous(&hub, &license, &state.lock().unwrap(), map.as_ref());
                println!(
                    "spontaneous broadcast to {n} session(s) ({} connected)",
                    hub.session_count()
                );
            }
            "quit" | "q" | "exit" => {
                println!("exit requested — stop the slave with Ctrl+C in this terminal");
                break;
            }
            _ => println!("unknown command '{cmd}' — type help"),
        }
    }
}

/// Print CS101 outstation banner (aligned with [`crate::cs104::interactive::print_cs104_outstation_banner`]).
pub fn print_cs101_outstation_banner(
    example_name: &str,
    config: &Cs101Config,
    reg_len: usize,
    map: &DemoPointMap,
    tagline: Option<&str>,
) {
    use crate::cs104::Role;
    println!(
        "{example_name}: role={:?}, points={reg_len}, listen={}:{} (sim TCP)",
        Role::Server,
        config.bind_address,
        config.sim_port
    );
    if let Some(t) = tagline {
        println!("{t}");
    }
    println!("Balanced slave. Connect a CS101 master to this host (TCP simulates serial).");
    println!(
        "  Listen: {}:{} (IEC60870_BIND=0.0.0.0 for LAN)",
        config.bind_address,
        config.sim_port
    );
    println!("  Serial hint: {}", config.port_hint);
    println!("  Common address: {}", map.common_address);
    println!(
        "  Points: {} registered (primary SP {} | DP {} | ME {} | IT {})",
        map.point_count(),
        map.sp_ioa,
        map.dp_ioa,
        map.me_ioa,
        map.it_ioa
    );
    for p in map.extra_points() {
        println!("    extra {:?} IOA {}", p.kind, p.ioa);
    }
    println!("Press Ctrl+C to stop.");
    println!("Set IEC60870_VERBOSE=1 for frame trace on stderr.");
}

/// Run CS101 balanced slave with interactive CLI (blocks on accept loop).
pub fn run_interactive_balanced_slave(
    config: &Cs101Config,
    license: Arc<LicenseManager>,
    map: DemoPointMap,
) -> io::Result<()> {
    let initial = OutstationState::with_map_extras(&map);
    run_interactive_balanced_slave_with_handler(config, license, map, DefaultCommandHandler, initial)
}

/// Like [`run_interactive_balanced_slave`] with your [`MasterCommandHandler`].
pub fn run_interactive_balanced_slave_with_handler<H: MasterCommandHandler + 'static>(
    config: &Cs101Config,
    license: Arc<LicenseManager>,
    map: DemoPointMap,
    handler: H,
    initial_state: OutstationState,
) -> io::Result<()> {
    install_ctrl_c_exit();
    let state = Arc::new(Mutex::new(initial_state));
    let hub = Arc::new(Cs101SessionHub::new());
    let handler = Arc::new(handler);
    let map = Arc::new(map);

    let state_cli = state.clone();
    let hub_cli = hub.clone();
    let license_cli = license.clone();
    let map_cli = Arc::clone(&map);
    std::thread::spawn(move || run_cs101_cli_loop(state_cli, hub_cli, license_cli, map_cli));

    let addr = format!("{}:{}", config.bind_address, config.sim_port);
    let listener = TcpListener::bind(&addr)?;
    println!(
        "CS101 balanced slave on {addr} (Ctrl+C to exit, serial hint: {})",
        config.port_hint
    );

    for stream in listener.incoming() {
        let stream = stream?;
        let peer = stream.peer_addr()?;
        println!("TCP accepted from {peer}");
        let handler = Arc::clone(&handler);
        let hub = Arc::clone(&hub);
        let state = state.clone();
        let license = license.clone();
        let map = Arc::clone(&map);
        std::thread::spawn(move || {
            let conn = Cs101BalancedLink::new(stream);
            let (id, conn) = hub.register(conn);
            let result = handle_cs101_session(
                conn,
                peer,
                id,
                hub.clone(),
                state,
                license,
                map,
                handler.as_ref(),
            );
            hub.unregister(id);
            match result {
                Ok(()) => println!("session {peer} closed"),
                Err(e) => eprintln!("session {peer} error: {e}"),
            }
        });
    }
    Ok(())
}
