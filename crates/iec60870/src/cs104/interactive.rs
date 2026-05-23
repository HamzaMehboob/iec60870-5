//! Interactive outstation: shared process data + CLI-driven spontaneous updates.

use std::collections::HashMap;
use std::io::{self, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::cs104::asdu::{
    encode_m_dp_na_1, encode_m_it_na_1, encode_m_me_na_1, encode_m_sp_na_1, COT_SPONTANEOUS,
};
use crate::cs104::handler::{
    dispatch_master_command, CommandContext, DefaultCommandHandler, MasterCommandHandler,
};
use crate::asdu_transport::AsduSender;
use crate::cs104::connection::Cs104Connection;
use crate::cs104::server::{is_probe_disconnect, SessionOutcome};
use crate::cs104::Cs104Config;
use crate::cs104::Cs104Server;
use crate::shutdown::install_ctrl_c_exit;
use crate::LicenseManager;
use crate::registry::IoAddress;

/// Monitored point type for the interactive demo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DemoPointKind {
    SinglePoint,
    DoublePoint,
    MeasuredNormalized,
    IntegratedTotal,
}

/// One IOA + type entry in [`DemoPointMap`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DemoPoint {
    pub kind: DemoPointKind,
    pub ioa: u32,
}

/// Live value for an extra (non-primary) demo point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DemoPointValue {
    SinglePoint(bool),
    DoublePoint(u8),
    MeasuredNormalized(i16),
    IntegratedTotal(i32),
}

/// IOA layout for the interactive demo (common address + primary + optional extra points).
#[derive(Debug, Clone)]
pub struct DemoPointMap {
    pub common_address: u16,
    /// Primary points — CLI shortcuts `sp` / `dp` / `me` / `it` use these IOAs.
    pub sp_ioa: u32,
    pub dp_ioa: u32,
    pub me_ioa: u32,
    pub it_ioa: u32,
    extra: Vec<DemoPoint>,
}

impl Default for DemoPointMap {
    fn default() -> Self {
        Self::new(1)
    }
}

impl DemoPointMap {
    /// Default primary IOAs 10001–10004 on the given common address.
    pub fn new(common_address: u16) -> Self {
        Self {
            common_address,
            sp_ioa: 10_001,
            dp_ioa: 10_002,
            me_ioa: 10_003,
            it_ioa: 10_004,
            extra: Vec::new(),
        }
    }

    pub fn with_common_address(mut self, common_address: u16) -> Self {
        self.common_address = common_address;
        self
    }

    pub fn set_sp_ioa(mut self, ioa: u32) -> Self {
        self.sp_ioa = ioa;
        self
    }

    pub fn set_dp_ioa(mut self, ioa: u32) -> Self {
        self.dp_ioa = ioa;
        self
    }

    pub fn set_me_ioa(mut self, ioa: u32) -> Self {
        self.me_ioa = ioa;
        self
    }

    pub fn set_it_ioa(mut self, ioa: u32) -> Self {
        self.it_ioa = ioa;
        self
    }

    /// Add another point (skipped if this IOA is already in the map).
    pub fn add_point(mut self, kind: DemoPointKind, ioa: u32) -> Self {
        if self.contains_ioa(ioa) {
            return self;
        }
        self.extra.push(DemoPoint { kind, ioa });
        self
    }

    pub fn add_single_point(self, ioa: u32) -> Self {
        self.add_point(DemoPointKind::SinglePoint, ioa)
    }

    pub fn add_double_point(self, ioa: u32) -> Self {
        self.add_point(DemoPointKind::DoublePoint, ioa)
    }

    pub fn add_measured(self, ioa: u32) -> Self {
        self.add_point(DemoPointKind::MeasuredNormalized, ioa)
    }

    pub fn add_integrated_total(self, ioa: u32) -> Self {
        self.add_point(DemoPointKind::IntegratedTotal, ioa)
    }

    pub fn contains_ioa(&self, ioa: u32) -> bool {
        ioa == self.sp_ioa
            || ioa == self.dp_ioa
            || ioa == self.me_ioa
            || ioa == self.it_ioa
            || self.extra.iter().any(|p| p.ioa == ioa)
    }

    pub fn extra_points(&self) -> &[DemoPoint] {
        &self.extra
    }

