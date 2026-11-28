//! Minimal KTX2 container reader for raw compressed blocks.
//!
//! The renderer accepts embedded KTX2 images when a GLB carries one
//! as its base-colour texture — either directly, or declared as a
//! variant in the material's `extras.kagra_ktx2` (the form
//! `tools/ktx2_variants.py` writes: one raster base colour plus
//! several compressed encodings of it). No transcoding happens
//! here: the bytes are already GPU blocks (BC, ETC2 or ASTC) and the
//! caller uploads whichever variant the device can sample. Basis
//! Universal (`VK_FORMAT_UNDEFINED`) and any supercompression
//! scheme are rejected. There is no transcoder in this crate.
//!
//! Every mip level is kept: a texture uploaded with only level 0
//! shimmers at distance and pays the sampler's worst case, so
//! [`parse_ktx2`] validates and returns the whole chain.

use ktx2::{Format, Header, LevelIndex, Reader};

/// One parsed KTX2 image: raw GPU blocks for **all** mip levels,
/// level 0 first. Each level's bytes are exactly the block payload
/// (padding stripped), sized by the format's block geometry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KtxImage {
    /// Vulkan `VkFormat` value. `0` is never stored.
    pub vk_format: u32,
    pub width: u32,
    pub height: u32,
    /// Uncompressed block bytes per mip level, level 0 first. No
    /// supercompression.
    pub levels: Vec<Vec<u8>>,
}

impl KtxImage {
    /// The compression family this image belongs to.
    pub fn family(&self) -> Option<KtxFamily> {
        family_of(self.vk_format)
    }
}

/// A GPU texture-compression family. The renderer maps each family
/// to the `wgpu::Features` flag a device must expose to sample it;
/// this module stays wgpu-free so non-render builds can use it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum KtxFamily {
    Bc,
    Etc2,
    Astc,
}

/// The family of a Vulkan format number, for the compressed formats
/// [`block_info`] accepts. `None` for anything else.
pub fn family_of(vk_format: u32) -> Option<KtxFamily> {
    use Format as F;
    let format = Format::new(vk_format)?;
    Some(match format {
        F::BC1_RGB_UNORM_BLOCK
        | F::BC1_RGB_SRGB_BLOCK
        | F::BC1_RGBA_UNORM_BLOCK
        | F::BC1_RGBA_SRGB_BLOCK
        | F::BC2_UNORM_BLOCK
        | F::BC2_SRGB_BLOCK
        | F::BC3_UNORM_BLOCK
        | F::BC3_SRGB_BLOCK
        | F::BC7_UNORM_BLOCK
        | F::BC7_SRGB_BLOCK => KtxFamily::Bc,
        F::ETC2_R8G8B8_UNORM_BLOCK
        | F::ETC2_R8G8B8_SRGB_BLOCK
        | F::ETC2_R8G8B8A1_UNORM_BLOCK
        | F::ETC2_R8G8B8A1_SRGB_BLOCK
        | F::ETC2_R8G8B8A8_UNORM_BLOCK
        | F::ETC2_R8G8B8A8_SRGB_BLOCK => KtxFamily::Etc2,
        F::ASTC_4x4_UNORM_BLOCK
        | F::ASTC_4x4_SRGB_BLOCK
        | F::ASTC_5x4_UNORM_BLOCK
        | F::ASTC_5x4_SRGB_BLOCK
        | F::ASTC_5x5_UNORM_BLOCK
        | F::ASTC_5x5_SRGB_BLOCK
        | F::ASTC_6x5_UNORM_BLOCK
        | F::ASTC_6x5_SRGB_BLOCK
        | F::ASTC_6x6_UNORM_BLOCK
        | F::ASTC_6x6_SRGB_BLOCK
        | F::ASTC_8x5_UNORM_BLOCK
        | F::ASTC_8x5_SRGB_BLOCK
        | F::ASTC_8x6_UNORM_BLOCK
        | F::ASTC_8x6_SRGB_BLOCK
        | F::ASTC_8x8_UNORM_BLOCK
        | F::ASTC_8x8_SRGB_BLOCK
        | F::ASTC_10x5_UNORM_BLOCK
        | F::ASTC_10x5_SRGB_BLOCK
        | F::ASTC_10x6_UNORM_BLOCK
        | F::ASTC_10x6_SRGB_BLOCK
        | F::ASTC_10x8_UNORM_BLOCK
        | F::ASTC_10x8_SRGB_BLOCK
        | F::ASTC_10x10_UNORM_BLOCK
        | F::ASTC_10x10_SRGB_BLOCK
        | F::ASTC_12x10_UNORM_BLOCK
        | F::ASTC_12x10_SRGB_BLOCK
        | F::ASTC_12x12_UNORM_BLOCK
        | F::ASTC_12x12_SRGB_BLOCK => KtxFamily::Astc,
        _ => return None,
    })
}

