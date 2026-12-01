//! Pure-Rust PNG encoder supporting RGBA8 encoding with PNG scanline filtering
//! and zlib/DEFLATE fixed-Huffman & stored blocks.
//!
//! Used for saving rendered images, generating OxideOS PNG assets on disk, and
//! synthesizing comprehensive PNG test fixtures without any third-party tools.

use crate::png::crc32::{adler32, crc32_chunk};
use crate::png::decoder::PNG_SIGNATURE;
use crate::png::Image;

/// Appends a length-prefixed, CRC-32-protected PNG chunk to `out`.
pub fn write_chunk(out: &mut Vec<u8>, chunk_type: [u8; 4], payload: &[u8]) {
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(&chunk_type);
    out.extend_from_slice(payload);
    let crc = crc32_chunk(chunk_type, payload);
    out.extend_from_slice(&crc.to_be_bytes());
}

/// Wraps raw data in a valid RFC 1950 zlib stream using stored DEFLATE blocks (`BTYPE=00`).
pub fn zlib_compress_stored(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len() + 64);
    // CMF = 0x78 (DEFLATE, 32K window), FLG = 0x01 (FCHECK valid, no dict).
    out.push(0x78);
    out.push(0x01);

    if raw.is_empty() {
        out.push(0x01); // BFINAL=1, BTYPE=00
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(!0u16).to_le_bytes());
    } else {
        let mut offset = 0usize;
        while offset < raw.len() {
            let remaining = raw.len() - offset;
            let chunk_len = remaining.min(65535);
            let is_final = offset + chunk_len == raw.len();
            out.push(if is_final { 0x01 } else { 0x00 });
            let len16 = chunk_len as u16;
            out.extend_from_slice(&len16.to_le_bytes());
            out.extend_from_slice(&(!len16).to_le_bytes());
            out.extend_from_slice(&raw[offset..offset + chunk_len]);
            offset += chunk_len;
        }
    }

    let chk = adler32(raw);
    out.extend_from_slice(&chk.to_be_bytes());
    out
}

/// Bit writer for DEFLATE streams (LSB-first for header/extra bits, MSB-first for Huffman codes).
struct BitWriter {
    out: Vec<u8>,
    bit_buf: u64,
    bit_count: u32,
}

impl BitWriter {
    fn new(capacity: usize) -> Self {
        Self {
            out: Vec::with_capacity(capacity),
            bit_buf: 0,
            bit_count: 0,
        }
    }

    #[inline]
    fn write_bits_lsb(&mut self, value: u32, count: u32) {
        self.bit_buf |= (value as u64) << self.bit_count;
        self.bit_count += count;
        while self.bit_count >= 8 {
            self.out.push((self.bit_buf & 0xFF) as u8);
            self.bit_buf >>= 8;
            self.bit_count -= 8;
        }
    }

    #[inline]
    fn write_huffman_msb(&mut self, code: u16, bits: u32) {
        let mut reversed = 0u32;
        for i in 0..bits {
            if ((code >> (bits - 1 - i)) & 1) != 0 {
                reversed |= 1 << i;
            }
        }
        self.write_bits_lsb(reversed, bits);
    }

    fn finish(mut self) -> Vec<u8> {
        if self.bit_count > 0 {
            self.out.push((self.bit_buf & 0xFF) as u8);
            self.bit_buf = 0;
            self.bit_count = 0;
        }
        self.out
    }
}

#[inline]
fn write_fixed_literal(bw: &mut BitWriter, sym: u16) {
    if sym <= 143 {
        bw.write_huffman_msb(0b0011_0000 + sym, 8);
    } else if sym <= 255 {
        bw.write_huffman_msb(0b1_1001_0000 + (sym - 144), 9);
    } else if sym <= 279 {
        bw.write_huffman_msb(sym - 256, 7);
    } else {
        bw.write_huffman_msb(0b1100_0000 + (sym - 280), 8);
    }
}