    /// Primary four points plus any [`add_point`] entries (no duplicate IOAs).
    pub fn all_points(&self) -> Vec<DemoPoint> {
        let mut out = vec![
            DemoPoint {
                kind: DemoPointKind::SinglePoint,
                ioa: self.sp_ioa,
            },
            DemoPoint {
                kind: DemoPointKind::DoublePoint,
                ioa: self.dp_ioa,
            },
            DemoPoint {
                kind: DemoPointKind::MeasuredNormalized,
                ioa: self.me_ioa,
            },
            DemoPoint {
                kind: DemoPointKind::IntegratedTotal,
                ioa: self.it_ioa,
            },
        ];
        for p in &self.extra {
            if !out.iter().any(|x| x.ioa == p.ioa) {
                out.push(*p);
            }
        }
        out
    }

    pub fn point_count(&self) -> usize {
        self.all_points().len()
    }
}

/// Live values for the demo outstation.
#[derive(Debug, Clone)]
pub struct OutstationState {
    pub single_point: bool,
    /// DPI 0=off 1=on 2=indeterminate 3=invalid
    pub double_point: u8,
    pub measured_normalized: i16,
    pub integrated_total: i32,
    /// Values for IOAs added with [`DemoPointMap::add_point`] (not the primary four).
    pub extra: HashMap<u32, DemoPointValue>,
}

impl Default for OutstationState {
    fn default() -> Self {
        Self {
            single_point: true,
            double_point: 1,
            measured_normalized: 0,
            integrated_total: 0,
            extra: HashMap::new(),
        }
    }
}

impl OutstationState {
    /// Default primary values plus zero/empty defaults for [`DemoPointMap::extra_points`].
    pub fn with_map_extras(map: &DemoPointMap) -> Self {
        let mut s = Self::default();
        for p in map.extra_points() {
            s.extra
                .insert(p.ioa, DemoPointValue::default_for(p.kind));
        }
        s
    }

    pub fn set_extra(&mut self, ioa: u32, value: DemoPointValue) {
        self.extra.insert(ioa, value);
    }

    pub fn extra_value(&self, ioa: u32) -> Option<DemoPointValue> {
        self.extra.get(&ioa).copied()
    }

    /// Resolve the current value for any point in the map (primary or extra).
    pub fn value_for(&self, map: &DemoPointMap, point: DemoPoint) -> DemoPointValue {
        match point.kind {
            DemoPointKind::SinglePoint if point.ioa == map.sp_ioa => {
                DemoPointValue::SinglePoint(self.single_point)
            }
            DemoPointKind::DoublePoint if point.ioa == map.dp_ioa => {
                DemoPointValue::DoublePoint(self.double_point)
            }
            DemoPointKind::MeasuredNormalized if point.ioa == map.me_ioa => {
                DemoPointValue::MeasuredNormalized(self.measured_normalized)
            }
            DemoPointKind::IntegratedTotal if point.ioa == map.it_ioa => {
                DemoPointValue::IntegratedTotal(self.integrated_total)
            }
            kind => self
                .extra
                .get(&point.ioa)
                .copied()
                .unwrap_or_else(|| DemoPointValue::default_for(kind)),
        }
    }

    pub fn show(&self, map: &DemoPointMap) {
        println!("--- outstation state (CA={}) ---", map.common_address);
        for point in map.all_points() {
            let label = match point.kind {
                DemoPointKind::SinglePoint => "M_SP_NA_1",
                DemoPointKind::DoublePoint => "M_DP_NA_1",
                DemoPointKind::MeasuredNormalized => "M_ME_NA_1",
                DemoPointKind::IntegratedTotal => "M_IT_NA_1",
            };
            println!("  {label}  IOA {} = {}", point.ioa, self.value_for(map, point));
        }
        println!("--------------------------------");
    }
}

impl DemoPointValue {
    pub fn default_for(kind: DemoPointKind) -> Self {
        match kind {
            DemoPointKind::SinglePoint => Self::SinglePoint(false),
            DemoPointKind::DoublePoint => Self::DoublePoint(0),
            DemoPointKind::MeasuredNormalized => Self::MeasuredNormalized(0),
            DemoPointKind::IntegratedTotal => Self::IntegratedTotal(0),
        }
    }
}