/// The set of compressed variants of one base-colour texture (at
/// most one per format in practice). The renderer picks the variant
/// whose family the device supports; the RGBA decode of the same
/// texture stays on the mesh as the fallback when none fits.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KtxVariants {
    pub images: Vec<KtxImage>,
}

impl KtxVariants {
    pub fn single(image: KtxImage) -> Self {
        KtxVariants {
            images: vec![image],
        }
    }

    pub fn is_empty(&self) -> bool {
        self.images.is_empty()
    }

    pub fn len(&self) -> usize {
        self.images.len()
    }

    /// Add a variant, ignoring a second image of the same format
    /// (the first encoding of a format wins — duplicates would only
    /// waste memory).
    pub fn push(&mut self, image: KtxImage) {
        if self.images.iter().any(|i| i.vk_format == image.vk_format) {
            return;
        }
        self.images.push(image);
    }

    /// Pick the variant to upload on a device: BC first (the
    /// desktop family, and BC7 is the highest-quality encoding we
    /// ship), then ASTC (the phone family), then ETC2. `has` reports
    /// whether the device exposes a family's feature. `None` means
    /// the caller must fall back to the decoded RGBA texture.
    pub fn pick(&self, mut has: impl FnMut(KtxFamily) -> bool) -> Option<&KtxImage> {
        for family in [KtxFamily::Bc, KtxFamily::Astc, KtxFamily::Etc2] {
            if !has(family) {
                continue;
            }
            if let Some(image) = self.images.iter().find(|i| i.family() == Some(family)) {
                return Some(image);
            }
        }
        None
    }
}

pub fn is_ktx2(bytes: &[u8]) -> bool {
    bytes.starts_with(&ktx2::MAGIC)
}

/// Parse a 2D, non-array, non-cubemap KTX2 whose levels are color
/// blocks the shared renderer can sample, keeping **every** mip
/// level.
///
/// Each level is validated against the format's block geometry:
/// level *i* covers `max(1, w >> i)` × `max(1, h >> i)` texels, so
/// its payload must hold the ceil-divided block count. Anything
/// short — a truncated chain, a mis-declared level — is an error,
/// never a silently partial texture.
pub fn parse_ktx2(bytes: &[u8]) -> Result<KtxImage, String> {
    let reader = Reader::new(bytes).map_err(|e| format!("ktx2: {e:?}"))?;
    let header = reader.header();
    if header.supercompression_scheme.is_some() {
        return Err("ktx2 supercompression is not decoded".into());
    }
    let format = header.format.ok_or_else(|| {
        "ktx2 has no Vulkan format; Basis Universal is not transcoded".to_string()
    })?;
    if header.pixel_height == 0
        || header.face_count != 1
        || header.layer_count > 1
        || header.pixel_depth > 1
    {
        return Err("ktx2 arrays, cubemaps, and 3D images are not uploaded".into());
    }
    let (bw, bh, block_bytes) = block_info(format).ok_or_else(|| {
        format!(
            "ktx2 format {} is not a pre-encoded ETC2, ASTC, or BC color block",
            format.value()
        )
    })?;
    let width = header.pixel_width;
    let height = header.pixel_height;
    if !width.is_multiple_of(bw) || !height.is_multiple_of(bh) {
        return Err("ktx2 size is not a whole number of blocks".into());
    }
    if header.level_count == 0 {
        return Err("ktx2 has no level".into());
    }
    let mut levels = Vec::with_capacity(header.level_count as usize);
    for i in 0..header.level_count as usize {
        let level = reader
            .levels()
            .nth(i)
            .ok_or_else(|| format!("ktx2 level {i} missing from the index"))?;
        if level.uncompressed_byte_length != level.data.len() as u64 {
            return Err(format!(
                "ktx2 level {i} declares {} uncompressed bytes for {} stored",
                level.uncompressed_byte_length,
                level.data.len()
            ));
        }
        let w = (width >> i).max(1);
        let h = (height >> i).max(1);
        let need = w.div_ceil(bw) as usize * h.div_ceil(bh) as usize * block_bytes as usize;
        if level.data.len() < need {
            return Err(format!(
                "ktx2 level {i} is shorter than its {w}x{h} block grid"
            ));
        }
        levels.push(level.data[..need].to_vec());
    }
    Ok(KtxImage {
        vk_format: format.value(),
        width,
        height,
        levels,
    })
}

