//! Balanced-mode CS101 link on a TCP stream (simulated serial).

use std::io;
use std::net::TcpStream;
use std::time::Duration;

use crate::asdu_transport::AsduSender;
use crate::cs101::frame::{build_balanced_frame, read_balanced_frame, write_frame};
use crate::cs104::asdu::ReceivedAsdu;

const CTRL_SLAVE_RESPONSE: u8 = 0x73;

/// One balanced CS101 session over TCP (FT1.2 variable frame).
pub struct Cs101BalancedLink {
    stream: TcpStream,
    link_addr: u16,
    pub active: bool,
}

impl Cs101BalancedLink {
    pub fn new(stream: TcpStream) -> Self {
        let _ = stream.set_nodelay(true);
        Self {
            stream,
            link_addr: 1,
            active: false,
        }
    }

    pub fn stream_mut(&mut self) -> &mut TcpStream {
        &mut self.stream
    }

    pub fn set_read_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        self.stream.set_read_timeout(timeout)
    }

    /// Read one balanced frame; returns parsed ASDU when user data is present.
    pub fn poll_once(&mut self) -> io::Result<Option<ReceivedAsdu>> {
        let (control, link_addr, user_data) = read_balanced_frame(&mut self.stream)?;
        self.link_addr = link_addr;
        self.active = true;
        if std::env::var("IEC60870_VERBOSE")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false)
        {
            eprintln!(
                "CS101 frame ctrl=0x{control:02X} link={link_addr} len={}",
                user_data.len()
            );
        }
        Ok(ReceivedAsdu::parse(&user_data))
    }
}

impl AsduSender for Cs101BalancedLink {
    fn send_asdu(&mut self, asdu: &[u8]) -> io::Result<()> {
        let frame = build_balanced_frame(self.link_addr, CTRL_SLAVE_RESPONSE, asdu);
        write_frame(&mut self.stream, &frame)
    }
}