impl std::fmt::Display for DemoPointValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SinglePoint(v) => write!(f, "{v}"),
            Self::DoublePoint(v) => write!(f, "{v}"),
            Self::MeasuredNormalized(v) => write!(f, "{v}"),
            Self::IntegratedTotal(v) => write!(f, "{v}"),
        }
    }
}

struct LiveSession {
    conn: Arc<Mutex<Cs104Connection<TcpStream>>>,
    ready: Arc<AtomicBool>,
}

/// Active TCP sessions (thread-safe).
pub struct SessionHub {
    next_id: AtomicU64,
    sessions: Mutex<HashMap<u64, LiveSession>>,
}

impl SessionHub {
    pub fn new() -> Self {
        Self {
            next_id: AtomicU64::new(1),
            sessions: Mutex::new(HashMap::new()),
        }
    }

    pub fn register(
        &self,
        conn: Cs104Connection<TcpStream>,
    ) -> (u64, Arc<Mutex<Cs104Connection<TcpStream>>>) {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let conn = Arc::new(Mutex::new(conn));
        let live = LiveSession {
            conn: conn.clone(),
            ready: Arc::new(AtomicBool::new(false)),
        };
        self.sessions.lock().unwrap().insert(id, live);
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

    /// Run `send` on every session that completed STARTDT (legacy; prefer [`broadcast_all_points`]).
    pub fn broadcast<F>(&self, mut send: F) -> usize
    where
        F: FnMut(&mut Cs104Connection<TcpStream>) -> io::Result<()>,
    {
        let ready: Vec<Arc<Mutex<Cs104Connection<TcpStream>>>> = {
            let sessions = self.sessions.lock().unwrap();
            sessions
                .values()
                .filter(|live| live.ready.load(Ordering::Acquire))
                .map(|live| live.conn.clone())
                .collect()
        };
        let mut ok = 0usize;
        for conn in ready {
            if with_conn_try_lock(&conn, &mut send) {
                ok += 1;
            }
        }
        ok
    }
}

/// Avoid holding the session mutex across many `send_asdu` calls (blocks `poll_once` / STARTDT).
const CONN_LOCK_RETRIES: u32 = 200;

fn with_conn_try_lock<F>(conn: &Arc<Mutex<Cs104Connection<TcpStream>>>, f: &mut F) -> bool
where
    F: FnMut(&mut Cs104Connection<TcpStream>) -> io::Result<()>,
{
    for _ in 0..CONN_LOCK_RETRIES {
        match conn.try_lock() {
            Ok(mut guard) => return f(&mut guard).is_ok(),
            Err(_) => std::thread::sleep(Duration::from_millis(1)),
        }
    }
    false
}

fn send_all_points_try_lock(
    conn: &Arc<Mutex<Cs104Connection<TcpStream>>>,
    license: &LicenseManager,
    state: &OutstationState,
    map: &DemoPointMap,
    cot: u16,
) -> io::Result<()> {
    let ca = map.common_address;
    for point in map.all_points() {
        let value = state.value_for(map, point);
        let mut sent = false;
        for _ in 0..CONN_LOCK_RETRIES {
            match conn.try_lock() {
                Ok(mut guard) => {
                    if send_one_point(&mut *guard, license, ca, point, value, cot)? {
                        sent = true;
                    }
                    break;
                }
                Err(_) => std::thread::sleep(Duration::from_millis(1)),
            }
        }
        if !sent {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "session busy (could not send spontaneous update)",
            ));
        }
    }
    Ok(())
}

