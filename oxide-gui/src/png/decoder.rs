//! Complete pure-Rust PNG decoder supporting IHDR, PLTE, tRNS, IDAT, IEND,
//! CRC-32 validation, all 5 scanline filters, standard color types & bit depths,
//! transparency, and Adam7 interlacing.

use std::fmt;

use crate::math::{validate_dimensions, DimensionError};
use crate::png::crc32::crc32_chunk;
use crate::png::inflate::{decompress_zlib, InflateError};
use crate::png::Image;

/// Official 8-byte PNG file signature.
pub const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

/// Maximum compressed IDAT payload accepted to avoid excessive memory usage (~64 MiB).
pub const MAX_COMPRESSED_IDAT_BYTES: usize = 64 * 1024 * 1024;
/// Maximum uncompressed filtered scanline buffer (~68 MiB, covers 16-bit RGBA 4K = 66.36 MB).
pub const MAX_RAW_SCANLINE_BYTES: usize = 68 * 1024 * 1024;

/// PNG color type from IHDR.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorType {
    Grayscale,
    Rgb,
    Indexed,
    GrayscaleAlpha,
    Rgba,
}

impl ColorType {
    fn from_byte(b: u8) -> Option<Self> {
        match b {
            0 => Some(ColorType::Grayscale),
            2 => Some(ColorType::Rgb),
            3 => Some(ColorType::Indexed),
            4 => Some(ColorType::GrayscaleAlpha),
            6 => Some(ColorType::Rgba),
            _ => None,
        }
    }

    /// Number of channels stored per pixel in the raw PNG stream.
    fn channels(self) -> usize {
        match self {
            ColorType::Grayscale | ColorType::Indexed => 1,
            ColorType::GrayscaleAlpha => 2,
            ColorType::Rgb => 3,
            ColorType::Rgba => 4,
        }
    }

    fn valid_bit_depth(self, bit_depth: u8) -> bool {
        match self {
            ColorType::Grayscale => matches!(bit_depth, 1 | 2 | 4 | 8 | 16),
            ColorType::Rgb | ColorType::GrayscaleAlpha | ColorType::Rgba => {
                matches!(bit_depth, 8 | 16)
            }
            ColorType::Indexed => matches!(bit_depth, 1 | 2 | 4 | 8),
        }
    }
}

/// PNG interlacing method.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InterlaceMethod {
    None,
    Adam7,
}

/// Parsed metadata from a PNG `IHDR` chunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PngHeader {
    pub width: u32,
    pub height: u32,
    pub bit_depth: u8,
    pub color_type: ColorType,
    pub interlace: InterlaceMethod,
}

/// Errors produced by PNG decoding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PngError {
    InvalidSignature,
    UnexpectedEof,
    InvalidChunkLength,
    CrcMismatch { chunk_type: [u8; 4] },
    MissingIhdr,
    DuplicateIhdr,
    InvalidIhdr(String),
    Dimension(DimensionError),
    MissingPlte,
    InvalidPlte,
    InvalidTrns,
    MissingIdat,
    NonConsecutiveIdat,
    MissingIend,
    InvalidIend,
    ChunkOrder(String),
    Inflate(InflateError),
    InvalidFilter(u8),
    DecompressedSizeMismatch { expected: usize, actual: usize },
    PaletteIndexOutOfBounds(usize),
    MemoryLimitExceeded,
    Io(String),
}

