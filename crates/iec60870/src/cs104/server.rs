//! Blocking CS104 TCP server (outstation / slave).

use std::io;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use crate::cs104::asdu::{self, COT_SPONTANEOUS};
use crate::cs104::handler::{
    dispatch_master_command, CommandContext, DefaultCommandHandler, MasterCommandHandler,
};
use crate::cs104::interactive::{DemoPointMap, OutstationState};
use crate::cs104::connection::Cs104Connection;
use crate::cs104::Cs104Config;
use crate::registry::{InformationRegistry, IoAddress};
use crate::shutdown::install_ctrl_c_exit;
use crate::LicenseManager;

/// Whether the peer completed a valid CS104 handshake.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionOutcome {
    /// STARTDT received and session was active.
    Established,
    /// TCP accepted but peer never spoke valid 104 (scanner, wrong protocol).
    Rejected,
}

fn log_session_end(peer: SocketAddr, outcome: Result<SessionOutcome, io::Error>) {
    match outcome {
        Ok(SessionOutcome::Rejected) => {}
        Ok(SessionOutcome::Established) => println!("session {peer} closed"),
        Err(e) => eprintln!("session {peer} error: {e}"),
    }
}

/// Blocking TCP listener for IEC 60870-5-104.
pub struct Cs104Server {
    config: Cs104Config,
}

impl Cs104Server {
    pub fn new(config: Cs104Config) -> Self {
        Self { config }
    }

    pub fn bind(&self) -> io::Result<TcpListener> {
        let addr = format!("{}:{}", self.config.bind_address, self.config.port);
        TcpListener::bind(&addr)
    }

    pub fn local_addr(&self, listener: &TcpListener) -> io::Result<SocketAddr> {
        listener.local_addr()
    }

    /// Accept connections; each TCP session runs on its own thread so probes cannot block real masters.
    pub fn run<F>(&self, handler: F) -> io::Result<()>
    where
        F: Fn(Cs104Connection<TcpStream>, SocketAddr) -> io::Result<SessionOutcome>
            + Send
            + Sync
            + 'static,
    {
        self.run_threaded(handler)
    }

    /// Accept each connection on its own thread (multi-master / multi-client demos).
    pub fn run_threaded<F>(&self, handler: F) -> io::Result<()>
    where
        F: Fn(Cs104Connection<TcpStream>, SocketAddr) -> io::Result<SessionOutcome>
            + Send
            + Sync
            + 'static,
    {
        install_ctrl_c_exit();
        let listener = self.bind()?;
        println!(
            "CS104 server listening on {} (one thread per TCP session, Ctrl+C to exit)",
            listener.local_addr()?
        );
        let handler = Arc::new(handler);
        for stream in listener.incoming() {
            let stream = stream?;
            let peer = stream.peer_addr()?;
            let _ = stream.set_nodelay(true);
            let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
            println!("TCP accepted from {peer}");
            let handler = Arc::clone(&handler);
            thread::spawn(move || {
                log_session_end(peer, handler(Cs104Connection::new(stream), peer))
            });
        }
        Ok(())
    }
}

/// Default outstation handler: STARTDT, then spontaneous sample data for registered points.
pub fn handle_outstation_session(
    conn: Cs104Connection<TcpStream>,
    peer: SocketAddr,
    license: Arc<LicenseManager>,
    points: &[IoAddress],
    extra_asdu: Option<&[u8]>,
) -> io::Result<SessionOutcome> {
    handle_outstation_session_with_handler(
        conn,
        peer,
        license,
        points,
        extra_asdu,
        &DefaultCommandHandler,
    )
}