fn send_one_point<S: AsduSender + ?Sized>(
    conn: &mut S,
    license: &LicenseManager,
    ca: u16,
    point: DemoPoint,
    value: DemoPointValue,
    cot: u16,
) -> io::Result<bool> {
    match (point.kind, value) {
        (DemoPointKind::SinglePoint, DemoPointValue::SinglePoint(v))
            if license.check_asdu_type(crate::asdu::M_SP_NA_1).is_ok() =>
        {
            conn.send_asdu(&encode_m_sp_na_1(ca, point.ioa, v, cot))?;
            println!("  -> M_SP_NA_1 IOA={} = {v}", point.ioa);
            Ok(true)
        }
        (DemoPointKind::DoublePoint, DemoPointValue::DoublePoint(v))
            if license.check_asdu_type(crate::asdu::M_DP_NA_1).is_ok() =>
        {
            conn.send_asdu(&encode_m_dp_na_1(ca, point.ioa, v, cot))?;
            println!("  -> M_DP_NA_1 IOA={} = {v}", point.ioa);
            Ok(true)
        }
        (DemoPointKind::MeasuredNormalized, DemoPointValue::MeasuredNormalized(v))
            if license.check_asdu_type(crate::asdu::M_ME_NA_1).is_ok() =>
        {
            conn.send_asdu(&encode_m_me_na_1(ca, point.ioa, v, 0, cot))?;
            println!("  -> M_ME_NA_1 IOA={} = {v}", point.ioa);
            Ok(true)
        }
        (DemoPointKind::IntegratedTotal, DemoPointValue::IntegratedTotal(v))
            if license.check_asdu_type(crate::asdu::M_IT_NA_1).is_ok() =>
        {
            conn.send_asdu(&encode_m_it_na_1(ca, point.ioa, v, 0, cot))?;
            println!("  -> M_IT_NA_1 IOA={} = {v}", point.ioa);
            Ok(true)
        }
        (kind, _) => {
            eprintln!(
                "  (skipped IOA={} {:?}: license or value mismatch)",
                point.ioa, kind
            );
            Ok(false)
        }
    }
}

/// Send one ASDU per registered point. Returns how many were sent.
pub fn send_all_points<S: AsduSender + ?Sized>(
    conn: &mut S,
    license: &LicenseManager,
    state: &OutstationState,
    map: &DemoPointMap,
    cot: u16,
) -> io::Result<usize> {
    let ca = map.common_address;
    let mut sent = 0usize;
    for point in map.all_points() {
        let value = state.value_for(map, point);
        if send_one_point(conn, license, ca, point, value, cot)? {
            sent += 1;
        }
    }
    Ok(sent)
}

pub fn broadcast_spontaneous(
    hub: &SessionHub,
    license: &Arc<LicenseManager>,
    state: &OutstationState,
    map: &DemoPointMap,
) -> usize {
    let ready: Vec<Arc<Mutex<Cs104Connection<TcpStream>>>> = {
        let sessions = hub.sessions.lock().unwrap();
        sessions
            .values()
            .filter(|live| live.ready.load(Ordering::Acquire))
            .map(|live| live.conn.clone())
            .collect()
    };
    let mut ok = 0usize;
    for conn in ready {
        if send_all_points_try_lock(&conn, license, state, map, COT_SPONTANEOUS).is_ok() {
            ok += 1;
        }
    }
    ok
}