impl fmt::Display for PngError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PngError::InvalidSignature => write!(f, "invalid PNG file signature"),
            PngError::UnexpectedEof => write!(f, "unexpected end of PNG data"),
            PngError::InvalidChunkLength => write!(f, "PNG chunk length exceeds 2^31-1"),
            PngError::CrcMismatch { chunk_type } => write!(
                f,
                "CRC-32 mismatch in PNG chunk {:?}",
                String::from_utf8_lossy(chunk_type)
            ),
            PngError::MissingIhdr => write!(f, "PNG stream does not begin with IHDR chunk"),
            PngError::DuplicateIhdr => write!(f, "duplicate IHDR chunk"),
            PngError::InvalidIhdr(msg) => write!(f, "invalid IHDR chunk: {}", msg),
            PngError::Dimension(err) => write!(f, "{}", err),
            PngError::MissingPlte => write!(f, "indexed-color PNG is missing required PLTE chunk"),
            PngError::InvalidPlte => write!(f, "invalid PLTE chunk length or placement"),
            PngError::InvalidTrns => write!(f, "invalid tRNS chunk length or placement"),
            PngError::MissingIdat => write!(f, "PNG stream contains no IDAT chunks"),
            PngError::NonConsecutiveIdat => write!(f, "IDAT chunks must be consecutive"),
            PngError::MissingIend => write!(f, "PNG stream is missing IEND terminator chunk"),
            PngError::InvalidIend => write!(f, "IEND chunk must have zero length"),
            PngError::ChunkOrder(msg) => write!(f, "invalid PNG chunk order: {}", msg),
            PngError::Inflate(err) => write!(f, "zlib/DEFLATE error: {}", err),
            PngError::InvalidFilter(b) => write!(f, "invalid PNG scanline filter type: {}", b),
            PngError::DecompressedSizeMismatch { expected, actual } => write!(
                f,
                "decompressed scanline byte count mismatch (expected {}, got {})",
                expected, actual
            ),
            PngError::PaletteIndexOutOfBounds(idx) => {
                write!(
                    f,
                    "indexed pixel references out-of-range palette entry {}",
                    idx
                )
            }
            PngError::MemoryLimitExceeded => write!(f, "PNG exceeds safe memory allocation limit"),
            PngError::Io(msg) => write!(f, "I/O error: {}", msg),
        }
    }
}

impl std::error::Error for PngError {}

impl From<DimensionError> for PngError {
    fn from(value: DimensionError) -> Self {
        PngError::Dimension(value)
    }
}

impl From<InflateError> for PngError {
    fn from(value: InflateError) -> Self {
        PngError::Inflate(value)
    }
}

/// Transparency specification parsed from `tRNS`.
enum Transparency {
    None,
    Grayscale(u16),
    Rgb(u16, u16, u16),
    Palette(Vec<u8>),
}

const ADAM7_X_START: [usize; 7] = [0, 4, 0, 2, 0, 1, 0];
const ADAM7_Y_START: [usize; 7] = [0, 0, 4, 0, 2, 0, 1];
const ADAM7_X_STEP: [usize; 7] = [8, 8, 4, 4, 2, 2, 1];
const ADAM7_Y_STEP: [usize; 7] = [8, 8, 8, 4, 4, 2, 2];

fn pass_dimension(full: usize, start: usize, step: usize) -> usize {
    if full <= start {
        0
    } else {
        (full - start).div_ceil(step)
    }
}

fn row_byte_len(width: usize, bits_per_pixel: usize) -> Option<usize> {
    let bits = width.checked_mul(bits_per_pixel)?;
    bits.checked_add(7).map(|b| b / 8)
}

fn expected_decompressed_size(header: &PngHeader) -> Result<usize, PngError> {
    let bpp_bits = header.color_type.channels() * (header.bit_depth as usize);
    let w = header.width as usize;
    let h = header.height as usize;

    let total = match header.interlace {
        InterlaceMethod::None => {
            let row_bytes = row_byte_len(w, bpp_bits).ok_or(PngError::MemoryLimitExceeded)?;
            let stride = row_bytes
                .checked_add(1)
                .ok_or(PngError::MemoryLimitExceeded)?;
            stride.checked_mul(h).ok_or(PngError::MemoryLimitExceeded)?
        }
        InterlaceMethod::Adam7 => {
            let mut sum = 0usize;
            for pass in 0..7 {
                let pw = pass_dimension(w, ADAM7_X_START[pass], ADAM7_X_STEP[pass]);
                let ph = pass_dimension(h, ADAM7_Y_START[pass], ADAM7_Y_STEP[pass]);
                if pw == 0 || ph == 0 {
                    continue;
                }
                let row_bytes = row_byte_len(pw, bpp_bits).ok_or(PngError::MemoryLimitExceeded)?;
                let stride = row_bytes
                    .checked_add(1)
                    .ok_or(PngError::MemoryLimitExceeded)?;
                let pass_bytes = stride
                    .checked_mul(ph)
                    .ok_or(PngError::MemoryLimitExceeded)?;
                sum = sum
                    .checked_add(pass_bytes)
                    .ok_or(PngError::MemoryLimitExceeded)?;
            }
            sum
        }
    };

    if total > MAX_RAW_SCANLINE_BYTES {
        return Err(PngError::MemoryLimitExceeded);
    }
    Ok(total)
}

