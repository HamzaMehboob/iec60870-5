//! Blocking CS104 TCP client (master).

use std::io;
use std::net::TcpStream;
use std::time::{Duration, Instant};

use crate::cs104::apci::{self, ApciFrameStyle};
use crate::cs104::asdu::{encode_c_ic_na_1, ReceivedAsdu, COT_ACTIVATION};
use crate::cs104::connection::Cs104Connection;
use crate::cs104::Cs104Config;

/// Master station connection to a CS104 outstation.
pub struct Cs104Client {
    conn: Cs104Connection<TcpStream>,
}

/// True when the TCP peer closed the link (server stopped, Ctrl+C on outstation, etc.).
pub fn is_peer_disconnect(err: &io::Error) -> bool {
    matches!(
        err.kind(),
        io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionAborted
            | io::ErrorKind::UnexpectedEof
            | io::ErrorKind::BrokenPipe
    )
}

impl Cs104Client {
    pub fn connect(host: &str, config: &Cs104Config) -> io::Result<Self> {
        let addr = format!("{}:{}", host, config.port);
        let stream = TcpStream::connect(&addr)?;
        let _ = stream.set_nodelay(true);
        Ok(Self {
            conn: Cs104Connection::new_client(stream, config.apci_style),
        })
    }

    pub fn connect_local(config: &Cs104Config) -> io::Result<Self> {
        Self::connect(&config.bind_address, config)
    }

    pub fn set_read_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        self.conn.stream_mut().set_read_timeout(timeout)
    }

    pub fn connection_mut(&mut self) -> &mut Cs104Connection<TcpStream> {
        &mut self.conn
    }

    /// Send STARTDT and wait until data transfer is active (default 30 s timeout).
    pub fn start_dt(&mut self) -> io::Result<()> {
        self.start_dt_timeout(Duration::from_secs(30))
    }

    /// `C_IC_NA_1` — general interrogation (station scope when `qoi` is [`QOI_STATION`]).
    pub fn send_general_interrogation(
        &mut self,
        common_address: u16,
        qoi: u8,
    ) -> io::Result<()> {
        self.conn
            .send_asdu(&encode_c_ic_na_1(common_address, 0, COT_ACTIVATION, qoi))
    }

    /// Send STARTDT and wait for STARTDT_CON within `timeout`.
    pub fn start_dt_timeout(&mut self, timeout: Duration) -> io::Result<()> {
        let primary = self.conn.frame_style();
        match self.start_dt_with_style(timeout, primary) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::TimedOut => {
                let alt = match primary {
                    ApciFrameStyle::Short => ApciFrameStyle::Standard,
                    ApciFrameStyle::Standard => ApciFrameStyle::Short,
                };
                eprintln!(
                    "STARTDT timed out with {:?} APCI; retrying with {:?}…",
                    primary, alt
                );
                self.conn.set_frame_style(alt);
                self.start_dt_with_style(timeout, alt)
            }
            Err(e) => Err(e),
        }
    }

    fn start_dt_with_style(&mut self, timeout: Duration, style: ApciFrameStyle) -> io::Result<()> {
        self.conn.set_frame_style(style);
        self.set_read_timeout(Some(timeout))?;
        self.conn.send_start_dt_act()?;
        if apci::verbose_apci_trace() {
            let frame = apci::build_u_frame(apci::U_STARTDT_ACT, style);
            eprintln!(
                "-> STARTDT act ({style:?}): {}",
                frame
                    .iter()
                    .map(|b| format!("{b:02X}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            );
        }
        let deadline = Instant::now() + timeout;
        while !self.conn.is_started() {
            if Instant::now() >= deadline {
                let peer = self
                    .conn
                    .stream_mut()
                    .peer_addr()
                    .map(|a| a.to_string())
                    .unwrap_or_else(|_| "peer".into());
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!(
                        "STARTDT not confirmed ({style:?} APCI) from {peer}. \
                         Is `cs104_server` running? (short=68 04 07…, standard=68 04 68 07…)"
                    ),
                ));
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            self.set_read_timeout(Some(remaining))?;
            match self.conn.poll_once() {
                Ok(Some(_)) => {
                    if !self.conn.is_started() {
                        self.conn.note_data_transfer_started();
                    }
                    let _ = self.conn.flush_s_ack();
                }
                Ok(None) => {}
                Err(e) if e.kind() == io::ErrorKind::TimedOut => {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        format!("STARTDT not confirmed ({style:?} APCI)"),
                    ));
                }
                Err(e) => return Err(e),
            }
        }
        if apci::verbose_apci_trace() {
            eprintln!("<- STARTDT con ({style:?})");
        }
        Ok(())
    }

    /// Read ASDUs until idle timeout or `max` messages received (S/U frames are skipped).
    pub fn read_asdu_batch(
        &mut self,
        max: usize,
        idle_timeout: Duration,
    ) -> io::Result<Vec<ReceivedAsdu>> {
        self.pump_inbound(max, idle_timeout)
    }

    /// Read every APDU in the TCP buffer; ends after `max_idle` consecutive read timeouts.
    pub fn pump_inbound(
        &mut self,
        max: usize,
        stall: Duration,
    ) -> io::Result<Vec<ReceivedAsdu>> {
        self.pump_inbound_idle(max, stall, 8)
    }

    /// Like [`pump_inbound`] with a configurable idle-streak limit.
    pub fn pump_inbound_idle(
        &mut self,
        max: usize,
        stall: Duration,
        max_idle: u32,
    ) -> io::Result<Vec<ReceivedAsdu>> {
        let mut received = Vec::new();
        let mut idle_reads = 0u32;
        while received.len() < max && idle_reads < max_idle {
            self.set_read_timeout(Some(stall))?;
            match self.conn.poll_once() {
                Ok(Some(asdu)) => {
                    idle_reads = 0;
                    received.push(asdu);
                }
                Ok(None) => {
                    // S-format / U-format — link is active, keep reading.
                    idle_reads = 0;
                }
                Err(e) if e.kind() == io::ErrorKind::TimedOut => {
                    idle_reads += 1;
                }
                Err(e) => return Err(e),
            }
        }
        Ok(received)
    }

    /// Drain inbound I-format ASDUs (short stall — clears the buffer before sending commands).
    pub fn drain_inbound(&mut self, max: usize, idle_timeout: Duration) -> io::Result<Vec<ReceivedAsdu>> {
        self.pump_inbound(max, idle_timeout)
    }
}
