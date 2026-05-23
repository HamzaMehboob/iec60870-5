//! CS104 connection state machine (master or slave) over any `Read + Write` stream.

use std::io::{self, Read, Write};
use crate::cs104::apci::{
    self, ApciFrameStyle, Apdu, U_STARTDT_ACT, U_STARTDT_CON, U_STOPDT_ACT, U_TESTFR_ACT,
    U_TESTFR_CON,
};

fn verbose_trace() -> bool {
    apci::verbose_apci_trace()
}
use crate::asdu_transport::AsduSender;
use crate::cs104::asdu::ReceivedAsdu;
use crate::LicenseManager;

impl<S: Read + Write> AsduSender for Cs104Connection<S> {
    fn send_asdu(&mut self, asdu: &[u8]) -> io::Result<()> {
        Cs104Connection::send_asdu(self, asdu)
    }
}

/// IEC 60870-5-104 link on top of a byte stream (plain TCP or TLS-wrapped).
pub struct Cs104Connection<S> {
    stream: S,
    send_seq: u16,
    recv_seq: u16,
    /// Set when an I-format APDU advanced [`recv_seq`] and an S-ACK must be sent.
    s_ack_pending: bool,
    started: bool,
    frame_style: ApciFrameStyle,
}

impl<S: Read + Write> Cs104Connection<S> {
    /// New outstation-side link (APCI style is learned from the first valid master frame).
    pub fn new(stream: S) -> Self {
        Self::new_with_style(stream, ApciFrameStyle::Standard)
    }

    /// New master-side link with explicit on-wire APCI framing.
    pub fn new_client(stream: S, frame_style: ApciFrameStyle) -> Self {
        Self::new_with_style(stream, frame_style)
    }

    pub fn new_with_style(stream: S, frame_style: ApciFrameStyle) -> Self {
        Self {
            stream,
            send_seq: 0,
            recv_seq: 0,
            s_ack_pending: false,
            started: false,
            frame_style,
        }
    }

    /// Send one S-format APDU acknowledging all received I-frames up to [`recv_seq`].
    pub fn flush_s_ack(&mut self) -> io::Result<()> {
        if !self.s_ack_pending || self.recv_seq == 0 {
            self.s_ack_pending = false;
            return Ok(());
        }
        apci::write_frame(
            &mut self.stream,
            &apci::build_s_frame(self.recv_seq, self.frame_style),
        )?;
        if verbose_trace() {
            eprintln!("-> S-ACK N(R)={}", self.recv_seq);
        }
        self.s_ack_pending = false;
        Ok(())
    }

    pub fn frame_style(&self) -> ApciFrameStyle {
        self.frame_style
    }

    pub fn set_frame_style(&mut self, frame_style: ApciFrameStyle) {
        self.frame_style = frame_style;
    }

    pub fn is_started(&self) -> bool {
        self.started
    }

    /// Mark data transfer active (e.g. master received I-format before STARTDT_CON).
    pub fn note_data_transfer_started(&mut self) {
        self.started = true;
    }

    pub fn stream_mut(&mut self) -> &mut S {
        &mut self.stream
    }

    /// Master: activate data transfer.
    pub fn send_start_dt_act(&mut self) -> io::Result<()> {
        apci::write_frame(
            &mut self.stream,
            &apci::build_u_frame(U_STARTDT_ACT, self.frame_style),
        )
    }

    /// Slave: confirm data transfer.
    pub fn send_start_dt_con(&mut self) -> io::Result<()> {
        self.started = true;
        apci::write_frame(
            &mut self.stream,
            &apci::build_u_frame(U_STARTDT_CON, self.frame_style),
        )
    }

    pub fn send_test_fr_con(&mut self) -> io::Result<()> {
        apci::write_frame(
            &mut self.stream,
            &apci::build_u_frame(U_TESTFR_CON, self.frame_style),
        )
    }

    pub fn send_test_fr_act(&mut self) -> io::Result<()> {
        apci::write_frame(
            &mut self.stream,
            &apci::build_u_frame(U_TESTFR_ACT, self.frame_style),
        )
    }

    /// Send an ASDU (I-format). Increments the send sequence number.
    pub fn send_asdu(&mut self, asdu: &[u8]) -> io::Result<()> {
        self.flush_s_ack()?;
        let frame = apci::build_i_frame(self.send_seq, self.recv_seq, asdu, self.frame_style);
        apci::write_frame(&mut self.stream, &frame)?;
        self.send_seq = self.send_seq.wrapping_add(1);
        Ok(())
    }

    /// Process one incoming APDU; returns parsed ASDU for I-frames.
    pub fn poll_once(&mut self) -> io::Result<Option<ReceivedAsdu>> {
        let apdu = apci::read_apdu(&mut self.stream, &mut self.frame_style)?;
        if verbose_trace() {
            eprintln!("APDU ({:?}): {apdu:?}", self.frame_style);
        }
        match apdu {
            Apdu::U { function } => {
                apci::log_master_u_pdu(function);
                match function {
                    U_STARTDT_ACT => {
                        if verbose_trace() {
                            eprintln!("<- STARTDT act, -> STARTDT con");
                        }
                        self.send_start_dt_con()?;
                    }
                    U_STARTDT_CON => {
                        self.started = true;
                    }
                    U_TESTFR_ACT => {
                        if verbose_trace() {
                            eprintln!("<- TESTFR act, -> TESTFR con");
                        }
                        self.send_test_fr_con()?;
                    }
                    U_STOPDT_ACT => {
                        let _ = apci::write_frame(
                            &mut self.stream,
                            &apci::build_u_frame(apci::U_STOPDT_CON, self.frame_style),
                        );
                        self.started = false;
                    }
                    _ => {
                        if verbose_trace() {
                            eprintln!("ignored U-format 0x{function:02X}");
                        }
                    }
                }
                Ok(None)
            }
            Apdu::S { recv_seq: peer_ack } => {
                let _ = peer_ack;
                Ok(None)
            }
            Apdu::I {
                send_seq,
                recv_seq: _peer_recv,
                asdu,
            } => {
                let ack_nr = send_seq.wrapping_add(1);
                if self.recv_seq == 0 || apci::seq_ahead(ack_nr, self.recv_seq) {
                    self.recv_seq = ack_nr;
                }
                apci::write_frame(
                    &mut self.stream,
                    &apci::build_s_frame(ack_nr, self.frame_style),
                )?;
                if verbose_trace() {
                    eprintln!("-> S-ACK N(R)={ack_nr} (for N(S)={send_seq})");
                }
                self.s_ack_pending = false;
                let parsed = ReceivedAsdu::parse(&asdu);
                if parsed.is_none() && verbose_trace() {
                    eprintln!(
                        "ignored I-format ASDU (len={}): {}",
                        asdu.len(),
                        asdu.iter()
                            .map(|b| format!("{b:02X}"))
                            .collect::<Vec<_>>()
                            .join(" ")
                    );
                }
                Ok(parsed)
            }
        }
    }

    /// Send ASDU if allowed by license.
    pub fn send_asdu_licensed(
        &mut self,
        license: &LicenseManager,
        type_id: u8,
        asdu: &[u8],
    ) -> Result<(), crate::Error> {
        license.check_asdu_type(type_id)?;
        self.send_asdu(asdu).map_err(|e| {
            crate::Error::Protocol(crate::ProtocolError::Message(e.to_string()))
        })
    }
}
