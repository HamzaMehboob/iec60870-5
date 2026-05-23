//! ASDU encoding for common monitored types (IEC 60870-5-104 profile).

use chrono::{Datelike, Local, Timelike};

use crate::asdu;

/// Cause of transmission commonly used in examples.
pub const COT_SPONTANEOUS: u16 = 3;
pub const COT_INTERROGATED: u16 = 20;
pub const COT_ACTIVATION: u16 = 6;
pub const COT_ACTIVATION_CON: u16 = 7;
pub const COT_ACTIVATION_TERM: u16 = 10;

/// Qualifier of interrogation — station (global) interrogation.
pub const QOI_STATION: u8 = 20;

/// Cause of transmission — counter interrogated.
pub const COT_COUNTER_INTERROGATED: u16 = 37;

/// Global broadcast common address in many masters.
pub const COMMON_ADDRESS_GLOBAL: u16 = 65535;

/// Map global/zero CA to the station address used in responses.
pub fn reply_common_address(requested: u16, station: u16) -> u16 {
    if requested == 0 || requested == COMMON_ADDRESS_GLOBAL {
        station
    } else {
        requested
    }
}

/// Build a single information object address (3 octets, little-endian).
fn push_ioa(buf: &mut Vec<u8>, ioa: u32) {
    buf.push((ioa & 0xFF) as u8);
    buf.push(((ioa >> 8) & 0xFF) as u8);
    buf.push(((ioa >> 16) & 0xFF) as u8);
}

/// `M_SP_NA_1` — single point without time tag.
pub fn encode_m_sp_na_1(common_address: u16, ioa: u32, value: bool, cot: u16) -> Vec<u8> {
    let mut v = Vec::with_capacity(16);
    v.push(asdu::M_SP_NA_1);
    v.push(0x01);
    v.extend_from_slice(&cot.to_le_bytes());
    v.extend_from_slice(&common_address.to_le_bytes());
    push_ioa(&mut v, ioa);
    v.push(if value { 0x01 } else { 0x00 });
    v
}

/// `M_DP_NA_1` — double point (DPI in bits 0–1 of DIQ).
pub fn encode_m_dp_na_1(common_address: u16, ioa: u32, dpi: u8, cot: u16) -> Vec<u8> {
    let mut v = Vec::with_capacity(16);
    v.push(asdu::M_DP_NA_1);
    v.push(0x01);
    v.extend_from_slice(&cot.to_le_bytes());
    v.extend_from_slice(&common_address.to_le_bytes());
    push_ioa(&mut v, ioa);
    v.push(dpi & 0x03);
    v
}

/// `C_IC_NA_1` — general interrogation command or response.
pub fn encode_c_ic_na_1(common_address: u16, ioa: u32, cot: u16, qoi: u8) -> Vec<u8> {
    let mut v = Vec::with_capacity(12);
    v.push(asdu::C_IC_NA_1);
    v.push(0x01);
    v.extend_from_slice(&cot.to_le_bytes());
    v.extend_from_slice(&common_address.to_le_bytes());
    push_ioa(&mut v, ioa);
    v.push(qoi);
    v
}

/// `C_CI_NA_1` — counter interrogation command or response.
pub fn encode_c_ci_na_1(common_address: u16, ioa: u32, cot: u16, qoi: u8) -> Vec<u8> {
    let mut v = Vec::with_capacity(12);
    v.push(asdu::C_CI_NA_1);
    v.push(0x01);
    v.extend_from_slice(&cot.to_le_bytes());
    v.extend_from_slice(&common_address.to_le_bytes());
    push_ioa(&mut v, ioa);
    v.push(qoi);
    v
}

/// `C_CS_NA_1` — clock synchronization command (CP56Time2a, 7 octets).
pub fn encode_c_cs_na_1(common_address: u16, ioa: u32, cot: u16, time: &[u8; 7]) -> Vec<u8> {
    let mut v = Vec::with_capacity(20);
    v.push(asdu::C_CS_NA_1);
    v.push(0x01);
    v.extend_from_slice(&cot.to_le_bytes());
    v.extend_from_slice(&common_address.to_le_bytes());
    push_ioa(&mut v, ioa);
    v.extend_from_slice(time);
    v
}