/// Block width, height, and byte size for a color format we will upload.
fn block_info(format: Format) -> Option<(u32, u32, u32)> {
    use Format as F;
    let bc8 = (4, 4, 8);
    let bc16 = (4, 4, 16);
    Some(match format {
        F::BC1_RGB_UNORM_BLOCK
        | F::BC1_RGB_SRGB_BLOCK
        | F::BC1_RGBA_UNORM_BLOCK
        | F::BC1_RGBA_SRGB_BLOCK => bc8,
        F::BC2_UNORM_BLOCK
        | F::BC2_SRGB_BLOCK
        | F::BC3_UNORM_BLOCK
        | F::BC3_SRGB_BLOCK
        | F::BC7_UNORM_BLOCK
        | F::BC7_SRGB_BLOCK => bc16,
        F::ETC2_R8G8B8_UNORM_BLOCK
        | F::ETC2_R8G8B8_SRGB_BLOCK
        | F::ETC2_R8G8B8A1_UNORM_BLOCK
        | F::ETC2_R8G8B8A1_SRGB_BLOCK => bc8,
        F::ETC2_R8G8B8A8_UNORM_BLOCK | F::ETC2_R8G8B8A8_SRGB_BLOCK => bc16,
        F::ASTC_4x4_UNORM_BLOCK | F::ASTC_4x4_SRGB_BLOCK => (4, 4, 16),
        F::ASTC_5x4_UNORM_BLOCK | F::ASTC_5x4_SRGB_BLOCK => (5, 4, 16),
        F::ASTC_5x5_UNORM_BLOCK | F::ASTC_5x5_SRGB_BLOCK => (5, 5, 16),
        F::ASTC_6x5_UNORM_BLOCK | F::ASTC_6x5_SRGB_BLOCK => (6, 5, 16),
        F::ASTC_6x6_UNORM_BLOCK | F::ASTC_6x6_SRGB_BLOCK => (6, 6, 16),
        F::ASTC_8x5_UNORM_BLOCK | F::ASTC_8x5_SRGB_BLOCK => (8, 5, 16),
        F::ASTC_8x6_UNORM_BLOCK | F::ASTC_8x6_SRGB_BLOCK => (8, 6, 16),
        F::ASTC_8x8_UNORM_BLOCK | F::ASTC_8x8_SRGB_BLOCK => (8, 8, 16),
        F::ASTC_10x5_UNORM_BLOCK | F::ASTC_10x5_SRGB_BLOCK => (10, 5, 16),
        F::ASTC_10x6_UNORM_BLOCK | F::ASTC_10x6_SRGB_BLOCK => (10, 6, 16),
        F::ASTC_10x8_UNORM_BLOCK | F::ASTC_10x8_SRGB_BLOCK => (10, 8, 16),
        F::ASTC_10x10_UNORM_BLOCK | F::ASTC_10x10_SRGB_BLOCK => (10, 10, 16),
        F::ASTC_12x10_UNORM_BLOCK | F::ASTC_12x10_SRGB_BLOCK => (12, 10, 16),
        F::ASTC_12x12_UNORM_BLOCK | F::ASTC_12x12_SRGB_BLOCK => (12, 12, 16),
        _ => return None,
    })
}

/// One mip, no supercompression, empty DFD. Tests and fixtures build
/// files with this. The runtime does not encode.
pub fn write_uncompressed_ktx2(
    format: Format,
    width: u32,
    height: u32,
    level0: &[u8],
) -> Result<Vec<u8>, String> {
    write_uncompressed_ktx2_levels(format, width, height, &[level0])
}

