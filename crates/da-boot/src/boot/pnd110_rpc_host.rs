//! Host half of the PND110 RAM image upload protocol.
//!
//! The helper must report the bytes it actually wrote and independently hash
//! the complete stage before any storage-read interception is armed.

use std::{
    io::{Read, Write},
    time::Instant,
};

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};

pub const STAGE_ADDR: u32 = 0x6070_0000;
pub const PARTITION_LEN: usize = 0x991000;
pub const CHUNK_LEN: usize = 0x1000;
const HELLO_LEN: usize = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferMode {
    UploadOnly,
    ArmHook,
}

fn frame<const N: usize, P: Read + ?Sized>(port: &mut P, context: &str) -> Result<[u8; N]> {
    let mut bytes = [0u8; N];
    let mut filled = 0;
    while filled < N {
        match port.read(&mut bytes[filled..]) {
            Ok(0) => bail!("{context}: USB stream ended after {filled}/{N} bytes"),
            Ok(count) => filled += count,
            Err(error) => {
                return Err(error).with_context(|| {
                    format!("{context}: USB read stopped after {filled}/{N} bytes")
                });
            }
        }
    }
    Ok(bytes)
}

fn reject_helper_error(magic: &[u8; 4], status: u32) -> Result<()> {
    if magic == b"ERR1" {
        bail!("PND110 helper error 0x{status:08X}")
    }
    Ok(())
}

fn expect_status<P: Read + ?Sized>(port: &mut P, expected: &[u8; 4]) -> Result<()> {
    let response = frame::<8, _>(port, "reading PND110 helper status")?;
    let magic: [u8; 4] = response[..4].try_into()?;
    let status = u32::from_be_bytes(response[4..8].try_into()?);
    reject_helper_error(&magic, status)?;
    if &magic != expected || status != 0 {
        bail!("PND110 helper status mismatch: magic {magic:02X?}, status {status:#x}")
    }
    Ok(())
}

/// Transfer an exact virtual lk.img into the PND110 BL33 staging window.
/// `progress` receives completed blocks; no hook is armed until the digest
/// comparison and GO acknowledgement both succeed.
pub fn transfer<P: Read + Write + ?Sized>(
    port: &mut P,
    image: &[u8],
    mode: TransferMode,
    started: Instant,
) -> Result<()> {
    if image.len() != PARTITION_LEN {
        bail!("PND110 virtual LK image must be exactly 0x{PARTITION_LEN:X} bytes")
    }
    let hello = frame::<HELLO_LEN, _>(port, "reading PND110 helper hello")?;
    if &hello[..4] != b"PND1" {
        bail!("PND110 helper hello magic mismatch: {:02X?}", &hello[..4])
    }
    let version = u32::from_be_bytes(hello[4..8].try_into()?);
    let flags = u32::from_be_bytes(hello[8..12].try_into()?);
    let target = u32::from_be_bytes(hello[12..16].try_into()?);
    let total = u32::from_be_bytes(hello[16..20].try_into()?);
    let chunk = u32::from_be_bytes(hello[20..24].try_into()?);
    if version != 1
        || flags & !1 != 0
        || (mode == TransferMode::ArmHook && flags & 1 == 0)
        || target != STAGE_ADDR
        || total as usize != PARTITION_LEN
        || chunk as usize != CHUNK_LEN
    {
        bail!(
            "unsupported PND110 helper: v{version}, flags {flags:#x}, target {target:#x}, total {total:#x}, chunk {chunk:#x}"
        )
    }
    eprintln!(
        "[+{:7.3}s] RPC: helper ready, mode {:?}, 0x{:X} bytes",
        started.elapsed().as_secs_f64(),
        mode,
        image.len()
    );
    let mut request = [0u8; 16];
    request[..4].copy_from_slice(b"PUT1");
    request[4..8].copy_from_slice(&STAGE_ADDR.to_be_bytes());
    request[8..12].copy_from_slice(&(PARTITION_LEN as u32).to_be_bytes());
    request[12..16].copy_from_slice(&(CHUNK_LEN as u32).to_be_bytes());
    port.write_all(&request)
        .context("writing PND110 upload parameters")?;
    expect_status(port, b"ACK1").context("PND110 upload parameters")?;

    for (sequence, data) in image.chunks_exact(CHUNK_LEN).enumerate() {
        let sequence = u32::try_from(sequence)?;
        let mut header = [0u8; 8];
        header[..4].copy_from_slice(&sequence.to_be_bytes());
        header[4..8].copy_from_slice(&(CHUNK_LEN as u32).to_be_bytes());
        port.write_all(&header)
            .with_context(|| format!("sending PND110 block {sequence} header"))?;
        port.write_all(data)
            .with_context(|| format!("sending PND110 block {sequence} body"))?;
        let response = frame::<8, _>(port, "reading PND110 block echo header")?;
        let magic: [u8; 4] = response[..4].try_into()?;
        if magic == *b"ERR1" {
            let code = u32::from_be_bytes(response[4..8].try_into()?);
            bail!("PND110 helper rejected block {sequence}: code {code:#x}")
        }
        let echoed_sequence = u32::from_be_bytes(response[4..8].try_into()?);
        if magic != *b"ECO1" || echoed_sequence != sequence {
            bail!("PND110 block {sequence} echo header mismatch")
        }
        let echoed_len = u32::from_be_bytes(frame::<4, _>(port, "reading PND110 echo length")?);
        if echoed_len as usize != CHUNK_LEN {
            bail!("PND110 block {sequence} echo header mismatch")
        }
        let echoed_data = frame::<CHUNK_LEN, _>(port, "reading PND110 block echo body")?;
        if echoed_data != data {
            bail!("PND110 RAM write verification failed at block {sequence}")
        }
        if sequence % 128 == 127 || sequence as usize + 1 == PARTITION_LEN / CHUNK_LEN {
            eprintln!(
                "[+{:7.3}s] RPC: verified 0x{:X}/0x{:X} bytes",
                started.elapsed().as_secs_f64(),
                (sequence as usize + 1) * CHUNK_LEN,
                PARTITION_LEN
            );
        }
    }

    let summary = frame::<40, _>(port, "reading PND110 full-image digest")?;
    if &summary[..4] != b"SUM1" {
        bail!(
            "PND110 full-image digest marker mismatch: {:02X?}",
            &summary[..4]
        )
    }
    let hashed_len = u32::from_be_bytes(summary[4..8].try_into()?);
    let digest = Sha256::digest(image);
    if hashed_len as usize != image.len() || summary[8..40] != digest[..] {
        let mut abort = [0u8; 36];
        abort[..4].copy_from_slice(b"ABT1");
        let _ = port.write_all(&abort);
        bail!("PND110 full-image RAM digest mismatch")
    }
    eprintln!(
        "[+{:7.3}s] RPC: device SHA-256 matched {}",
        started.elapsed().as_secs_f64(),
        hex::encode(digest)
    );
    let mut go = [0u8; 36];
    go[..4].copy_from_slice(b"GO1!");
    go[4..].copy_from_slice(&digest);
    port.write_all(&go)
        .context("confirming PND110 full-image digest")?;
    match mode {
        TransferMode::UploadOnly => expect_status(port, b"UPD1")?,
        TransferMode::ArmHook => expect_status(port, b"RDY1")?,
    }
    Ok(())
}
