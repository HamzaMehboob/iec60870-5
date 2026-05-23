//! FT1.2-style variable frames (balanced link) for CS101 examples over TCP.

use std::io::{self, Read, Write};

pub const START_BYTE: u8 = 0x68;
pub const END_BYTE: u8 = 0x16;

/// Build a balanced-mode variable frame (address + ASDU user data).
pub fn build_balanced_frame(link_addr: u16, control: u8, user_data: &[u8]) -> Vec<u8> {
    let l = 1usize + 2 + user_data.len();
    let mut frame = Vec::with_capacity(6 + user_data.len());
    frame.push(START_BYTE);
    frame.push(l as u8);
    frame.push(l as u8);
    frame.push(START_BYTE);
    frame.push(control);
    frame.extend_from_slice(&link_addr.to_le_bytes());
    frame.extend_from_slice(user_data);
    let checksum: u8 = frame[4..].iter().fold(0u8, |acc, b| acc.wrapping_add(*b));
    frame.push(checksum);
    frame.push(END_BYTE);
    frame
}

pub fn read_balanced_frame<R: Read>(reader: &mut R) -> io::Result<(u8, u16, Vec<u8>)> {
    let mut byte = [0u8; 1];
    loop {
        reader.read_exact(&mut byte)?;
        if byte[0] == START_BYTE {
            break;
        }
    }
    reader.read_exact(&mut byte)?;
    let l = byte[0] as usize;
    reader.read_exact(&mut byte)?;
    if byte[0] != l as u8 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "CS101 length fields do not match",
        ));
    }
    reader.read_exact(&mut byte)?;
    if byte[0] != START_BYTE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "CS101 missing repeated start byte",
        ));
    }

    let mut body = vec![0u8; l + 2];
    reader.read_exact(&mut body)?;
    if body[l + 1] != END_BYTE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "CS101 missing end byte",
        ));
    }

    let control = body[0];
    let link_addr = u16::from_le_bytes([body[1], body[2]]);
    let user_data = body[3..l].to_vec();
    Ok((control, link_addr, user_data))
}

pub fn write_frame<W: Write>(writer: &mut W, frame: &[u8]) -> io::Result<()> {
    writer.write_all(frame)?;
    writer.flush()
}
