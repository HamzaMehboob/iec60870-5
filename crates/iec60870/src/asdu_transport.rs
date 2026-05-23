//! Shared ASDU send path for CS104 connections and CS101 balanced links.

use std::io;

/// Send a complete ASDU buffer (type id + payload) on the underlying link.
pub trait AsduSender {
    fn send_asdu(&mut self, asdu: &[u8]) -> io::Result<()>;
}