/// Handle one master TCP session with shared live data.
pub fn handle_interactive_session<H: MasterCommandHandler>(
    conn: Arc<Mutex<Cs104Connection<TcpStream>>>,
    peer: std::net::SocketAddr,
    session_id: u64,
    hub: Arc<SessionHub>,
    state: Arc<Mutex<OutstationState>>,
    license: Arc<LicenseManager>,
    map: Arc<DemoPointMap>,
    handler: &H,
) -> io::Result<SessionOutcome> {
    let _ = conn.lock().unwrap().stream_mut().set_read_timeout(None);

    let mut samples_sent = false;
    let mut announced = false;

    loop {
        let poll = {
            let mut guard = conn.lock().unwrap();
            let r = guard.poll_once();
            let _ = guard.flush_s_ack();
            r
        };
        match poll {
            Ok(Some(asdu)) => {
                if !announced {
                    let style = conn.lock().unwrap().frame_style();
                    println!("CS104 session active: {peer} (APCI {style:?})");
                    hub.set_ready(session_id, true);
                    announced = true;
                    let _ = conn
                        .lock()
                        .unwrap()
                        .stream_mut()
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
                let started = conn.lock().unwrap().is_started();
                if started && !announced {
                    let style = conn.lock().unwrap().frame_style();
                    println!("CS104 session active: {peer} (APCI {style:?})");
                    hub.set_ready(session_id, true);
                    announced = true;
                    let _ = conn
                        .lock()
                        .unwrap()
                        .stream_mut()
                        .set_read_timeout(Some(Duration::from_secs(120)));
                }
                if started && !samples_sent {
                    let snap = state.lock().unwrap().clone();
                    send_all_points_try_lock(
                        &conn,
                        &license,
                        &snap,
                        map.as_ref(),
                        COT_SPONTANEOUS,
                    )?;
                    samples_sent = true;
                    println!("initial sample data sent to {peer}");
                }
            }
            Err(e)
                if e.kind() == io::ErrorKind::WouldBlock || e.kind() == io::ErrorKind::TimedOut =>
            {
                let started = conn.lock().unwrap().is_started();
                if started && !samples_sent {
                    let snap = state.lock().unwrap().clone();
                    send_all_points_try_lock(
                        &conn,
                        &license,
                        &snap,
                        map.as_ref(),
                        COT_SPONTANEOUS,
                    )?;
                    samples_sent = true;
                }
                continue;
            }
            Err(e) if e.kind() == io::ErrorKind::InvalidData
                && !conn.lock().unwrap().is_started() =>
            {
                continue;
            }
            Err(e) => {
                let started = conn.lock().unwrap().is_started();
                if is_probe_disconnect(&e, started) {
                    hub.set_ready(session_id, false);
                    return Ok(if started {
                        SessionOutcome::Established
                    } else {
                        SessionOutcome::Rejected
                    });
                }
                return Err(e);
            }
        }
    }
}

pub fn print_cli_help(map: &DemoPointMap) {
    println!();
    println!("Interactive commands (type at this terminal while server runs):");
    println!("  help, h, ?              show this help");
    println!("  show                    print current values");
    println!("  sp on|off|toggle|0|1    single point M_SP_NA_1  IOA {}", map.sp_ioa);
    println!("  dp 0|1|2|3              double point M_DP_NA_1  IOA {}", map.dp_ioa);
    println!("  me <value>              measured M_ME_NA_1    IOA {} (int16)", map.me_ioa);
    println!("  it <value>              set integral total    IOA {}", map.it_ioa);
    println!("  i <delta>               add to integral total (e.g. i 4  => +4)");
    println!("  send                    push spontaneous updates to all masters");
    println!("  quit, q                 exit");
    println!();
}

/// Blocking stdin loop; run on a background thread.
pub fn run_cli_loop(
    state: Arc<Mutex<OutstationState>>,
    hub: Arc<SessionHub>,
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
            },
            "send" => {
                let n = broadcast_spontaneous(&hub, &license, &state.lock().unwrap(), map.as_ref());
                println!(
                    "spontaneous broadcast to {n} session(s) ({} connected)",
                    hub.session_count()
                );
            }
            "quit" | "q" | "exit" => {
                println!("exit requested — stop the server with Ctrl+C in this terminal");
                break;
            }
            _ => println!("unknown command '{cmd}' — type help"),
        }
    }
}

fn push_spontaneous(
    state: &Arc<Mutex<OutstationState>>,
    hub: &Arc<SessionHub>,
    license: &Arc<LicenseManager>,
    map: &Arc<DemoPointMap>,
    note: &str,
) {
    let snap = state.lock().unwrap().clone();
    let n = broadcast_spontaneous(hub, license, &snap, map.as_ref());
    println!("{note} — sent to {n} active master(s)");
}

/// Run threaded CS104 server plus interactive CLI (blocks on server accept loop).
pub fn run_interactive_server(
    config: Cs104Config,
    license: Arc<LicenseManager>,
    map: DemoPointMap,
) -> io::Result<()> {
    let initial = OutstationState::with_map_extras(&map);
    run_interactive_server_with_handler(config, license, map, DefaultCommandHandler, initial)
}

/// Like [`run_interactive_server`] but uses your [`MasterCommandHandler`].
pub fn run_interactive_server_with_handler<H: MasterCommandHandler + 'static>(
    config: Cs104Config,
    license: Arc<LicenseManager>,
    map: DemoPointMap,
    handler: H,
    initial_state: OutstationState,
) -> io::Result<()> {
    install_ctrl_c_exit();
    let state = Arc::new(Mutex::new(initial_state));
    let hub = Arc::new(SessionHub::new());
    let handler = Arc::new(handler);
    let map = Arc::new(map);

    let state_cli = state.clone();
    let hub_cli = hub.clone();
    let license_cli = license.clone();
    let map_cli = Arc::clone(&map);
    std::thread::spawn(move || run_cli_loop(state_cli, hub_cli, license_cli, map_cli));

    let server = Cs104Server::new(config);
    server.run(move |conn, peer| {
        let handler = Arc::clone(&handler);
        let map = Arc::clone(&map);
        let (id, conn) = hub.register(conn);
        let outcome = handle_interactive_session(
            conn,
            peer,
            id,
            hub.clone(),
            state.clone(),
            license.clone(),
            map,
            handler.as_ref(),
        );
        hub.unregister(id);
        outcome
    })
}