/// Compresses `raw` into a valid RFC 1950 zlib stream using a Fixed Huffman (`BTYPE=01`)
/// DEFLATE block with fast RLE/hash-chain LZ77 matching for compact PNG files.
pub fn zlib_compress_fixed(raw: &[u8]) -> Vec<u8> {
    let mut bw = BitWriter::new(raw.len() / 2 + 64);
    bw.write_bits_lsb(1, 1); // BFINAL = 1
    bw.write_bits_lsb(1, 2); // BTYPE = 01 (fixed Huffman)

    // Simple, fast LZ77 compressor using a 3-byte rolling hash table.
    const HASH_SIZE: usize = 1 << 14;
    let mut head = vec![u32::MAX; HASH_SIZE];
    let mut i = 0usize;
    let len = raw.len();

    while i < len {
        let mut best_len = 0usize;
        let mut best_dist = 0usize;

        if i + 3 <= len {
            let h =
                (((raw[i] as usize) << 10) ^ ((raw[i + 1] as usize) << 5) ^ (raw[i + 2] as usize))
                    & (HASH_SIZE - 1);
            let prev = head[h];
            head[h] = i as u32;

            // Check direct 1-byte run-length repeat first (very common in filtered PNGs!).
            if i > 0 && raw[i - 1] == raw[i] {
                let mut r = 0usize;
                let max_r = (len - i).min(258);
                while r < max_r && raw[i + r] == raw[i] {
                    r += 1;
                }
                if r >= 3 {
                    best_len = r;
                    best_dist = 1;
                }
            }

            if prev != u32::MAX && best_len < 258 {
                let p = prev as usize;
                let dist = i - p;
                if (1..=32768).contains(&dist) {
                    let mut m = 0usize;
                    let max_m = (len - i).min(258);
                    while m < max_m && raw[p + m] == raw[i + m] {
                        m += 1;
                    }
                    if m >= 3 && m > best_len {
                        best_len = m;
                        best_dist = dist;
                    }
                }
            }
        }

        if best_len >= 3 {
            emit_fixed_length_distance(&mut bw, best_len, best_dist);
            // Update hash table for skipped positions.
            let end = (i + best_len).min(len.saturating_sub(2));
            for pos in (i + 1)..end {
                let h = (((raw[pos] as usize) << 10)
                    ^ ((raw[pos + 1] as usize) << 5)
                    ^ (raw[pos + 2] as usize))
                    & (HASH_SIZE - 1);
                head[h] = pos as u32;
            }
            i += best_len;
        } else {
            write_fixed_literal(&mut bw, raw[i] as u16);
            i += 1;
        }
    }

    write_fixed_literal(&mut bw, 256); // End of block.
    let deflated = bw.finish();

    let mut out = Vec::with_capacity(deflated.len() + 6);
    out.push(0x78);
    out.push(0x9C); // Standard zlib default-compression header (0x789C % 31 == 0)
    out.extend_from_slice(&deflated);
    out.extend_from_slice(&adler32(raw).to_be_bytes());
    out
}

fn emit_fixed_length_distance(bw: &mut BitWriter, length: usize, distance: usize) {
    const LENGTH_BASE: [usize; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    const LENGTH_EXTRA: [u32; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    const DIST_BASE: [usize; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const DIST_EXTRA: [u32; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
        13, 13,
    ];

    let mut l_idx = 28usize;
    for idx in 0..28 {
        if length < LENGTH_BASE[idx + 1] {
            l_idx = idx;
            break;
        }
    }
    write_fixed_literal(bw, (257 + l_idx) as u16);
    if LENGTH_EXTRA[l_idx] > 0 {
        bw.write_bits_lsb((length - LENGTH_BASE[l_idx]) as u32, LENGTH_EXTRA[l_idx]);
    }

    let mut d_idx = 29usize;
    for idx in 0..29 {
        if distance < DIST_BASE[idx + 1] {
            d_idx = idx;
            break;
        }
    }
    bw.write_huffman_msb(d_idx as u16, 5);
    if DIST_EXTRA[d_idx] > 0 {
        bw.write_bits_lsb((distance - DIST_BASE[d_idx]) as u32, DIST_EXTRA[d_idx]);
    }
}

/// Encodes an RGBA8 `Image` into a compact, valid PNG byte vector (using Sub filtering + Fixed Huffman).
pub fn encode_png(image: &Image) -> Vec<u8> {
    let w = image.width() as usize;
    let h = image.height() as usize;
    let row_bytes = w * 4;
    let mut raw = Vec::with_capacity((row_bytes + 1) * h);
    let pixels = image.pixels_rgba();

    for y in 0..h {
        let row = &pixels[y * row_bytes..(y + 1) * row_bytes];
        raw.push(1); // Filter 1: Sub
        for i in 0..row_bytes {
            let left = if i >= 4 { row[i - 4] } else { 0 };
            raw.push(row[i].wrapping_sub(left));
        }
    }

    let compressed = zlib_compress_fixed(&raw);
    let mut out = Vec::with_capacity(compressed.len() + 64);
    out.extend_from_slice(&PNG_SIGNATURE);

    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&image.width().to_be_bytes());
    ihdr[4..8].copy_from_slice(&image.height().to_be_bytes());
    ihdr[8] = 8; // bit depth 8
    ihdr[9] = 6; // RGBA
    ihdr[10] = 0; // deflate
    ihdr[11] = 0; // adaptive filter
    ihdr[12] = 0; // non-interlaced
    write_chunk(&mut out, *b"IHDR", &ihdr);
    write_chunk(&mut out, *b"IDAT", &compressed);
    write_chunk(&mut out, *b"IEND", &[]);
    out
}
