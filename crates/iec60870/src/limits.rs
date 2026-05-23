use serde::{Deserialize, Serialize};

/// Effective runtime limits after license evaluation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeLimits {
    /// Maximum number of information objects / points that may be registered.
    pub max_information_objects: u32,
    /// ASDU type IDs (standard type identification octet) allowed for encode/decode.
    pub allowed_asdu_type_ids: Vec<u8>,
}

impl RuntimeLimits {
    /// Built-in evaluation / unlicensed tier (no key installed).
    ///
    /// Tune these constants for your product policy before release.
    pub fn evaluation() -> Self {
        Self {
            max_information_objects: 32,
            allowed_asdu_type_ids: vec![
                super::asdu::M_SP_NA_1,
                super::asdu::M_DP_NA_1,
                super::asdu::M_ME_NA_1,
                super::asdu::M_IT_NA_1,
            ],
        }
    }

    /// Full access used when tests need unrestricted behaviour (not for production defaults).
    #[cfg(test)]
    pub fn unrestricted_for_tests() -> Self {
        Self {
            max_information_objects: u32::MAX,
            allowed_asdu_type_ids: (1u16..=127).map(|v| v as u8).collect(),
        }
    }
}
