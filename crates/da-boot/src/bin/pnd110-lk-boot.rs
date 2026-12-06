//! PND110 custom LK RAM staging from an externally prepared Preloader session.

use std::{
    collections::HashSet,
    fs,
    io::{ErrorKind, Write},
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use clap::Parser;
use serialport::{SerialPort, SerialPortInfo, SerialPortType};
use sha2::{Digest, Sha256};

#[path = "../boot/pnd110_bl2ext.rs"]
mod pnd110_bl2ext;
#[path = "../boot/pnd110_image.rs"]
mod pnd110_image;
#[path = "../boot/pnd110_rpc_host.rs"]
mod pnd110_rpc_host;
#[path = "../boot/pnd110_transport.rs"]
mod pnd110_transport;

const READ_FIRST_HELPER_SHA256: &str =
    "D54C2D73EDD8CAD7A005F2CC0EB7BEE2A03D24B7A2AC188A5BC51ED6988938D6";
const LOCKED_READ_FIRST_HELPER_SHA256: &str =
    "DE24B1419B2189C9D6FC5E3DFA39C5841CED049DF46273F8146E718FEEE8EDC7";
const NORMAL_CONTINUATION_MARKER: &[u8; 16] = b"PND110-MODE-PASS";
const LOCKED_CONTINUATION_MARKER: &[u8; 16] = b"PND110-AUTH-PASS";
const OUTER_TOKEN: &[u8; 8] = b"FASTBOOT";
const OUTER_REPLY: &[u8; 8] = b"TOOBTSAF";

#[derive(Parser)]
#[command(
    about = "Stage a same-size custom PND110 LK from an already prepared Preloader command loop"
)]
struct Args {
    #[arg(long)]
    preloader: PathBuf,
    #[arg(long)]
    stock_lk: PathBuf,
    #[arg(long)]
    custom_lk: PathBuf,
    /// Complete DA1 image prepared outside this program.
    #[arg(long)]
    da1: PathBuf,
    /// AArch64 helper embedded at the beginning of --da1.
    #[arg(long)]
    helper: PathBuf,
    /// Use the separate helper that patches the locked Preloader body-auth branch in RAM.
    #[arg(long)]
    locked_preloader: bool,
    /// Connect to the prepared Preloader session and perform the RAM transfer.
    #[arg(long)]
    run: bool,
    /// Optional exact serial port; otherwise discover USB VID:PID 22D9:0006.
    #[arg(long)]
    port: Option<String>,
}

fn digest(data: &[u8]) -> String {
    hex::encode_upper(Sha256::digest(data))
}

fn trace(started: Instant, message: impl std::fmt::Display) {
    eprintln!("[+{:7.3}s] {message}", started.elapsed().as_secs_f64());
}

fn read_marker(port: &mut dyn SerialPort, started: Instant, expected: &[u8; 16]) -> Result<()> {
    trace(started, "continuation: waiting for 16-byte helper marker");
    port.set_timeout(Duration::from_millis(250))?;
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut marker = [0u8; 16];
    let mut filled = 0;
    while filled < marker.len() && Instant::now() < deadline {
        match port.read(&mut marker[filled..]) {
            Ok(0) => {}
            Ok(count) => filled += count,
            Err(error) if error.kind() == ErrorKind::TimedOut => {}
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("reading helper marker after {filled}/16 bytes"));
            }
        }
    }
    if filled != marker.len() || &marker != expected {
        bail!("PND110 helper continuation marker missing or different; outer token not sent")
    }
    trace(started, "continuation: helper marker verified");
    Ok(())
}

fn read_outer_reply(port: &mut dyn SerialPort, started: Instant) -> Result<()> {
    port.set_timeout(Duration::from_millis(250))?;
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut stream = Vec::with_capacity(64);
    while stream.len() < 64 && Instant::now() < deadline {
        let mut chunk = [0u8; 16];
        match port.read(&mut chunk) {
            Ok(0) => {}
            Ok(count) => {
                stream.extend_from_slice(&chunk[..count]);
                if stream
                    .windows(OUTER_REPLY.len())
                    .any(|window| window == OUTER_REPLY)
                {
                    trace(started, "outer handoff: acknowledgement verified");
                    return Ok(());
                }
            }
            Err(error) if error.kind() == ErrorKind::TimedOut => {}
            Err(error) => return Err(error).context("reading outer handoff reply"),
        }
    }
    bail!("PND110 outer handoff acknowledgement not received")
}