/// The whole mip chain, no supercompression, empty DFD. Tests and
/// fixtures build files with this. The runtime does not encode.
///
/// The layout mirrors `tools/ktx2_variants.py`: header (with the
/// DFD index pointing past the level index), one `LevelIndex` per
/// level, the 4-byte DFD stub, then the level payloads
/// smallest-first at 8-byte-aligned offsets — the layout the KTX2
/// spec asks writers to use, and the one [`parse_ktx2`] reads back
/// through the index.
pub fn write_uncompressed_ktx2_levels(
    format: Format,
    width: u32,
    height: u32,
    levels: &[&[u8]],
) -> Result<Vec<u8>, String> {
    let (bw, bh, block_bytes) =
        block_info(format).ok_or_else(|| "unsupported ktx2 format".to_string())?;
    if width == 0 || height == 0 || !width.is_multiple_of(bw) || !height.is_multiple_of(bh) {
        return Err("ktx2 size is not a whole number of blocks".into());
    }
    if levels.is_empty() {
        return Err("ktx2 has no level".into());
    }
    for (i, level) in levels.iter().enumerate() {
        let w = (width >> i).max(1);
        let h = (height >> i).max(1);
        let need = w.div_ceil(bw) as usize * h.div_ceil(bh) as usize * block_bytes as usize;
        if level.len() != need {
            return Err(format!(
                "ktx2 level {i} length does not match the {w}x{h} block grid"
            ));
        }
    }
    let dfd_offset = (Header::LENGTH + LevelIndex::LENGTH * levels.len()) as u32;
    let data_start = dfd_offset as usize + 4;
    // Offsets are assigned smallest-level-first (spec writer order).
    let mut offsets = vec![0usize; levels.len()];
    let mut cursor = data_start;
    for i in (0..levels.len()).rev() {
        cursor = (cursor + 7) & !7;
        offsets[i] = cursor;
        cursor += levels[i].len();
    }
    let header = Header {
        format: Some(format),
        type_size: 1,
        pixel_width: width,
        pixel_height: height,
        pixel_depth: 0,
        layer_count: 0,
        face_count: 1,
        level_count: levels.len() as u32,
        supercompression_scheme: None,
        index: ktx2::Index {
            dfd_byte_offset: dfd_offset,
            dfd_byte_length: 4,
            kvd_byte_offset: 0,
            kvd_byte_length: 0,
            sgd_byte_offset: 0,
            sgd_byte_length: 0,
        },
    };
    let mut out = Vec::with_capacity(cursor);
    out.extend_from_slice(&header.as_bytes());
    for (i, level) in levels.iter().enumerate() {
        let index = LevelIndex {
            byte_offset: offsets[i] as u64,
            byte_length: level.len() as u64,
            uncompressed_byte_length: level.len() as u64,
        };
        out.extend_from_slice(&index.as_bytes());
    }
    out.extend_from_slice(&4u32.to_le_bytes());
    for i in (0..levels.len()).rev() {
        while out.len() < offsets[i] {
            out.push(0);
        }
        out.extend_from_slice(levels[i]);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bc1_red() -> Vec<u8> {
        // color0 = RGB565 red (0xF800 LE), color1 = black, indices select color0.
        write_uncompressed_ktx2(
            Format::BC1_RGBA_SRGB_BLOCK,
            4,
            4,
            &[0x00, 0xF8, 0x00, 0x00, 0, 0, 0, 0],
        )
        .unwrap()
    }

    #[test]
    fn bc1_srgb_red_roundtrips() {
        let bytes = bc1_red();
        let img = parse_ktx2(&bytes).unwrap();
        assert_eq!(img.vk_format, Format::BC1_RGBA_SRGB_BLOCK.value());
        assert_eq!((img.width, img.height), (4, 4));
        assert_eq!(img.levels.len(), 1);
        assert_eq!(img.levels[0].len(), 8);
    }

    #[test]
    fn etc2_and_astc_headers_parse() {
        let etc =
            write_uncompressed_ktx2(Format::ETC2_R8G8B8A8_SRGB_BLOCK, 4, 4, &[0x11; 16]).unwrap();
        let astc =
            write_uncompressed_ktx2(Format::ASTC_4x4_UNORM_BLOCK, 4, 4, &[0x22; 16]).unwrap();
        assert_eq!(
            parse_ktx2(&etc).unwrap().vk_format,
            Format::ETC2_R8G8B8A8_SRGB_BLOCK.value()
        );
        assert_eq!(
            parse_ktx2(&astc).unwrap().vk_format,
            Format::ASTC_4x4_UNORM_BLOCK.value()
        );
    }

    #[test]
    fn basis_and_supercompression_are_rejected() {
        let mut bytes = bc1_red();
        bytes[12..16].copy_from_slice(&0u32.to_le_bytes());
        assert!(parse_ktx2(&bytes).unwrap_err().contains("Basis"));
        let mut zstd = bc1_red();
        zstd[44..48].copy_from_slice(&2u32.to_le_bytes());
        assert!(parse_ktx2(&zstd).unwrap_err().contains("supercompression"));
        let bc4 = write_uncompressed_ktx2(Format::BC4_UNORM_BLOCK, 4, 4, &[0; 8]);
        assert!(bc4.is_err(), "BC4 is not a color block");
    }

    #[test]
    fn all_mip_levels_survive_the_roundtrip() {
        // 16x16 BC7: levels 16, 8, 4, 2, 1 texels -> block payloads
        // 256, 64, 16, 16, 16 bytes (sub-block levels still cost one
        // block). The pre-fix parser kept only level 0.
        let payloads: Vec<Vec<u8>> = [256usize, 64, 16, 16, 16]
            .iter()
            .enumerate()
            .map(|(i, &n)| vec![(i + 1) as u8; n])
            .collect();
        let refs: Vec<&[u8]> = payloads.iter().map(|p| p.as_slice()).collect();
        let bytes = write_uncompressed_ktx2_levels(Format::BC7_SRGB_BLOCK, 16, 16, &refs).unwrap();
        let img = parse_ktx2(&bytes).unwrap();
        assert_eq!(img.levels.len(), 5);
        for (i, want) in payloads.iter().enumerate() {
            assert_eq!(&img.levels[i], want, "level {i}");
        }
    }

    #[test]
    fn a_short_later_level_is_an_error_not_a_partial_texture() {
        let good =
            write_uncompressed_ktx2_levels(Format::BC7_SRGB_BLOCK, 8, 8, &[&[1u8; 64], &[2u8; 16]])
                .unwrap();
        // Corrupt the level-1 index: claim fewer bytes than the
        // 4x4 level's one block needs.
        let mut bad = good.clone();
        let idx1 = Header::LENGTH + LevelIndex::LENGTH;
        bad[idx1 + 8..idx1 + 16].copy_from_slice(&8u64.to_le_bytes());
        bad[idx1 + 16..idx1 + 24].copy_from_slice(&8u64.to_le_bytes());
        assert!(parse_ktx2(&bad).is_err());
    }

    #[test]
    fn family_of_covers_the_three_families() {
        assert_eq!(
            family_of(Format::BC7_SRGB_BLOCK.value()),
            Some(KtxFamily::Bc)
        );
        assert_eq!(
            family_of(Format::ETC2_R8G8B8A8_SRGB_BLOCK.value()),
            Some(KtxFamily::Etc2)
        );
        assert_eq!(
            family_of(Format::ASTC_4x4_SRGB_BLOCK.value()),
            Some(KtxFamily::Astc)
        );
        assert_eq!(
            family_of(Format::ASTC_12x12_UNORM_BLOCK.value()),
            Some(KtxFamily::Astc)
        );
        assert_eq!(family_of(Format::R8G8B8A8_SRGB.value()), None);
    }

    #[test]
    fn pick_prefers_bc_then_astc_and_respects_the_device() {
        let bc7 =
            parse_ktx2(&write_uncompressed_ktx2(Format::BC7_SRGB_BLOCK, 4, 4, &[1u8; 16]).unwrap())
                .unwrap();
        let astc = parse_ktx2(
            &write_uncompressed_ktx2(Format::ASTC_4x4_SRGB_BLOCK, 4, 4, &[2u8; 16]).unwrap(),
        )
        .unwrap();
        let etc2 = parse_ktx2(
            &write_uncompressed_ktx2(Format::ETC2_R8G8B8A8_SRGB_BLOCK, 4, 4, &[3u8; 16]).unwrap(),
        )
        .unwrap();
        let mut set = KtxVariants::default();
        set.push(astc.clone());
        set.push(bc7.clone());
        set.push(etc2.clone());
        // A desktop-class device (BC only) gets BC7.
        let got = set.pick(|f| f == KtxFamily::Bc).unwrap();
        assert_eq!(got.vk_format, bc7.vk_format);
        // A phone-class device (ASTC+ETC2) gets ASTC, not ETC2.
        let got = set
            .pick(|f| matches!(f, KtxFamily::Astc | KtxFamily::Etc2))
            .unwrap();
        assert_eq!(got.vk_format, astc.vk_format);
        // A device with everything still gets BC first.
        let got = set.pick(|_| true).unwrap();
        assert_eq!(got.vk_format, bc7.vk_format);
        // A device with nothing gets nothing: RGBA fallback time.
        assert!(set.pick(|_| false).is_none());
    }

    #[test]
    fn push_dedupes_by_format() {
        let a =
            parse_ktx2(&write_uncompressed_ktx2(Format::BC7_SRGB_BLOCK, 4, 4, &[1u8; 16]).unwrap())
                .unwrap();
        let b =
            parse_ktx2(&write_uncompressed_ktx2(Format::BC7_SRGB_BLOCK, 4, 4, &[9u8; 16]).unwrap())
                .unwrap();
        let mut set = KtxVariants::default();
        set.push(a.clone());
        set.push(b);
        assert_eq!(set.len(), 1);
        assert_eq!(set.images[0], a);
    }
}
