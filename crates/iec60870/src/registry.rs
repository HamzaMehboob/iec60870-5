//! Example registry showing how to enforce point limits against [`crate::LicenseManager`].
//!
//! Wire your real data model through APIs that call [`InformationRegistry::register`].

use crate::LicenseError;
use crate::LicenseManager;

/// Minimal stand-in for an information object address.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct IoAddress {
    pub common_address: u16,
    pub ioa: u32,
}

/// Small in-memory registry enforcing licensed point counts.
#[derive(Debug)]
pub struct InformationRegistry {
    license: std::sync::Arc<LicenseManager>,
    points: Vec<IoAddress>,
}

impl InformationRegistry {
    pub fn new(license: std::sync::Arc<LicenseManager>) -> Self {
        Self {
            license,
            points: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.points.len()
    }

    pub fn register(&mut self, addr: IoAddress) -> Result<(), LicenseError> {
        self.license
            .check_can_add_point(self.points.len() as u32)?;
        self.points.push(addr);
        Ok(())
    }

    pub fn license(&self) -> &std::sync::Arc<LicenseManager> {
        &self.license
    }

    pub fn points(&self) -> &[IoAddress] {
        &self.points
    }
}
