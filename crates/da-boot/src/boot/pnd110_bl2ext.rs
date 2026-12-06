//! Exact-image, RAM-only BL2_EXT LK read redirection for PND110.
//!
//! The replacement code lives in an unused executable gap of the stock
//! BL2_EXT image. It wraps only the first BL33/LK loader call and intercepts
//! that call's three block reads. Every other `sub_74420` invocation retains
//! its original device path. The LK-only verification-policy field is changed
//! to use the firmware's existing unsigned-LK path. The staged LK partition
//! image must be mapped at BL33-reserved + 0x1000_0000 before BL2_EXT runs.

use anyhow::{Result, bail};
use sha2::{Digest, Sha256};

const BODY_LEN: usize = 0x178A30;
const STOCK_SHA256: &str = "D3D41380359094E73A2179D8CA0A582F8CCBA7285922BB8D0C415796DBEAA394";
const CAVE_START: usize = 0xAAE94;
const CAVE_END: usize = 0xAB000;
const HOOK_START: usize = 0xAAEA0;
const LK_WRAPPER: usize = 0xAAEA0;
const READ_HOOK: usize = 0xAAF10;
// Only the table row whose name pointers resolve to lk, lk_a and lk_b.
// All other 23 verification-policy rows are copied unchanged.
const LK_POLICY_FIELD: usize = 0x1725B8;
const HOOK_SHA256: &str = "77C394174FF13CA1CCF279A226DE14EA55561BEBDB559308CE0067F7F0411142";
const HOOK: &[u8] = include_bytes!("pnd110_bl2ext_hook.bin");

// The first site is app_load_bl33 -> load_image("lk", "lk", ...).
// The other three sites are load_image -> bdev_read. The bytes come from the
// SHA-256-pinned stock BL2_EXT and provide a second guard against layout drift.
const CALLS: [(usize, [u8; 4], usize); 4] = [
    (0xA22C, [0x7D, 0xA8, 0x01, 0x94], LK_WRAPPER),
    (0x744BC, [0x52, 0xBF, 0xFF, 0x97], READ_HOOK),
    (0x7465C, [0xEA, 0xBE, 0xFF, 0x97], READ_HOOK),
    (0x746B4, [0xD4, 0xBE, 0xFF, 0x97], READ_HOOK),
];

fn branch_link(from: usize, to: usize) -> Result<[u8; 4]> {
    let delta = i64::try_from(to)? - i64::try_from(from)?;
    if delta & 3 != 0 || !(-(1 << 27)..(1 << 27)).contains(&delta) {
        bail!("PND110 BL2_EXT branch is unaligned or out of range");
    }
    Ok((0x9400_0000u32 | (((delta >> 2) as u32) & 0x03FF_FFFF)).to_le_bytes())
}

/// Patch only an in-memory copy of the raw BL2_EXT component body.
///
/// The caller is responsible for placing the patched component in the
/// virtual LK partition image. No storage write is performed here. This
/// function either validates every site and patches all of them or leaves
/// `body` unchanged.
pub fn patch_bl2_ext(body: &mut [u8]) -> Result<()> {
    if body.len() != BODY_LEN || hex::encode_upper(Sha256::digest(&*body)) != STOCK_SHA256 {
        bail!("BL2_EXT does not match the supported PND110 image");
    }
    if HOOK.len() != 0xE4
        || hex::encode_upper(Sha256::digest(HOOK)) != HOOK_SHA256
        || !body[CAVE_START..CAVE_END].iter().all(|&b| b == 0)
        || body[LK_POLICY_FIELD..LK_POLICY_FIELD + 4] != [1, 0, 0, 0]
        || HOOK_START + HOOK.len() > CAVE_END
        || !(CAVE_START..CAVE_END).contains(&LK_WRAPPER)
        || !(CAVE_START..CAVE_END).contains(&READ_HOOK)
    {
        bail!("PND110 BL2_EXT hook layout does not fit the code gap");
    }
    let mut replacement = [[0u8; 4]; CALLS.len()];
    for (index, &(at, original, target)) in CALLS.iter().enumerate() {
        if body.get(at..at + 4) != Some(original.as_slice()) {
            bail!("PND110 BL2_EXT callsite at {at:#x} differs from stock");
        }
        replacement[index] = branch_link(at, target)?;
    }

    body[HOOK_START..HOOK_START + HOOK.len()].copy_from_slice(HOOK);
    body[LK_POLICY_FIELD..LK_POLICY_FIELD + 4].fill(0);
    for ((at, _, _), encoded) in CALLS.iter().zip(replacement.iter()) {
        body[*at..*at + 4].copy_from_slice(encoded);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode_branch_link(at: usize, bytes: &[u8]) -> usize {
        let word = u32::from_le_bytes(bytes.try_into().unwrap());
        assert_eq!(word & 0xFC00_0000, 0x9400_0000);
        let displacement = (((word & 0x03FF_FFFF) as i32) << 6) >> 4;
        (at as i64 + displacement as i64) as usize
    }

    #[test]
    fn branch_encoding_reaches_both_cave_entries() {
        for &(at, _, target) in &CALLS {
            let instruction = branch_link(at, target).unwrap();
            assert_eq!(decode_branch_link(at, &instruction), target);
        }
        assert!(branch_link(0, 0x800_0000).is_err());
        assert!(branch_link(1, 4).is_err());
    }

    #[test]
    fn rejected_image_remains_unchanged() {
        let mut image = vec![0xA5; BODY_LEN];
        let original = image.clone();
        assert!(patch_bl2_ext(&mut image).is_err());
        assert_eq!(image, original);
    }

    #[test]
    fn stock_image_changes_only_the_cave_and_four_calls() {
        let Ok(path) = std::env::var("PND110_BL2_EXT_PATH") else {
            return;
        };
        let stock = std::fs::read(path).unwrap();
        let mut patched = stock.clone();
        patch_bl2_ext(&mut patched).unwrap();
        for (at, (&before, &after)) in stock.iter().zip(&patched).enumerate() {
            if before != after {
                assert!(
                    (CAVE_START..CAVE_END).contains(&at)
                        || (LK_POLICY_FIELD..LK_POLICY_FIELD + 4).contains(&at)
                        || CALLS
                            .iter()
                            .any(|(site, _, _)| (*site..*site + 4).contains(&at)),
                    "unexpected byte changed at {at:#x}"
                );
            }
        }
        for &(at, _, target) in &CALLS {
            assert_eq!(decode_branch_link(at, &patched[at..at + 4]), target);
        }
        assert!(patch_bl2_ext(&mut patched).is_err());
    }
}
