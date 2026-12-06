//! Serial transport for an externally prepared PND110 Preloader command loop.

use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serialport::SerialPort;
use sha2::{Digest, Sha256};

const PRELOADER_LEN: usize = 959_772;
const PRELOADER_SHA256: &str = "E207E5523F38307E17FB4EB3C8BFCFF67704195C76BF301E57748FDE30C29A0C";
const DA1_LEN: usize = 0xD44F4;
const DA1_SIG_LEN: usize = 0x114;
const DA_ADDR_PARAM: u32 = 0x0200_0000;

fn digest(data: &[u8]) -> String {
    hex::encode_upper(Sha256::digest(data))
}

fn trace(started: Instant, message: impl std::fmt::Display) {
    eprintln!("[+{:7.3}s] {message}", started.elapsed().as_secs_f64());
}

/// Checks the ROM identity and an externally supplied, complete DA1 image.
/// This function never changes the DA1 bytes.
pub fn verify_inputs(preloader: &[u8], da1: &[u8], helper: &[u8]) -> Result<()> {
    if preloader.len() != PRELOADER_LEN || digest(preloader) != PRELOADER_SHA256 {
        bail!("PND110 Preloader does not match the supported ROM")
    }
    if da1.len() != DA1_LEN || da1.len() > 0x100000 {
        bail!("PND110 DA1 length differs from the supported container")
    }
    if helper.len() < 64 || helper.len() > da1.len() - DA1_SIG_LEN {
        bail!("PND110 helper length does not fit before the DA1 signature")
    }
    if helper[..4] != [0xDF, 0x24, 0x03, 0xD5] || &da1[..helper.len()] != helper {
        bail!("PND110 DA1 does not contain the reviewed AArch64 helper at its entry")
    }
    Ok(())
}

fn echo(port: &mut dyn SerialPort, value: &[u8]) -> Result<()> {
    port.write_all(value)?;
    let mut received = vec![0u8; value.len()];
    port.read_exact(&mut received)?;
    if received != value {
        bail!("PND110 Preloader echo mismatch")
    }
    Ok(())
}

fn status(port: &mut dyn SerialPort) -> Result<()> {
    let mut raw = [0u8; 2];
    port.read_exact(&mut raw)?;
    let value = u16::from_be_bytes(raw);
    if value != 0 {
        bail!("PND110 Preloader status 0x{value:04X}")
    }
    Ok(())
}

/// Requires an existing Preloader command loop on the supplied serial port.
pub fn target_config(port: &mut dyn SerialPort) -> Result<u32> {
    echo(port, &[0xD8])?;
    let mut raw = [0u8; 4];
    port.read_exact(&mut raw)?;
    status(port)?;
    Ok(u32::from_be_bytes(raw))
}

pub fn send_da(port: &mut dyn SerialPort, da1: &[u8], started: Instant) -> Result<u16> {
    trace(started, "D7: command and parameters");
    echo(port, &[0xD7]).context("D7 command echo")?;
    for value in [DA_ADDR_PARAM, u32::try_from(da1.len())?, DA1_SIG_LEN as u32] {
        echo(port, &value.to_be_bytes())
            .with_context(|| format!("D7 parameter 0x{value:08X} echo"))?;
    }
    status(port).context("D7 parameter status")?;
    trace(started, format!("D7: sending 0x{:X} bytes", da1.len()));
    let previous = port.timeout();
    port.set_timeout(Duration::from_secs(20))?;
    let write_result = (|| -> Result<()> {
        let mut sent = 0;
        let mut next_report = 0x10000;
        for chunk in da1.chunks(0x1000) {
            port.write_all(chunk)
                .with_context(|| format!("D7 data write at offset 0x{sent:X}"))?;
            sent += chunk.len();
            if sent >= next_report || sent == da1.len() {
                trace(started, format!("D7: sent 0x{sent:X}/0x{:X}", da1.len()));
                next_report += 0x10000;
            }
        }
        Ok(())
    })();
    let restore_result = port.set_timeout(previous);
    write_result?;
    restore_result?;
    let mut raw = [0u8; 2];
    port.read_exact(&mut raw).context("D7 checksum read")?;
    status(port).context("D7 final status")?;
    let checksum = u16::from_be_bytes(raw);
    trace(started, format!("D7: accepted, checksum 0x{checksum:04X}"));
    Ok(checksum)
}

pub fn jump_da(port: &mut dyn SerialPort, started: Instant) -> Result<()> {
    trace(started, "D5: command");
    echo(port, &[0xD5]).context("D5 command echo")?;
    echo(port, &DA_ADDR_PARAM.to_be_bytes()).context("D5 address echo")?;
    status(port).context("D5 status")?;
    trace(started, "D5: accepted; helper entry follows");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_nonmatching_da1_without_changing_it() {
        let Some(preloader_path) = std::env::var_os("PND110_PRELOADER_PATH") else {
            return;
        };
        let Some(da1_path) = std::env::var_os("PND110_PUBLIC_DA1_PATH") else {
            return;
        };
        let Some(helper_path) = std::env::var_os("PND110_PUBLIC_HELPER_PATH") else {
            return;
        };
        let preloader = std::fs::read(preloader_path).unwrap();
        let da1 = std::fs::read(da1_path).unwrap();
        let helper = std::fs::read(helper_path).unwrap();
        verify_inputs(&preloader, &da1, &helper).unwrap();
        let mut changed = da1.clone();
        changed[0] ^= 1;
        assert!(verify_inputs(&preloader, &changed, &helper).is_err());
        assert_eq!(da1.len(), changed.len());
    }
}
