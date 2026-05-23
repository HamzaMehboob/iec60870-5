//! ASDU type identification (IEC 60870-5-101 / 104).
//!
//! These identifiers match the standard type IDs. The commercial license layer
//! can restrict which types your application may encode or decode.

/// Monitored points — single-point information without time tag.
pub const M_SP_NA_1: u8 = 1;
/// Monitored points — double-point information without time tag.
pub const M_DP_NA_1: u8 = 3;
/// Monitored points — measured value, normalized value.
pub const M_ME_NA_1: u8 = 9;
/// Monitored points — measured value, scaled value.
pub const M_ME_NB_1: u8 = 11;
/// Monitored points — measured value, short floating point.
pub const M_ME_NC_1: u8 = 13;
/// Integrated totals — counter reading.
pub const M_IT_NA_1: u8 = 15;
/// System — end of initialization.
pub const M_EI_NA_1: u8 = 70;
/// System — general interrogation command.
pub const C_IC_NA_1: u8 = 100;
/// Control — single command.
pub const C_SC_NA_1: u8 = 45;
/// Control — double command.
pub const C_DC_NA_1: u8 = 46;
/// Control — regulating step command.
pub const C_RC_NA_1: u8 = 47;
/// Control — set-point command, normalized value.
pub const C_SE_NA_1: u8 = 48;
/// System — counter interrogation command.
pub const C_CI_NA_1: u8 = 101;
/// System — clock synchronization command.
pub const C_CS_NA_1: u8 = 103;