fn parse_ihdr(data: &[u8]) -> Result<PngHeader, PngError> {
    if data.len() != 13 {
        return Err(PngError::InvalidIhdr(format!(
            "expected 13 bytes, got {}",
            data.len()
        )));
    }
    let width = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
    let height = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
    let bit_depth = data[8];
    let color_type_byte = data[9];
    let compression = data[10];
    let filter = data[11];
    let interlace_byte = data[12];

    // Enforce resolution limits before doing anything else.
    validate_dimensions(width, height)?;

    let color_type = ColorType::from_byte(color_type_byte).ok_or_else(|| {
        PngError::InvalidIhdr(format!("unsupported color type {}", color_type_byte))
    })?;
    if !color_type.valid_bit_depth(bit_depth) {
        return Err(PngError::InvalidIhdr(format!(
            "invalid bit depth {} for color type {:?}",
            bit_depth, color_type
        )));
    }
    if compression != 0 {
        return Err(PngError::InvalidIhdr(format!(
            "unsupported compression method {}",
            compression
        )));
    }
    if filter != 0 {
        return Err(PngError::InvalidIhdr(format!(
            "unsupported filter method {}",
            filter
        )));
    }
    let interlace = match interlace_byte {
        0 => InterlaceMethod::None,
        1 => InterlaceMethod::Adam7,
        other => {
            return Err(PngError::InvalidIhdr(format!(
                "unsupported interlace method {}",
                other
            )));
        }
    };

    Ok(PngHeader {
        width,
        height,
        bit_depth,
        color_type,
        interlace,
    })
}

fn read_chunk<'a>(data: &'a [u8], pos: &mut usize) -> Result<([u8; 4], &'a [u8]), PngError> {
    let header_end = pos.checked_add(8).ok_or(PngError::UnexpectedEof)?;
    if header_end > data.len() {
        return Err(PngError::UnexpectedEof);
    }
    let length = u32::from_be_bytes([data[*pos], data[*pos + 1], data[*pos + 2], data[*pos + 3]]);
    if length > 0x7FFF_FFFF {
        return Err(PngError::InvalidChunkLength);
    }
    let chunk_type = [
        data[*pos + 4],
        data[*pos + 5],
        data[*pos + 6],
        data[*pos + 7],
    ];
    let payload_start = *pos + 8;
    let payload_end = payload_start
        .checked_add(length as usize)
        .ok_or(PngError::UnexpectedEof)?;
    let crc_end = payload_end.checked_add(4).ok_or(PngError::UnexpectedEof)?;
    if crc_end > data.len() {
        return Err(PngError::UnexpectedEof);
    }
    let payload = &data[payload_start..payload_end];
    let expected_crc = u32::from_be_bytes([
        data[payload_end],
        data[payload_end + 1],
        data[payload_end + 2],
        data[payload_end + 3],
    ]);
    let actual_crc = crc32_chunk(chunk_type, payload);
    if expected_crc != actual_crc {
        return Err(PngError::CrcMismatch { chunk_type });
    }
    *pos = crc_end;
    Ok((chunk_type, payload))
}

/// Validates PNG signature + IHDR chunk (including CRC-32) and returns header metadata
/// without decompressing image pixels.
pub fn inspect_png_header(data: &[u8]) -> Result<PngHeader, PngError> {
    if data.len() < 8 || data[..8] != PNG_SIGNATURE {
        return Err(PngError::InvalidSignature);
    }
    let mut pos = 8;
    let (chunk_type, payload) = read_chunk(data, &mut pos)?;
    if &chunk_type != b"IHDR" {
        return Err(PngError::MissingIhdr);
    }
    parse_ihdr(payload)
}