/// Outstation session with your [`MasterCommandHandler`] for master commands.
pub fn handle_outstation_session_with_handler<H: MasterCommandHandler>(
    mut conn: Cs104Connection<TcpStream>,
    peer: SocketAddr,
    license: Arc<LicenseManager>,
    points: &[IoAddress],
    extra_asdu: Option<&[u8]>,
    handler: &H,
) -> io::Result<SessionOutcome> {
    // No read timeout until the link is up — masters may wait between TCP connect and STARTDT.
    let _ = conn.stream_mut().set_read_timeout(None);

    let mut samples_sent = false;
    let mut announced = false;

    loop {
        let poll = conn.poll_once();
        let _ = conn.flush_s_ack();
        match poll {
            Ok(Some(asdu)) => {
                if !announced {
                    println!(
                        "CS104 session active: {peer} (APCI {:?})",
                        conn.frame_style()
                    );
                    announced = true;
                }
                asdu.log_from_master(peer);
                if asdu.is_control_command() {
                    let snap = outstation_state_from_points(points);
                    let map = demo_map_from_points(points);
                    let mut ctx =
                        CommandContext::new(&mut conn, &license, &snap, &map, &asdu);
                    dispatch_master_command(handler, &mut ctx)?;
                }
            }
            Ok(None) => {
                if conn.is_started() && !announced {
                    println!(
                        "CS104 session active: {peer} (APCI {:?})",
                        conn.frame_style()
                    );
                    announced = true;
                    let _ = conn
                        .stream_mut()
                        .set_read_timeout(Some(Duration::from_secs(120)));
                }
                if conn.is_started() && !samples_sent {
                    send_sample_points(&mut conn, &license, points)?;
                    if let Some(extra) = extra_asdu {
                        conn.send_asdu(extra)?;
                        println!(
                            "  -> extra ASDU (type {}) sent",
                            extra.first().copied().unwrap_or(0)
                        );
                    }
                    samples_sent = true;
                    println!("sample data sent to {peer}");
                }
            }
            Err(e)
                if e.kind() == io::ErrorKind::WouldBlock || e.kind() == io::ErrorKind::TimedOut =>
            {
                if conn.is_started() && !samples_sent {
                    if !announced {
                        println!(
                            "CS104 session active: {peer} (APCI {:?})",
                            conn.frame_style()
                        );
                        announced = true;
                    }
                    send_sample_points(&mut conn, &license, points)?;
                    if let Some(extra) = extra_asdu {
                        conn.send_asdu(extra)?;
                    }
                    samples_sent = true;
                    println!("sample data sent to {peer}");
                }
                continue;
            }
            Err(e) if e.kind() == io::ErrorKind::InvalidData && !conn.is_started() => continue,
            Err(e) if is_probe_disconnect(&e, conn.is_started()) => {
                return Ok(if conn.is_started() {
                    SessionOutcome::Established
                } else {
                    SessionOutcome::Rejected
                });
            }
            Err(e) => return Err(e),
        }
    }
}

pub fn is_probe_disconnect(err: &io::Error, established: bool) -> bool {
    if established {
        return matches!(
            err.kind(),
            io::ErrorKind::UnexpectedEof | io::ErrorKind::ConnectionReset
        );
    }
    matches!(
        err.kind(),
        io::ErrorKind::InvalidData
            | io::ErrorKind::UnexpectedEof
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::TimedOut
    )
}

pub fn send_sample_points(
    conn: &mut Cs104Connection<TcpStream>,
    license: &LicenseManager,
    points: &[IoAddress],
) -> io::Result<()> {
    send_points_with_cot(conn, license, points, COT_SPONTANEOUS)
}

pub fn send_points_with_cot(
    conn: &mut Cs104Connection<TcpStream>,
    license: &LicenseManager,
    points: &[IoAddress],
    cot: u16,
) -> io::Result<()> {
    for (idx, point) in points.iter().enumerate() {
        let on = idx % 2 == 0;
        let body = asdu::encode_m_sp_na_1(point.common_address, point.ioa, on, cot);
        if license.check_asdu_type(crate::asdu::M_SP_NA_1).is_ok() {
            conn.send_asdu(&body)?;
            println!(
                "  -> M_SP_NA_1 CA={} IOA={} value={on} COT={cot}",
                point.common_address, point.ioa
            );
        }
    }
    Ok(())
}

fn outstation_state_from_points(_points: &[IoAddress]) -> OutstationState {
    OutstationState::default()
}

fn demo_map_from_points(points: &[IoAddress]) -> DemoPointMap {
    let mut map = DemoPointMap::default();
    if let Some(p) = points.first() {
        map.common_address = p.common_address;
    }
    map
}

/// Threadless server loop: one accept, then poll until disconnect.
pub fn run_poll_server(
    config: &Cs104Config,
    license: Arc<LicenseManager>,
    reg: &InformationRegistry,
) -> io::Result<()> {
    run_poll_server_with_handler(config, license, reg, &DefaultCommandHandler)
}

/// Threadless poll server with a custom [`MasterCommandHandler`].
pub fn run_poll_server_with_handler<H: MasterCommandHandler>(
    config: &Cs104Config,
    license: Arc<LicenseManager>,
    reg: &InformationRegistry,
    handler: &H,
) -> io::Result<()> {
    install_ctrl_c_exit();
    let server = Cs104Server::new(config.clone());
    let listener = server.bind()?;
    println!(
        "CS104 poll server on {} — waiting for one client (Ctrl+C to exit)",
        listener.local_addr()?
    );
    let (stream, peer) = listener.accept()?;
    let _ = handle_outstation_session_with_handler(
        Cs104Connection::new(stream),
        peer,
        license,
        reg.points(),
        None,
        handler,
    )?;
    Ok(())
}