/// Build CP56Time2a (7 octets) from local wall-clock time.
pub fn encode_cp56time2a(now: chrono::DateTime<Local>) -> [u8; 7] {
    let ms = now.second() as u16 * 1000 + (now.timestamp_subsec_millis() as u16);
    [
        (ms & 0xFF) as u8,
        (ms >> 8) as u8,
        (now.minute() as u8) & 0x3F,
        (now.hour() as u8) & 0x1F,
        (now.day() as u8) & 0x1F,
        (now.month() as u8) & 0x0F,
        ((now.year() - 2000) as u8) & 0x7F,
    ]
}

/// Activation confirmation for control commands (mirrors command payload).
pub fn encode_command_act_con(
    type_id: u8,
    common_address: u16,
    ioa: u32,
    cot: u16,
    payload: &[u8],
) -> Vec<u8> {
    let mut v = Vec::with_capacity(12 + payload.len());
    v.push(type_id);
    v.push(0x01);
    v.extend_from_slice(&cot.to_le_bytes());
    v.extend_from_slice(&common_address.to_le_bytes());
    push_ioa(&mut v, ioa);
    v.extend_from_slice(payload);
    v
}

/// `M_ME_NA_1` — normalized measured value (2-byte NVA).
pub fn encode_m_me_na_1(
    common_address: u16,
    ioa: u32,
    normalized: i16,
    quality: u8,
    cot: u16,
) -> Vec<u8> {
    let mut v = Vec::with_capacity(20);
    v.push(asdu::M_ME_NA_1);
    v.push(0x01);
    v.extend_from_slice(&cot.to_le_bytes());
    v.extend_from_slice(&common_address.to_le_bytes());
    push_ioa(&mut v, ioa);
    v.extend_from_slice(&normalized.to_le_bytes());
    v.push(quality);
    v
}

/// `M_IT_NA_1` — integrated total / counter reading (4-byte BCR + quality).
pub fn encode_m_it_na_1(
    common_address: u16,
    ioa: u32,
    counter: i32,
    quality: u8,
    cot: u16,
) -> Vec<u8> {
    let mut v = Vec::with_capacity(20);
    v.push(asdu::M_IT_NA_1);
    v.push(0x01);
    v.extend_from_slice(&cot.to_le_bytes());
    v.extend_from_slice(&common_address.to_le_bytes());
    push_ioa(&mut v, ioa);
    v.extend_from_slice(&counter.to_le_bytes());
    v.push(quality);
    v
}

/// Parsed ASDU header + first object (examples / client receive path).
#[derive(Debug, Clone)]
pub struct ReceivedAsdu {
    pub type_id: u8,
    pub cot: u16,
    pub common_address: u16,
    pub ioa: u32,
    pub payload: Vec<u8>,
}

impl ReceivedAsdu {
    pub fn parse(raw: &[u8]) -> Option<Self> {
        if raw.len() < 10 {
            return None;
        }
        let type_id = raw[0];
        let cot = u16::from_le_bytes([raw[2], raw[3]]);
        let common_address = u16::from_le_bytes([raw[4], raw[5]]);
        let ioa = u32::from_le_bytes([raw[6], raw[7], raw[8], 0]);
        let payload = raw[9..].to_vec();
        Some(Self {
            type_id,
            cot,
            common_address,
            ioa,
            payload,
        })
    }

    pub fn single_point_value(&self) -> Option<bool> {
        if self.type_id != asdu::M_SP_NA_1 {
            return None;
        }
        self.payload.first().map(|siq| (*siq & 0x01) != 0)
    }

    pub fn integrated_total(&self) -> Option<i32> {
        if self.type_id != asdu::M_IT_NA_1 || self.payload.len() < 4 {
            return None;
        }
        Some(i32::from_le_bytes([
            self.payload[0],
            self.payload[1],
            self.payload[2],
            self.payload[3],
        ]))
    }

    /// Cause of transmission (low 6 bits of first COT octet).
    pub fn cot_cause(&self) -> u8 {
        (self.cot & 0x3F) as u8
    }

    pub fn is_pn_negative(&self) -> bool {
        self.cot & 0x40 != 0
    }

    pub fn is_test(&self) -> bool {
        self.cot & 0x80 != 0
    }

    /// Control-direction command from master (not monitored/process data).
    pub fn is_control_command(&self) -> bool {
        matches!(
            self.type_id,
            45..=51 | 58..=64 | 100..=107
        )
    }

