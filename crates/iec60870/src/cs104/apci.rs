//! IEC 60870-5-104 APCI (application protocol control information).

use std::io::{self, Read, Write};

pub const START_BYTE: u8 = 0x68;

/// True if sequence number `b` is ahead of `a` in the 32768-counting space.
pub fn seq_ahead(b: u16, a: u16) -> bool {
    b != a && b.wrapping_sub(a) < 0x8000
}

pub fn verbose_apci_trace() -> bool {
    std::env::var("IEC60870_VERBOSE")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

pub const U_STARTDT_ACT: u8 = 0x07;
pub const U_STARTDT_CON: u8 = 0x0B;
#[allow(dead_code)]
pub const U_STOPDT_ACT: u8 = 0x13;
pub const U_STOPDT_CON: u8 = 0x23;
pub const U_TESTFR_ACT: u8 = 0x43;
pub const U_TESTFR_CON: u8 = 0x83;

/// On-the-wire APCI framing (some masters omit the second `0x68` start byte).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ApciFrameStyle {
    /// `68 L 68 [APDU…]` per IEC 60870-5-104.
    #[default]
    Standard,
    /// `68 L [APDU…]` — length covers control (+ ASDU for I-frames); no repeated start.
    Short,
}

/// Parsed APCI payload (control field + optional ASDU).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Apdu {
    U { function: u8 },
    S { recv_seq: u16 },
    I {
        send_seq: u16,
        recv_seq: u16,
        asdu: Vec<u8>,
    },
}

impl Apdu {
    pub fn is_i_format(control: &[u8]) -> bool {
        control.len() >= 4 && control[0] & 0x01 == 0
    }

    pub fn is_s_format(control: &[u8]) -> bool {
        control.len() >= 4 && control[0] & 0x03 == 0x01
    }

    pub fn is_u_format(control: &[u8]) -> bool {
        control.len() >= 4 && control[0] & 0x03 == 0x03
    }

    pub fn parse_payload(payload: &[u8]) -> io::Result<Self> {
        if payload.len() < 4 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "APCI control field too short",
            ));
        }
        let control = &payload[..4];
        let asdu = payload[4..].to_vec();

        if Self::is_i_format(control) {
            let send_seq = u16::from_le_bytes([control[0], control[1]]) >> 1;
            let recv_seq = u16::from_le_bytes([control[2], control[3]]) >> 1;
            return Ok(Apdu::I {
                send_seq,
                recv_seq,
                asdu,
            });
        }
        if Self::is_s_format(control) {
            let recv_seq = u16::from_le_bytes([control[2], control[3]]) >> 1;
            return Ok(Apdu::S { recv_seq });
        }
        if Self::is_u_format(control) {
            return Ok(Apdu::U {
                function: control[0],
            });
        }
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "unknown APCI format",
        ))
    }
}

fn looks_like_apci_control(first: u8) -> bool {
    // After `68 L`, any octet except another start byte begins the 4-octet control field
    // (I-format N(S)≥1 uses 0x02, 0x04, …; only 0x68 opens standard `68 L 68 …` framing).
    first != START_BYTE
}

/// Resync attempts before giving up on one `read_apdu` call (probes / non-104 peers).
const MAX_RESYNC_PER_READ: usize = 128;

pub fn read_apdu<R: Read>(reader: &mut R, style: &mut ApciFrameStyle) -> io::Result<Apdu> {
    let mut byte = [0u8; 1];
    let mut resyncs = 0usize;

    loop {
        loop {
            reader.read_exact(&mut byte)?;
            if byte[0] == START_BYTE {
                break;
            }
        }

        reader.read_exact(&mut byte)?;
        let apdu_len = byte[0] as usize;
        if !(4..=253).contains(&apdu_len) {
            resyncs += 1;
            if resyncs >= MAX_RESYNC_PER_READ {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "invalid APCI length",
                ));
            }
            continue;
        }

        reader.read_exact(&mut byte)?;
        let mut payload = vec![0u8; apdu_len];

        if byte[0] == START_BYTE {
            *style = ApciFrameStyle::Standard;
            reader.read_exact(&mut payload)?;
        } else if looks_like_apci_control(byte[0]) {
            *style = ApciFrameStyle::Short;
            payload[0] = byte[0];
            if apdu_len > 1 {
                reader.read_exact(&mut payload[1..])?;
            }
        } else {
            resyncs += 1;
            if resyncs >= MAX_RESYNC_PER_READ {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "too many invalid APCI frames",
                ));
            }
            continue;
        }

        match Apdu::parse_payload(&payload) {
            Ok(apdu) => return Ok(apdu),
            Err(e) => {
                resyncs += 1;
                if resyncs >= MAX_RESYNC_PER_READ {
                    return Err(e);
                }
            }
        }
    }
}

fn push_frame_header(frame: &mut Vec<u8>, apdu_len: usize, style: ApciFrameStyle) {
    frame.push(START_BYTE);
    frame.push(apdu_len as u8);
    if style == ApciFrameStyle::Standard {
        frame.push(START_BYTE);
    }
}

