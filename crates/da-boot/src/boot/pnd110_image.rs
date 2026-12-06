//! Prepare a PND110 LK partition image for RAM boot without changing storage.
//!
//! The first MTK component is the AArch64 LK body. BL2_EXT and later
//! components are copied from the exact stock partition until the in-RAM
//! BL2_EXT hook is applied. Keeping the component size fixed preserves every
//! following header offset in the composite image.

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};

use super::pnd110_bl2ext;

pub const PARTITION_LEN: usize = 0x991000;
pub const LK_HEADER_LEN: usize = 0x200;
pub const LK_BODY_LEN: usize = 0x1D3E10;
pub const BL2_EXT_HEADER_OFFSET: usize = 0x1D4ED0;
pub const BL2_EXT_BODY_OFFSET: usize = BL2_EXT_HEADER_OFFSET + LK_HEADER_LEN;
pub const BL2_EXT_BODY_LEN: usize = 0x178A30;
const STOCK_LK_SHA256: &str = "6ED102B3E0FD869C811C23CEB488B081476D72488191B25D055AB064189088AA";
const MTK_IMAGE_MAGIC: u32 = 0x5888_1688;

fn component<'a>(image: &'a [u8], offset: usize, name: &[u8], len: usize) -> Result<&'a [u8]> {
    let header = image
        .get(offset..offset + LK_HEADER_LEN)
        .context("MTK component header truncated")?;
    if u32::from_le_bytes(header[..4].try_into()?) != MTK_IMAGE_MAGIC
        || u32::from_le_bytes(header[4..8].try_into()?) as usize != len
        || !header[8..40].starts_with(name)
        || header[8 + name.len()] != 0
    {
        bail!("unexpected PND110 MTK component header");
    }
    image
        .get(offset + LK_HEADER_LEN..offset + LK_HEADER_LEN + len)
        .context("MTK component body truncated")
}

pub fn verify_stock_partition(stock: &[u8]) -> Result<()> {
    if stock.len() != PARTITION_LEN || hex::encode_upper(Sha256::digest(stock)) != STOCK_LK_SHA256 {
        bail!("stock LK partition does not match the supported PND110 ROM");
    }
    component(stock, 0, b"lk", LK_BODY_LEN)?;
    component(stock, BL2_EXT_HEADER_OFFSET, b"bl2_ext", BL2_EXT_BODY_LEN)?;
    Ok(())
}

/// Accepts a raw LK body or a same-size LK component/partition image.
/// The custom body must have the exact original length so BL2_EXT's later
/// component scans keep their validated offsets.
pub fn custom_lk_body(custom: &[u8]) -> Result<&[u8]> {
    if custom.len() == LK_BODY_LEN {
        return Ok(custom);
    }
    component(custom, 0, b"lk", LK_BODY_LEN)
}

pub fn virtual_lk_partition(stock: &[u8], custom: &[u8]) -> Result<Vec<u8>> {
    verify_stock_partition(stock)?;
    let body = custom_lk_body(custom)?;
    let mut image = stock.to_vec();
    image[LK_HEADER_LEN..LK_HEADER_LEN + LK_BODY_LEN].copy_from_slice(body);
    Ok(image)
}

/// Builds the complete virtual LK partition to be served from RAM. Only the
/// custom LK body and the exact-image BL2_EXT in-memory hook are changed.
pub fn ram_boot_partition(stock: &[u8], custom: &[u8]) -> Result<Vec<u8>> {
    let mut image = virtual_lk_partition(stock, custom)?;
    let bl2 = image
        .get_mut(BL2_EXT_BODY_OFFSET..BL2_EXT_BODY_OFFSET + BL2_EXT_BODY_LEN)
        .context("BL2_EXT component is truncated")?;
    pnd110_bl2ext::patch_bl2_ext(bl2)?;
    Ok(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_component() -> Vec<u8> {
        let mut image = vec![0u8; LK_HEADER_LEN + LK_BODY_LEN];
        image[..4].copy_from_slice(&MTK_IMAGE_MAGIC.to_le_bytes());
        image[4..8].copy_from_slice(&(LK_BODY_LEN as u32).to_le_bytes());
        image[8..11].copy_from_slice(b"lk\0");
        image[LK_HEADER_LEN..].fill(0xA5);
        image
    }

    #[test]
    fn accepts_only_same_size_lk_component_or_raw_body() {
        let image = synthetic_component();
        assert_eq!(custom_lk_body(&image).unwrap(), &image[LK_HEADER_LEN..]);
        assert_eq!(
            custom_lk_body(&image[LK_HEADER_LEN..]).unwrap(),
            &image[LK_HEADER_LEN..]
        );
        assert!(custom_lk_body(&image[..image.len() - 1]).is_err());
        let mut bad_name = image.clone();
        bad_name[8] = b'x';
        assert!(custom_lk_body(&bad_name).is_err());
    }

    #[test]
    fn exact_stock_partition_preserves_every_other_component() {
        let Ok(path) = std::env::var("PND110_LK_STOCK_PATH") else {
            return;
        };
        let stock = std::fs::read(path).unwrap();
        verify_stock_partition(&stock).unwrap();
        let mut custom_body = stock[LK_HEADER_LEN..LK_HEADER_LEN + LK_BODY_LEN].to_vec();
        custom_body[0x100] ^= 1;
        let virtual_image = virtual_lk_partition(&stock, &custom_body).unwrap();
        assert_eq!(virtual_image.len(), stock.len());
        assert_eq!(&virtual_image[..LK_HEADER_LEN], &stock[..LK_HEADER_LEN]);
        assert_eq!(
            &virtual_image[LK_HEADER_LEN + LK_BODY_LEN..],
            &stock[LK_HEADER_LEN + LK_BODY_LEN..]
        );
        assert_eq!(
            &virtual_image[LK_HEADER_LEN..LK_HEADER_LEN + LK_BODY_LEN],
            &custom_body
        );

        let ram_image = ram_boot_partition(&stock, &custom_body).unwrap();
        assert_eq!(ram_image.len(), stock.len());
        assert_eq!(
            &ram_image[LK_HEADER_LEN..LK_HEADER_LEN + LK_BODY_LEN],
            &custom_body
        );
        assert_ne!(
            &ram_image[BL2_EXT_BODY_OFFSET..BL2_EXT_BODY_OFFSET + BL2_EXT_BODY_LEN],
            &stock[BL2_EXT_BODY_OFFSET..BL2_EXT_BODY_OFFSET + BL2_EXT_BODY_LEN]
        );
    }
}