/// Standard demo map for examples (IOAs 10001–10004 + 10005 SP + 10006 ME).
pub fn standard_demo_map() -> DemoPointMap {
    DemoPointMap::default()
        .add_single_point(10_005)
        .add_measured(10_006)
}

/// Initial [`OutstationState`] for [`standard_demo_map`].
pub fn standard_demo_initial_state(map: &DemoPointMap) -> OutstationState {
    let mut initial = OutstationState::with_map_extras(map);
    initial.set_extra(10_005, DemoPointValue::SinglePoint(true));
    initial.set_extra(10_006, DemoPointValue::MeasuredNormalized(1_200));
    initial
}

/// Shared process data + session hub for one or more CS104 listeners (e.g. redundancy).
#[derive(Clone)]
pub struct InteractiveCs104Shared {
    pub state: Arc<Mutex<OutstationState>>,
    pub hub: Arc<SessionHub>,
    pub map: Arc<DemoPointMap>,
    pub license: Arc<LicenseManager>,
}

impl InteractiveCs104Shared {
    /// Spawn CLI thread and return shared state (call before `run_cs104_listener`).
    pub fn start(
        license: Arc<LicenseManager>,
        map: DemoPointMap,
        initial: OutstationState,
    ) -> Self {
        install_ctrl_c_exit();
        let shared = Self {
            state: Arc::new(Mutex::new(initial)),
            hub: Arc::new(SessionHub::new()),
            map: Arc::new(map),
            license,
        };
        let state_cli = shared.state.clone();
        let hub_cli = shared.hub.clone();
        let license_cli = shared.license.clone();
        let map_cli = Arc::clone(&shared.map);
        std::thread::spawn(move || run_cli_loop(state_cli, hub_cli, license_cli, map_cli));
        shared
    }

    /// Blocking accept loop; use one [`InteractiveCs104Shared`] per TCP bind address.
    pub fn run_cs104_listener<H: MasterCommandHandler + 'static>(
        &self,
        config: Cs104Config,
        handler: Arc<H>,
    ) -> io::Result<()> {
        let server = Cs104Server::new(config);
        let state = self.state.clone();
        let hub = self.hub.clone();
        let license = self.license.clone();
        let map = Arc::clone(&self.map);
        server.run(move |conn, peer| {
            let handler = Arc::clone(&handler);
            let map = Arc::clone(&map);
            let (id, conn) = hub.register(conn);
            let outcome = handle_interactive_session(
                conn,
                peer,
                id,
                hub.clone(),
                state.clone(),
                license.clone(),
                map,
                handler.as_ref(),
            );
            hub.unregister(id);
            outcome
        })
    }
}

/// Print the standard outstation startup lines (matches `cs104_server` example).
pub fn print_cs104_outstation_banner(
    example_name: &str,
    config: &Cs104Config,
    reg_len: usize,
    map: &DemoPointMap,
    tagline: Option<&str>,
) {
    use crate::cs104::Role;
    println!(
        "{example_name}: role={:?}, points={reg_len}, listen={}:{}",
        Role::Server,
        config.bind_address,
        config.port
    );
    if let Some(t) = tagline {
        println!("{t}");
    }
    println!("Outstation (slave). Connect an IEC 60870-5-104 master (client) to this host.");
    println!(
        "  Listen: {}:{} (IEC60870_BIND=0.0.0.0 for LAN)",
        config.bind_address,
        config.port
    );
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
    println!("Set IEC60870_VERBOSE=1 for APCI trace on stderr.");
}

/// Register every IOA in the map with the information registry.
pub fn register_demo_points(
    reg: &mut crate::registry::InformationRegistry,
    map: &DemoPointMap,
) -> Result<(), crate::LicenseError> {
    let ca = map.common_address;
    for point in map.all_points() {
        reg.register(IoAddress {
            common_address: ca,
            ioa: point.ioa,
        })?;
    }
    Ok(())
}