    pub fn type_name(&self) -> &'static str {
        match self.type_id {
            asdu::M_SP_NA_1 => "M_SP_NA_1",
            asdu::M_DP_NA_1 => "M_DP_NA_1",
            asdu::M_ME_NA_1 => "M_ME_NA_1",
            asdu::M_ME_NB_1 => "M_ME_NB_1",
            asdu::M_ME_NC_1 => "M_ME_NC_1",
            asdu::M_IT_NA_1 => "M_IT_NA_1",
            asdu::M_EI_NA_1 => "M_EI_NA_1",
            asdu::C_SC_NA_1 => "C_SC_NA_1",
            asdu::C_DC_NA_1 => "C_DC_NA_1",
            asdu::C_RC_NA_1 => "C_RC_NA_1",
            asdu::C_SE_NA_1 => "C_SE_NA_1",
            asdu::C_IC_NA_1 => "C_IC_NA_1",
            asdu::C_CI_NA_1 => "C_CI_NA_1",
            asdu::C_CS_NA_1 => "C_CS_NA_1",
            _ => "UNKNOWN",
        }
    }

    fn cot_label(cause: u8) -> &'static str {
        match cause {
            3 => "spontaneous",
            4 => "initialized",
            5 => "requested",
            6 => "activation",
            7 => "activation confirm",
            8 => "deactivation",
            9 => "deactivation confirm",
            10 => "activation termination",
            11 => "remote command",
            13 => "file transfer",
            20 => "interrogated",
            21 => "interrogated by group 1",
            37 => "interrogated by group 2",
            _ => "other",
        }
    }

    fn payload_hex(&self) -> String {
        self.payload
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Human-readable one-line summary for logging.
    pub fn summary(&self) -> String {
        let mut s = format!(
            "{} CA={} IOA={} COT={} ({})",
            self.type_name(),
            self.common_address,
            self.ioa,
            self.cot_cause(),
            Self::cot_label(self.cot_cause())
        );
        if self.is_test() {
            s.push_str(" [TEST]");
        }
        if self.is_pn_negative() {
            s.push_str(" [P/N=negative]");
        }
        let detail = match self.type_id {
            asdu::C_IC_NA_1 | asdu::C_CI_NA_1 => {
                format!("QOI={}", self.payload.first().copied().unwrap_or(0))
            }
            asdu::C_SC_NA_1 => {
                let sco = self.payload.first().copied().unwrap_or(0);
                format!(
                    "SCO select={} value={}",
                    sco & 0x80 != 0,
                    sco & 0x01 != 0
                )
            }
            asdu::C_DC_NA_1 => {
                let dco = self.payload.first().copied().unwrap_or(0);
                format!(
                    "DCO select={} DPI={}",
                    dco & 0x80 != 0,
                    dco & 0x03
                )
            }
            asdu::C_RC_NA_1 => {
                let rco = self.payload.first().copied().unwrap_or(0);
                format!("RCO select={} step={}", rco & 0x80 != 0, rco & 0x3F)
            }
            asdu::C_SE_NA_1 if self.payload.len() >= 2 => {
                let nva = i16::from_le_bytes([self.payload[0], self.payload[1]]);
                format!("set-point NVA={nva}")
            }
            asdu::C_CS_NA_1 => format!("clock sync, {} data octets", self.payload.len()),
            asdu::M_SP_NA_1 => format!(
                "value={}",
                self.single_point_value()
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "?".into())
            ),
            asdu::M_DP_NA_1 => format!(
                "DPI={}",
                self.payload.first().copied().unwrap_or(0) & 0x03
            ),
            asdu::M_ME_NA_1 if self.payload.len() >= 2 => {
                let nva = i16::from_le_bytes([self.payload[0], self.payload[1]]);
                format!("NVA={nva}")
            }
            asdu::M_IT_NA_1 => format!(
                "counter={}",
                self.integrated_total()
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "?".into())
            ),
            _ if !self.payload.is_empty() => format!("data=[{}]", self.payload_hex()),
            _ => String::new(),
        };
        if !detail.is_empty() {
            s.push_str(" — ");
            s.push_str(&detail);
        }
        s
    }

    /// Print master → slave ASDU (commands highlighted).
    pub fn log_from_master(&self, peer: std::net::SocketAddr) {
        if self.is_control_command() {
            println!("<<< MASTER COMMAND from {peer}: {}", self.summary());
        } else {
            println!("<<< master data from {peer}: {}", self.summary());
        }
    }
}