fn wait_for_port(started: Instant, requested: Option<&str>) -> Result<Box<dyn SerialPort>> {
    trace(
        started,
        "waiting for a prepared PND110 Preloader command session (Ctrl+C to stop)",
    );
    let mut seen_ports = HashSet::new();
    loop {
        let names: Vec<String> = if let Some(name) = requested {
            vec![name.to_owned()]
        } else {
            serialport::available_ports()?
                .into_iter()
                .filter_map(
                    |SerialPortInfo {
                         port_name,
                         port_type,
                     }| {
                        if let SerialPortType::UsbPort(info) = port_type
                            && (info.vid, info.pid) == (0x22D9, 0x0006)
                        {
                            Some(port_name)
                        } else {
                            None
                        }
                    },
                )
                .collect()
        };
        for name in names {
            if seen_ports.insert(name.clone()) {
                trace(
                    started,
                    format!("port: detected {name}; waiting until openable"),
                );
            }
            if let Ok(port) = serialport::new(&name, 921_600)
                .timeout(Duration::from_secs(20))
                .open_native()
            {
                trace(started, format!("port: opened {name}"));
                return Ok(Box::new(port));
            }
        }
        thread::sleep(Duration::from_millis(50));
    }
}

fn main() -> Result<()> {
    let started = Instant::now();
    let args = Args::parse();
    let preloader = fs::read(&args.preloader).context("reading exact PND110 Preloader")?;
    let da1 = fs::read(&args.da1).context("reading externally prepared PND110 DA1")?;
    let helper = fs::read(&args.helper).context("reading PND110 AArch64 helper")?;
    let stock_lk = fs::read(&args.stock_lk).context("reading stock PND110 lk.img")?;
    let custom_lk = fs::read(&args.custom_lk).context("reading custom LK")?;
    let expected_helper = if args.locked_preloader {
        LOCKED_READ_FIRST_HELPER_SHA256
    } else {
        READ_FIRST_HELPER_SHA256
    };
    if digest(&helper) != expected_helper {
        bail!("PND110 helper differs from the reviewed public build")
    }
    pnd110_transport::verify_inputs(&preloader, &da1, &helper)?;
    let image = pnd110_image::ram_boot_partition(&stock_lk, &custom_lk)
        .context("building RAM-only virtual LK partition")?;
    println!(
        "Virtual LK partition: 0x{:X} bytes SHA-256 {}",
        image.len(),
        digest(&image)
    );
    println!(
        "AArch64 helper: 0x{:X} bytes SHA-256 {}",
        helper.len(),
        digest(&helper)
    );
    println!(
        "External DA1: 0x{:X} bytes SHA-256 {}",
        da1.len(),
        digest(&da1)
    );
    if !args.run {
        println!("Prepared offline. Use --run only with an already prepared Preloader session.");
        return Ok(());
    }

    let mut port = wait_for_port(started, args.port.as_deref())?;
    let config = pnd110_transport::target_config(&mut *port)
        .context("checking prepared Preloader D8 command loop")?;
    if config != 5 {
        bail!("PND110 Preloader D8 target_config is {config:#x}, expected 5")
    }
    let checksum = pnd110_transport::send_da(&mut *port, &da1, started)?;
    pnd110_transport::jump_da(&mut *port, started)?;
    pnd110_rpc_host::transfer(
        &mut *port,
        &image,
        pnd110_rpc_host::TransferMode::ArmHook,
        started,
    )?;
    let marker = if args.locked_preloader {
        LOCKED_CONTINUATION_MARKER
    } else {
        NORMAL_CONTINUATION_MARKER
    };
    read_marker(&mut *port, started, marker)?;
    port.write_all(OUTER_TOKEN)
        .context("writing outer handoff token")?;
    read_outer_reply(&mut *port, started)?;
    println!("DA checksum 0x{checksum:04X}; RAM digest verified; handoff acknowledged");
    Ok(())
}