#[inline]
fn paeth_predictor(a: u8, b: u8, c: u8) -> u8 {
    let a_i = a as i32;
    let b_i = b as i32;
    let c_i = c as i32;
    let p = a_i + b_i - c_i;
    let pa = (p - a_i).abs();
    let pb = (p - b_i).abs();
    let pc = (p - c_i).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

fn unfilter_scanline(
    filter: u8,
    src: &[u8],
    prev: &[u8],
    dst: &mut [u8],
    bpp: usize,
) -> Result<(), PngError> {
    match filter {
        0 => dst.copy_from_slice(src),
        1 => {
            for i in 0..src.len() {
                let left = if i >= bpp { dst[i - bpp] } else { 0 };
                dst[i] = src[i].wrapping_add(left);
            }
        }
        2 => {
            for i in 0..src.len() {
                dst[i] = src[i].wrapping_add(prev[i]);
            }
        }
        3 => {
            for i in 0..src.len() {
                let left = if i >= bpp { dst[i - bpp] as u16 } else { 0 };
                let up = prev[i] as u16;
                let avg = ((left + up) >> 1) as u8;
                dst[i] = src[i].wrapping_add(avg);
            }
        }
        4 => {
            for i in 0..src.len() {
                let a = if i >= bpp { dst[i - bpp] } else { 0 };
                let b = prev[i];
                let c = if i >= bpp { prev[i - bpp] } else { 0 };
                dst[i] = src[i].wrapping_add(paeth_predictor(a, b, c));
            }
        }
        other => return Err(PngError::InvalidFilter(other)),
    }
    Ok(())
}

#[inline]
fn scale_sub_byte_to_u8(val: u8, bit_depth: u8) -> u8 {
    match bit_depth {
        1 => {
            if val != 0 {
                255
            } else {
                0
            }
        }
        2 => val * 85,
        4 => val * 17,
        _ => val,
    }
}

#[inline]
fn read_packed_sample(row: &[u8], pixel_index: usize, bit_depth: u8) -> u8 {
    let samples_per_byte = (8 / bit_depth) as usize;
    let byte = row[pixel_index / samples_per_byte];
    let shift = 8 - bit_depth - ((pixel_index % samples_per_byte) as u8 * bit_depth);
    let mask = (1u8 << bit_depth) - 1;
    (byte >> shift) & mask
}

#[allow(clippy::too_many_arguments)]
fn decode_row_pixels(
    row: &[u8],
    row_width: usize,
    header: &PngHeader,
    palette: Option<&[[u8; 3]]>,
    trns: &Transparency,
    out_rgba: &mut [u8],
    full_width: usize,
    dst_y: usize,
    x_start: usize,
    x_step: usize,
) -> Result<(), PngError> {
    let bd = header.bit_depth;
    for px in 0..row_width {
        let (r, g, b, a) = match header.color_type {
            ColorType::Grayscale => match bd {
                1 | 2 | 4 => {
                    let raw = read_packed_sample(row, px, bd);
                    let gray = scale_sub_byte_to_u8(raw, bd);
                    let alpha = match *trns {
                        Transparency::Grayscale(key) if key == raw as u16 => 0,
                        _ => 255,
                    };
                    (gray, gray, gray, alpha)
                }
                8 => {
                    let raw = row[px];
                    let alpha = match *trns {
                        Transparency::Grayscale(key) if key == raw as u16 => 0,
                        _ => 255,
                    };
                    (raw, raw, raw, alpha)
                }
                16 => {
                    let raw16 = u16::from_be_bytes([row[px * 2], row[px * 2 + 1]]);
                    let gray = (raw16 >> 8) as u8;
                    let alpha = match *trns {
                        Transparency::Grayscale(key) if key == raw16 => 0,
                        _ => 255,
                    };
                    (gray, gray, gray, alpha)
                }
                _ => unreachable!(),
            },
            ColorType::Rgb => match bd {
                8 => {
                    let o = px * 3;
                    let (r, g, b) = (row[o], row[o + 1], row[o + 2]);
                    let alpha = match *trns {
                        Transparency::Rgb(kr, kg, kb)
                            if kr == r as u16 && kg == g as u16 && kb == b as u16 =>
                        {
                            0
                        }
                        _ => 255,
                    };
                    (r, g, b, alpha)
                }
                16 => {
                    let o = px * 6;
                    let r16 = u16::from_be_bytes([row[o], row[o + 1]]);
                    let g16 = u16::from_be_bytes([row[o + 2], row[o + 3]]);
                    let b16 = u16::from_be_bytes([row[o + 4], row[o + 5]]);
                    let alpha = match *trns {
                        Transparency::Rgb(kr, kg, kb) if kr == r16 && kg == g16 && kb == b16 => 0,
                        _ => 255,
                    };
                    ((r16 >> 8) as u8, (g16 >> 8) as u8, (b16 >> 8) as u8, alpha)
                }
                _ => unreachable!(),
            },
            ColorType::Indexed => {
                let pal = palette.ok_or(PngError::MissingPlte)?;
                let idx = if bd == 8 {
                    row[px] as usize
                } else {
                    read_packed_sample(row, px, bd) as usize
                };
                let rgb = *pal.get(idx).ok_or(PngError::PaletteIndexOutOfBounds(idx))?;
                let alpha = match trns {
                    Transparency::Palette(alphas) => alphas.get(idx).copied().unwrap_or(255),
                    _ => 255,
                };
                (rgb[0], rgb[1], rgb[2], alpha)
            }
            ColorType::GrayscaleAlpha => match bd {
                8 => {
                    let o = px * 2;
                    let g = row[o];
                    (g, g, g, row[o + 1])
                }
                16 => {
                    let o = px * 4;
                    let g = row[o];
                    let a = row[o + 2];
                    (g, g, g, a)
                }
                _ => unreachable!(),
            },
            ColorType::Rgba => match bd {
                8 => {
                    let o = px * 4;
                    (row[o], row[o + 1], row[o + 2], row[o + 3])
                }
                16 => {
                    let o = px * 8;
                    (row[o], row[o + 2], row[o + 4], row[o + 6])
                }
                _ => unreachable!(),
            },
        };

        let dst_x = x_start + px * x_step;
        let out_idx = (dst_y * full_width + dst_x) * 4;
        out_rgba[out_idx] = r;
        out_rgba[out_idx + 1] = g;
        out_rgba[out_idx + 2] = b;
        out_rgba[out_idx + 3] = a;
    }
    Ok(())
}

/// Decodes a complete PNG byte stream into an RGBA8 `Image`.
pub fn decode_png(data: &[u8]) -> Result<Image, PngError> {
    if data.len() < 8 || data[..8] != PNG_SIGNATURE {
        return Err(PngError::InvalidSignature);
    }

    let mut pos = 8usize;
    let mut header: Option<PngHeader> = None;
    let mut palette: Option<Vec<[u8; 3]>> = None;
    let mut trns = Transparency::None;
    let mut has_trns = false;
    let mut idat_data: Vec<u8> = Vec::new();
    let mut seen_idat = false;
    let mut ended_idat = false;
    let mut seen_iend = false;

    while pos < data.len() {
        let (chunk_type, payload) = read_chunk(data, &mut pos)?;

        if header.is_none() {
            if &chunk_type != b"IHDR" {
                return Err(PngError::MissingIhdr);
            }
            header = Some(parse_ihdr(payload)?);
            continue;
        }

        if seen_idat && &chunk_type != b"IDAT" {
            ended_idat = true;
        }

        match &chunk_type {
            b"IHDR" => return Err(PngError::DuplicateIhdr),
            b"PLTE" => {
                let h = header.unwrap();
                if palette.is_some()
                    || seen_idat
                    || has_trns
                    || matches!(
                        h.color_type,
                        ColorType::Grayscale | ColorType::GrayscaleAlpha
                    )
                {
                    return Err(PngError::InvalidPlte);
                }
                if payload.is_empty() || payload.len() % 3 != 0 || payload.len() > 256 * 3 {
                    return Err(PngError::InvalidPlte);
                }
                let entries: Vec<[u8; 3]> = payload.as_chunks::<3>().0.to_vec();
                palette = Some(entries);
            }
            b"tRNS" => {
                let h = header.unwrap();
                if has_trns || seen_idat {
                    return Err(PngError::InvalidTrns);
                }
                has_trns = true;
                match h.color_type {
                    ColorType::Grayscale => {
                        if payload.len() != 2 {
                            return Err(PngError::InvalidTrns);
                        }
                        trns =
                            Transparency::Grayscale(u16::from_be_bytes([payload[0], payload[1]]));
                    }
                    ColorType::Rgb => {
                        if payload.len() != 6 {
                            return Err(PngError::InvalidTrns);
                        }
                        trns = Transparency::Rgb(
                            u16::from_be_bytes([payload[0], payload[1]]),
                            u16::from_be_bytes([payload[2], payload[3]]),
                            u16::from_be_bytes([payload[4], payload[5]]),
                        );
                    }
                    ColorType::Indexed => {
                        let Some(ref pal) = palette else {
                            return Err(PngError::InvalidTrns);
                        };
                        if payload.is_empty() || payload.len() > pal.len() {
                            return Err(PngError::InvalidTrns);
                        }
                        trns = Transparency::Palette(payload.to_vec());
                    }
                    ColorType::GrayscaleAlpha | ColorType::Rgba => {
                        return Err(PngError::InvalidTrns);
                    }
                }
            }
            b"IDAT" => {
                if ended_idat {
                    return Err(PngError::NonConsecutiveIdat);
                }
                seen_idat = true;
                let new_len = idat_data
                    .len()
                    .checked_add(payload.len())
                    .ok_or(PngError::MemoryLimitExceeded)?;
                if new_len > MAX_COMPRESSED_IDAT_BYTES {
                    return Err(PngError::MemoryLimitExceeded);
                }
                idat_data.extend_from_slice(payload);
            }
            b"IEND" => {
                if !payload.is_empty() {
                    return Err(PngError::InvalidIend);
                }
                seen_iend = true;
                break;
            }
            _ => {
                // Unknown critical chunk (first byte uppercase bit 5 == 0) must be rejected per spec.
                if (chunk_type[0] & 0x20) == 0 {
                    return Err(PngError::ChunkOrder(format!(
                        "unsupported critical chunk {:?}",
                        String::from_utf8_lossy(&chunk_type)
                    )));
                }
                // Safe to ignore ancillary chunks (CRC already validated above).
            }
        }
    }

    let header = header.ok_or(PngError::MissingIhdr)?;
    if !seen_iend {
        return Err(PngError::MissingIend);
    }
    if !seen_idat || idat_data.is_empty() {
        return Err(PngError::MissingIdat);
    }
    if header.color_type == ColorType::Indexed && palette.is_none() {
        return Err(PngError::MissingPlte);
    }

    // Pre-validate exact expected decompressed byte count BEFORE inflating!
    let expected_raw = expected_decompressed_size(&header)?;
    let raw = decompress_zlib(&idat_data, expected_raw)?;
    // Release compressed IDAT buffer before allocating the final RGBA pixel buffer to lower peak RAM.
    drop(idat_data);
    if raw.len() != expected_raw {
        return Err(PngError::DecompressedSizeMismatch {
            expected: expected_raw,
            actual: raw.len(),
        });
    }

    // Dimensions already validated in parse_ihdr -> safe pixel allocation.
    let pixel_count = validate_dimensions(header.width, header.height)?;
    let mut out_rgba = vec![0u8; pixel_count * 4];

    let bpp_bits = header.color_type.channels() * (header.bit_depth as usize);
    let filter_bpp = bpp_bits.div_ceil(8).max(1);
    let full_w = header.width as usize;
    let full_h = header.height as usize;

    match header.interlace {
        InterlaceMethod::None => {
            let row_bytes = row_byte_len(full_w, bpp_bits).ok_or(PngError::MemoryLimitExceeded)?;
            let mut prev_row = vec![0u8; row_bytes];
            let mut cur_row = vec![0u8; row_bytes];
            let mut offset = 0usize;
            for y in 0..full_h {
                let filter = raw[offset];
                offset += 1;
                let src = &raw[offset..offset + row_bytes];
                offset += row_bytes;
                unfilter_scanline(filter, src, &prev_row, &mut cur_row, filter_bpp)?;
                decode_row_pixels(
                    &cur_row,
                    full_w,
                    &header,
                    palette.as_deref(),
                    &trns,
                    &mut out_rgba,
                    full_w,
                    y,
                    0,
                    1,
                )?;
                std::mem::swap(&mut prev_row, &mut cur_row);
            }
        }
        InterlaceMethod::Adam7 => {
            let mut offset = 0usize;
            for pass in 0..7 {
                let pw = pass_dimension(full_w, ADAM7_X_START[pass], ADAM7_X_STEP[pass]);
                let ph = pass_dimension(full_h, ADAM7_Y_START[pass], ADAM7_Y_STEP[pass]);
                if pw == 0 || ph == 0 {
                    continue;
                }
                let row_bytes = row_byte_len(pw, bpp_bits).ok_or(PngError::MemoryLimitExceeded)?;
                let mut prev_row = vec![0u8; row_bytes];
                let mut cur_row = vec![0u8; row_bytes];
                for py in 0..ph {
                    let filter = raw[offset];
                    offset += 1;
                    let src = &raw[offset..offset + row_bytes];
                    offset += row_bytes;
                    unfilter_scanline(filter, src, &prev_row, &mut cur_row, filter_bpp)?;
                    let dst_y = ADAM7_Y_START[pass] + py * ADAM7_Y_STEP[pass];
                    decode_row_pixels(
                        &cur_row,
                        pw,
                        &header,
                        palette.as_deref(),
                        &trns,
                        &mut out_rgba,
                        full_w,
                        dst_y,
                        ADAM7_X_START[pass],
                        ADAM7_X_STEP[pass],
                    )?;
                    std::mem::swap(&mut prev_row, &mut cur_row);
                }
            }
        }
    }

    drop(raw);
    Ok(Image::from_validated_rgba(
        header.width,
        header.height,
        out_rgba,
        crate::resource::ResourceCategory::DecodedImage,
    ))
}
