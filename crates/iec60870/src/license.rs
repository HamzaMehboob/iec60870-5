//! Offline commercial license verification (Ed25519-signed JSON).
//!
//! **Embedding the public key:** set `IEC60870_LICENSE_PUBLIC_HEX` at compile time
//! (`env!`) or call [`LicenseManager::with_public_key_hex`] at runtime. Without a
//! key, [`LicenseManager::apply_license`] returns [`crate::LicenseError::MissingPublicKey`].

use std::sync::RwLock;

use chrono::{DateTime, Utc};
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};

use crate::limits::RuntimeLimits;
use crate::LicenseError;

/// Wire format signed by the vendor tooling (`iec60870-license-gen`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LicensePayload {
    /// Maximum information objects permitted.
    pub max_information_objects: u32,
    /// Allowed ASDU type IDs (empty means “deny all” unless you treat it specially).
    pub allowed_asdu_type_ids: Vec<u8>,
    /// Optional expiry (UTC). If absent, the license does not expire.
    #[serde(default)]
    pub not_after: Option<DateTime<Utc>>,
    /// Optional human-readable customer or order reference.
    #[serde(default)]
    pub customer_id: Option<String>,
}

/// Verified license material converted into [`RuntimeLimits`].
#[derive(Debug, Clone)]
pub struct VerifiedLicense {
    pub limits: RuntimeLimits,
    pub not_after: Option<DateTime<Utc>>,
    pub customer_id: Option<String>,
}

/// Thread-safe license state for embedding in servers/clients.
#[derive(Debug)]
pub struct LicenseManager {
    state: RwLock<Inner>,
}

#[derive(Debug)]
struct Inner {
    verifying_key: Option<VerifyingKey>,
    verified: Option<VerifiedLicense>,
}

impl LicenseManager {
    /// Create a manager using the public key from `IEC60870_LICENSE_PUBLIC_HEX` (64 hex chars)
    /// if set at compile time, otherwise no embedded key.
    pub fn from_env_embedded() -> Self {
        let key = option_env!("IEC60870_LICENSE_PUBLIC_HEX").and_then(|hex_str| {
            let bytes = parse_hex32(hex_str)?;
            VerifyingKey::from_bytes(&bytes).ok()
        });
        Self {
            state: RwLock::new(Inner {
                verifying_key: key,
                verified: None,
            }),
        }
    }

    /// Provide a hex-encoded Ed25519 public key (32 bytes = 64 hex chars).
    pub fn with_public_key_hex(hex_str: &str) -> Result<Self, LicenseError> {
        let bytes = parse_hex32(hex_str).ok_or(LicenseError::InvalidFormat)?;
        let vk = VerifyingKey::from_bytes(&bytes).map_err(|_| LicenseError::InvalidFormat)?;
        Ok(Self {
            state: RwLock::new(Inner {
                verifying_key: Some(vk),
                verified: None,
            }),
        })
    }

    /// Install a license blob `BASE64(payload_json) "." BASE64(signature)`.
    pub fn apply_license(&self, token: &str) -> Result<(), LicenseError> {
        let verified = verify_token(token, self.state.read().unwrap().verifying_key.as_ref())?;
        self.state.write().unwrap().verified = Some(verified);
        Ok(())
    }

    /// Clear any installed license (revert to evaluation limits unless you override).
    pub fn clear_license(&self) {
        self.state.write().unwrap().verified = None;
    }

    /// Current effective limits (evaluation defaults if no valid license is active).
    pub fn runtime_limits(&self) -> RuntimeLimits {
        let guard = self.state.read().unwrap();
        if let Some(v) = &guard.verified {
            return v.limits.clone();
        }
        RuntimeLimits::evaluation()
    }

    /// Whether an ASDU type may be used on the current tier.
    pub fn asdu_type_allowed(&self, type_id: u8) -> bool {
        self.runtime_limits()
            .allowed_asdu_type_ids
            .contains(&type_id)
    }

    /// Enforce point registration against the active tier.
    pub fn check_can_add_point(&self, current_count: u32) -> Result<(), LicenseError> {
        let max = self.runtime_limits().max_information_objects;
        if current_count >= max {
            return Err(LicenseError::LimitExceeded(format!(
                "max_information_objects={max} (current={current_count})"
            )));
        }
        Ok(())
    }

    /// Enforce ASDU usage.
    pub fn check_asdu_type(&self, type_id: u8) -> Result<(), LicenseError> {
        if self.asdu_type_allowed(type_id) {
            Ok(())
        } else {
            Err(LicenseError::AsduTypeNotAllowed(type_id))
        }
    }
}

fn parse_hex32(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, chunk) in s.as_bytes().chunks(2).enumerate() {
        if chunk.len() != 2 {
            return None;
        }
        let hi = hex_val(chunk[0])?;
        let lo = hex_val(chunk[1])?;
        out[i] = (hi << 4) | lo;
    }
    Some(out)
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(10 + (b - b'a')),
        b'A'..=b'F' => Some(10 + (b - b'A')),
        _ => None,
    }
}

fn verify_token(
    token: &str,
    key: Option<&VerifyingKey>,
) -> Result<VerifiedLicense, LicenseError> {
    let key = key.ok_or(LicenseError::MissingPublicKey)?;
    let (payload_b64, sig_b64) = token.split_once('.').ok_or(LicenseError::InvalidFormat)?;
    let payload_bytes = base64::Engine::decode(
        &base64::engine::general_purpose::STANDARD,
        payload_b64,
    )?;
    let sig_bytes = base64::Engine::decode(
        &base64::engine::general_purpose::STANDARD,
        sig_b64,
    )?;
    let sig_arr: [u8; 64] = sig_bytes
        .try_into()
        .map_err(|_| LicenseError::InvalidFormat)?;
    let sig = Signature::from_bytes(&sig_arr);
    key.verify(&payload_bytes, &sig)
        .map_err(|_| LicenseError::BadSignature)?;

    let payload: LicensePayload = serde_json::from_slice(&payload_bytes)?;
    if let Some(end) = payload.not_after {
        if end < Utc::now() {
            return Err(LicenseError::Expired);
        }
    }

    Ok(VerifiedLicense {
        limits: RuntimeLimits {
            max_information_objects: payload.max_information_objects,
            allowed_asdu_type_ids: payload.allowed_asdu_type_ids,
        },
        not_after: payload.not_after,
        customer_id: payload.customer_id,
    })
}

#[cfg(test)]
mod tests {
    use base64::Engine;
    use ed25519_dalek::{Signer, SigningKey};
    use rand::rngs::OsRng;

    use super::*;

    #[test]
    fn signed_license_roundtrip() {
        let mut rng = OsRng;
        let signing_key = SigningKey::generate(&mut rng);
        let verifying_key = signing_key.verifying_key();
        let payload = br#"{"max_information_objects":100,"allowed_asdu_type_ids":[1,3],"not_after":null,"customer_id":null}"#;
        let sig = signing_key.sign(payload);
        let token = format!(
            "{}.{}",
            base64::engine::general_purpose::STANDARD.encode(payload),
            base64::engine::general_purpose::STANDARD.encode(sig.to_bytes()),
        );

        let hex_pk = hex::encode(verifying_key.as_bytes());
        let mgr = LicenseManager::with_public_key_hex(&hex_pk).unwrap();
        mgr.apply_license(&token).unwrap();
        assert_eq!(mgr.runtime_limits().max_information_objects, 100);
        assert!(mgr.asdu_type_allowed(1));
        assert!(!mgr.asdu_type_allowed(9));
    }
}