pub fn build_u_frame(function: u8, style: ApciFrameStyle) -> Vec<u8> {
    let mut frame = Vec::with_capacity(7);
    push_frame_header(&mut frame, 4, style);
    frame.extend_from_slice(&[function, 0, 0, 0]);
    frame
}

pub fn build_s_frame(recv_seq: u16, style: ApciFrameStyle) -> Vec<u8> {
    let r = recv_seq << 1;
    let mut frame = Vec::with_capacity(7);
    push_frame_header(&mut frame, 4, style);
    frame.extend_from_slice(&[0x01, 0x00, (r & 0xFF) as u8, (r >> 8) as u8]);
    frame
}

pub fn build_i_frame(send_seq: u16, recv_seq: u16, asdu: &[u8], style: ApciFrameStyle) -> Vec<u8> {
    let apdu_len = 4 + asdu.len();
    if apdu_len > 253 {
        panic!("ASDU exceeds maximum APDU length for IEC 60870-5-104");
    }
    let s = send_seq << 1;
    let r = recv_seq << 1;
    let mut frame = Vec::with_capacity(6 + asdu.len());
    push_frame_header(&mut frame, apdu_len, style);
    frame.push((s & 0xFF) as u8);
    frame.push((s >> 8) as u8);
    frame.push((r & 0xFF) as u8);
    frame.push((r >> 8) as u8);
    frame.extend_from_slice(asdu);
    frame
}

pub fn u_format_name(function: u8) -> &'static str {
    match function {
        U_STARTDT_ACT => "STARTDT act",
        U_STARTDT_CON => "STARTDT con",
        U_STOPDT_ACT => "STOPDT act",
        U_STOPDT_CON => "STOPDT con",
        U_TESTFR_ACT => "TESTFR act",
        U_TESTFR_CON => "TESTFR con",
        _ => "unknown U-format",
    }
}

pub fn log_master_u_pdu(function: u8) {
    match function {
        U_TESTFR_ACT | U_TESTFR_CON => {}
        _ => println!("<<< master APCI: {}", u_format_name(function)),
    }
}

pub fn write_frame<W: Write>(writer: &mut W, frame: &[u8]) -> io::Result<()> {
    writer.write_all(frame)?;
    writer.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn read_short_startdt_act() {
        let bytes = [0x68, 0x04, 0x07, 0x00, 0x00, 0x00];
        let mut style = ApciFrameStyle::Standard;
        let apdu = read_apdu(&mut Cursor::new(bytes), &mut style).unwrap();
        assert_eq!(style, ApciFrameStyle::Short);
        assert_eq!(apdu, Apdu::U { function: 0x07 });
    }

    #[test]
    fn read_standard_startdt_act() {
        let bytes = [0x68, 0x04, 0x68, 0x07, 0x00, 0x00, 0x00];
        let mut style = ApciFrameStyle::Short;
        let apdu = read_apdu(&mut Cursor::new(bytes), &mut style).unwrap();
        assert_eq!(style, ApciFrameStyle::Standard);
        assert_eq!(apdu, Apdu::U { function: 0x07 });
    }

    #[test]
    fn short_startdt_con_frame() {
        assert_eq!(
            build_u_frame(U_STARTDT_CON, ApciFrameStyle::Short),
            vec![0x68, 0x04, 0x0B, 0x00, 0x00, 0x00]
        );
    }

    #[test]
    fn start_byte_is_not_short_control() {
        assert!(!super::looks_like_apci_control(START_BYTE));
        assert!(super::looks_like_apci_control(U_STARTDT_ACT));
        assert!(super::looks_like_apci_control(0x02)); // I-format N(S)=1
    }

    #[test]
    fn seq_ahead_in_order() {
        assert!(super::seq_ahead(1, 0));
        assert!(super::seq_ahead(6, 5));
        assert!(!super::seq_ahead(5, 6));
        assert!(!super::seq_ahead(5, 5));
    }

    #[test]
    fn read_consecutive_short_i_frames() {
        use crate::cs104::asdu::{encode_m_dp_na_1, encode_m_sp_na_1, COT_SPONTANEOUS};
        let asdu0 = encode_m_sp_na_1(1, 10001, true, COT_SPONTANEOUS);
        let asdu1 = encode_m_dp_na_1(1, 10002, 1, COT_SPONTANEOUS);
        let mut wire = Vec::new();
        wire.extend(build_i_frame(0, 0, &asdu0, ApciFrameStyle::Short));
        wire.extend(build_i_frame(1, 0, &asdu1, ApciFrameStyle::Short));
        let mut style = ApciFrameStyle::Standard;
        let mut reader = Cursor::new(wire);
        let a0 = read_apdu(&mut reader, &mut style).unwrap();
        let a1 = read_apdu(&mut reader, &mut style).unwrap();
        match a0 {
            Apdu::I { send_seq, .. } => assert_eq!(send_seq, 0),
            _ => panic!("expected I-format"),
        }
        match a1 {
            Apdu::I { send_seq, .. } => assert_eq!(send_seq, 1),
            _ => panic!("expected I-format"),
        }
    }
}
