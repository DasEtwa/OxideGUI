//! Pure-Rust RFC 1950 (zlib) and RFC 1951 (DEFLATE) decompressor.
//!
//! Supports stored (`BTYPE=00`), fixed Huffman (`BTYPE=01`), and dynamic Huffman (`BTYPE=10`)
//! blocks with strict output-size limiting to prevent decompression bombs.

use std::fmt;

use crate::png::crc32::adler32;

/// Errors returned during zlib/DEFLATE decompression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InflateError {
    UnexpectedEof,
    InvalidZlibHeader,
    PresetDictionaryUnsupported,
    InvalidBlockType,
    InvalidStoredLength,
    InvalidHuffmanTree,
    InvalidSymbol,
    InvalidDistance,
    Adler32Mismatch { expected: u32, actual: u32 },
    OutputLimitExceeded { limit: usize },
}

impl fmt::Display for InflateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            InflateError::UnexpectedEof => write!(f, "unexpected end of compressed stream"),
            InflateError::InvalidZlibHeader => write!(f, "invalid zlib header or FCHECK failed"),
            InflateError::PresetDictionaryUnsupported => {
                write!(f, "zlib preset dictionary (FDICT) is not supported in PNG")
            }
            InflateError::InvalidBlockType => write!(f, "invalid DEFLATE block type (BTYPE=3)"),
            InflateError::InvalidStoredLength => {
                write!(f, "stored DEFLATE block LEN/NLEN mismatch")
            }
            InflateError::InvalidHuffmanTree => write!(f, "malformed canonical Huffman tree"),
            InflateError::InvalidSymbol => write!(f, "invalid Huffman symbol in DEFLATE stream"),
            InflateError::InvalidDistance => {
                write!(f, "LZ77 back-reference distance exceeds output history")
            }
            InflateError::Adler32Mismatch { expected, actual } => write!(
                f,
                "zlib Adler-32 checksum mismatch (expected 0x{:08X}, got 0x{:08X})",
                expected, actual
            ),
            InflateError::OutputLimitExceeded { limit } => {
                write!(
                    f,
                    "decompressed output exceeded safety limit ({} bytes)",
                    limit
                )
            }
        }
    }
}

impl std::error::Error for InflateError {}

/// LSB-first bit reader for DEFLATE streams.
struct BitReader<'a> {
    data: &'a [u8],
    byte_pos: usize,
    bit_buf: u64,
    bit_count: u32,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            byte_pos: 0,
            bit_buf: 0,
            bit_count: 0,
        }
    }

    #[inline]
    fn ensure_bits(&mut self, n: u32) -> Result<(), InflateError> {
        while self.bit_count < n {
            if self.byte_pos >= self.data.len() {
                return Err(InflateError::UnexpectedEof);
            }
            self.bit_buf |= (self.data[self.byte_pos] as u64) << self.bit_count;
            self.byte_pos += 1;
            self.bit_count += 8;
        }
        Ok(())
    }

    #[inline]
    fn read_bits(&mut self, n: u32) -> Result<u32, InflateError> {
        if n == 0 {
            return Ok(0);
        }
        self.ensure_bits(n)?;
        let mask = (1u64 << n) - 1;
        let val = (self.bit_buf & mask) as u32;
        self.bit_buf >>= n;
        self.bit_count -= n;
        Ok(val)
    }

    #[inline]
    fn read_bit(&mut self) -> Result<u32, InflateError> {
        self.read_bits(1)
    }

    /// Discards remaining bits in the current partial byte, aligning to the next byte boundary.
    fn align_to_byte(&mut self) {
        let discard = self.bit_count & 7;
        if discard > 0 {
            self.bit_buf >>= discard;
            self.bit_count -= discard;
        }
        // Return unread whole bytes back to byte_pos so direct slice reads work cleanly.
        let buffered_bytes = (self.bit_count / 8) as usize;
        self.byte_pos -= buffered_bytes;
        self.bit_buf = 0;
        self.bit_count = 0;
    }

    fn read_u16_le(&mut self) -> Result<u16, InflateError> {
        self.align_to_byte();
        let end = self
            .byte_pos
            .checked_add(2)
            .ok_or(InflateError::UnexpectedEof)?;
        if end > self.data.len() {
            return Err(InflateError::UnexpectedEof);
        }
        let v = u16::from_le_bytes([self.data[self.byte_pos], self.data[self.byte_pos + 1]]);
        self.byte_pos = end;
        Ok(v)
    }

    fn read_u32_be(&mut self) -> Result<u32, InflateError> {
        self.align_to_byte();
        let end = self
            .byte_pos
            .checked_add(4)
            .ok_or(InflateError::UnexpectedEof)?;
        if end > self.data.len() {
            return Err(InflateError::UnexpectedEof);
        }
        let v = u32::from_be_bytes([
            self.data[self.byte_pos],
            self.data[self.byte_pos + 1],
            self.data[self.byte_pos + 2],
            self.data[self.byte_pos + 3],
        ]);
        self.byte_pos = end;
        Ok(v)
    }

    fn read_bytes(&mut self, len: usize) -> Result<&'a [u8], InflateError> {
        self.align_to_byte();
        let end = self
            .byte_pos
            .checked_add(len)
            .ok_or(InflateError::UnexpectedEof)?;
        if end > self.data.len() {
            return Err(InflateError::UnexpectedEof);
        }
        let slice = &self.data[self.byte_pos..end];
        self.byte_pos = end;
        Ok(slice)
    }
}

const MAX_BITS: usize = 15;

/// Canonical Huffman table supporting up to 15-bit DEFLATE codes.
struct HuffmanTable {
    counts: [u16; MAX_BITS + 1],
    symbols: Vec<u16>,
    max_len: usize,
}

impl HuffmanTable {
    fn from_lengths(lengths: &[u8], allow_empty: bool) -> Result<Self, InflateError> {
        let mut counts = [0u16; MAX_BITS + 1];
        let mut max_len = 0usize;
        let mut total_codes = 0usize;
        for &len in lengths {
            let l = len as usize;
            if l > MAX_BITS {
                return Err(InflateError::InvalidHuffmanTree);
            }
            if l > 0 {
                counts[l] = counts[l]
                    .checked_add(1)
                    .ok_or(InflateError::InvalidHuffmanTree)?;
                max_len = max_len.max(l);
                total_codes += 1;
            }
        }
        if total_codes == 0 {
            if allow_empty {
                return Ok(Self {
                    counts,
                    symbols: Vec::new(),
                    max_len: 0,
                });
            }
            return Err(InflateError::InvalidHuffmanTree);
        }

        // Validate that the tree is not over-subscribed.
        let mut left: i32 = 1;
        for &cnt in counts.iter().skip(1).take(MAX_BITS) {
            left = (left << 1) - (cnt as i32);
            if left < 0 {
                return Err(InflateError::InvalidHuffmanTree);
            }
        }

        // Compute starting offsets for each bit length.
        let mut offsets = [0usize; MAX_BITS + 1];
        let mut acc = 0usize;
        for len in 1..=MAX_BITS {
            offsets[len] = acc;
            acc += counts[len] as usize;
        }

        let mut symbols = vec![0u16; total_codes];
        for (sym, &len) in lengths.iter().enumerate() {
            let l = len as usize;
            if l > 0 {
                symbols[offsets[l]] = sym as u16;
                offsets[l] += 1;
            }
        }

        Ok(Self {
            counts,
            symbols,
            max_len,
        })
    }

    #[inline]
    fn decode(&self, reader: &mut BitReader<'_>) -> Result<u16, InflateError> {
        if self.max_len == 0 {
            return Err(InflateError::InvalidSymbol);
        }
        let mut code: i32 = 0;
        let mut first: i32 = 0;
        let mut index: usize = 0;
        for len in 1..=self.max_len {
            let bit = reader.read_bit()? as i32;
            code = (code << 1) | bit;
            let count = self.counts[len] as i32;
            if code - first < count {
                return Ok(self.symbols[index + (code - first) as usize]);
            }
            index += count as usize;
            first = (first + count) << 1;
        }
        Err(InflateError::InvalidSymbol)
    }
}

fn fixed_tables() -> (HuffmanTable, HuffmanTable) {
    let mut lit_lengths = [0u8; 288];
    for item in lit_lengths.iter_mut().take(144) {
        *item = 8;
    }
    for item in lit_lengths.iter_mut().take(256).skip(144) {
        *item = 9;
    }
    for item in lit_lengths.iter_mut().take(280).skip(256) {
        *item = 7;
    }
    for item in lit_lengths.iter_mut().take(288).skip(280) {
        *item = 8;
    }
    let dist_lengths = [5u8; 32];
    let lit = HuffmanTable::from_lengths(&lit_lengths, false)
        .expect("RFC 1951 fixed literal table is always valid");
    let dist = HuffmanTable::from_lengths(&dist_lengths, false)
        .expect("RFC 1951 fixed distance table is always valid");
    (lit, dist)
}

const LENGTH_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LENGTH_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
const CODE_LEN_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

fn read_dynamic_tables(
    reader: &mut BitReader<'_>,
) -> Result<(HuffmanTable, HuffmanTable), InflateError> {
    let hlit = (reader.read_bits(5)? as usize) + 257;
    let hdist = (reader.read_bits(5)? as usize) + 1;
    let hclen = (reader.read_bits(4)? as usize) + 4;
    if hlit > 286 || hdist > 32 {
        return Err(InflateError::InvalidHuffmanTree);
    }

    let mut cl_lengths = [0u8; 19];
    for &idx in CODE_LEN_ORDER.iter().take(hclen) {
        cl_lengths[idx] = reader.read_bits(3)? as u8;
    }
    let cl_table = HuffmanTable::from_lengths(&cl_lengths, false)?;

    let total = hlit + hdist;
    let mut lengths = Vec::with_capacity(total);
    while lengths.len() < total {
        let sym = cl_table.decode(reader)?;
        match sym {
            0..=15 => lengths.push(sym as u8),
            16 => {
                let Some(&prev) = lengths.last() else {
                    return Err(InflateError::InvalidHuffmanTree);
                };
                let repeat = (reader.read_bits(2)? as usize) + 3;
                if lengths.len() + repeat > total {
                    return Err(InflateError::InvalidHuffmanTree);
                }
                lengths.resize(lengths.len() + repeat, prev);
            }
            17 => {
                let repeat = (reader.read_bits(3)? as usize) + 3;
                if lengths.len() + repeat > total {
                    return Err(InflateError::InvalidHuffmanTree);
                }
                lengths.resize(lengths.len() + repeat, 0);
            }
            18 => {
                let repeat = (reader.read_bits(7)? as usize) + 11;
                if lengths.len() + repeat > total {
                    return Err(InflateError::InvalidHuffmanTree);
                }
                lengths.resize(lengths.len() + repeat, 0);
            }
            _ => return Err(InflateError::InvalidSymbol),
        }
    }

    // End-of-block symbol (256) MUST have a valid code length in the literal/length tree.
    if lengths[256] == 0 {
        return Err(InflateError::InvalidHuffmanTree);
    }

    let lit_table = HuffmanTable::from_lengths(&lengths[..hlit], false)?;
    let dist_table = HuffmanTable::from_lengths(&lengths[hlit..], true)?;
    Ok((lit_table, dist_table))
}

fn inflate_huffman_block(
    reader: &mut BitReader<'_>,
    lit_table: &HuffmanTable,
    dist_table: &HuffmanTable,
    out: &mut Vec<u8>,
    max_output: usize,
) -> Result<(), InflateError> {
    loop {
        let sym = lit_table.decode(reader)?;
        if sym < 256 {
            if out.len() >= max_output {
                return Err(InflateError::OutputLimitExceeded { limit: max_output });
            }
            out.push(sym as u8);
        } else if sym == 256 {
            break;
        } else if sym <= 285 {
            let len_idx = (sym - 257) as usize;
            let extra_len = reader.read_bits(LENGTH_EXTRA[len_idx] as u32)? as usize;
            let length = (LENGTH_BASE[len_idx] as usize) + extra_len;

            let dist_sym = dist_table.decode(reader)? as usize;
            if dist_sym >= 30 {
                return Err(InflateError::InvalidSymbol);
            }
            let extra_dist = reader.read_bits(DIST_EXTRA[dist_sym] as u32)? as usize;
            let distance = (DIST_BASE[dist_sym] as usize) + extra_dist;

            if distance == 0 || distance > out.len() {
                return Err(InflateError::InvalidDistance);
            }
            let new_len = out
                .len()
                .checked_add(length)
                .ok_or(InflateError::OutputLimitExceeded { limit: max_output })?;
            if new_len > max_output {
                return Err(InflateError::OutputLimitExceeded { limit: max_output });
            }

            // Copy byte-by-byte to support overlapping LZ77 runs (distance < length).
            out.reserve(length);
            for _ in 0..length {
                let b = out[out.len() - distance];
                out.push(b);
            }
        } else {
            return Err(InflateError::InvalidSymbol);
        }
    }
    Ok(())
}

/// Decompresses a raw RFC 1951 DEFLATE stream (without zlib header/trailer).
pub fn inflate_raw(input: &[u8], max_output: usize) -> Result<Vec<u8>, InflateError> {
    let mut reader = BitReader::new(input);
    let mut out = Vec::with_capacity(max_output.min(65536));
    inflate_blocks(&mut reader, &mut out, max_output)?;
    Ok(out)
}

fn inflate_blocks(
    reader: &mut BitReader<'_>,
    out: &mut Vec<u8>,
    max_output: usize,
) -> Result<(), InflateError> {
    loop {
        let bfinal = reader.read_bit()?;
        let btype = reader.read_bits(2)?;
        match btype {
            0 => {
                // Stored uncompressed block.
                let len = reader.read_u16_le()?;
                let nlen = reader.read_u16_le()?;
                if len != !nlen {
                    return Err(InflateError::InvalidStoredLength);
                }
                let len_usize = len as usize;
                let new_len = out
                    .len()
                    .checked_add(len_usize)
                    .ok_or(InflateError::OutputLimitExceeded { limit: max_output })?;
                if new_len > max_output {
                    return Err(InflateError::OutputLimitExceeded { limit: max_output });
                }
                let raw = reader.read_bytes(len_usize)?;
                out.extend_from_slice(raw);
            }
            1 => {
                let (lit, dist) = fixed_tables();
                inflate_huffman_block(reader, &lit, &dist, out, max_output)?;
            }
            2 => {
                let (lit, dist) = read_dynamic_tables(reader)?;
                inflate_huffman_block(reader, &lit, &dist, out, max_output)?;
            }
            _ => return Err(InflateError::InvalidBlockType),
        }
        if bfinal != 0 {
            break;
        }
    }
    Ok(())
}

/// Decompresses an RFC 1950 zlib stream, verifying header, FCHECK, and Adler-32 checksum,
/// while strictly bounding output size to `max_output`.
pub fn decompress_zlib(input: &[u8], max_output: usize) -> Result<Vec<u8>, InflateError> {
    if input.len() < 6 {
        return Err(InflateError::UnexpectedEof);
    }
    let cmf = input[0];
    let flg = input[1];

    // Compression method must be 8 (DEFLATE) and CINFO <= 7 (max 32K sliding window).
    if (cmf & 0x0F) != 8 || (cmf >> 4) > 7 {
        return Err(InflateError::InvalidZlibHeader);
    }
    if !(((cmf as u16) << 8) | (flg as u16)).is_multiple_of(31) {
        return Err(InflateError::InvalidZlibHeader);
    }
    if (flg & 0x20) != 0 {
        return Err(InflateError::PresetDictionaryUnsupported);
    }

    let mut reader = BitReader::new(&input[2..]);
    let mut out = Vec::with_capacity(max_output.min(65536));
    inflate_blocks(&mut reader, &mut out, max_output)?;

    let expected_adler = reader.read_u32_be()?;
    let actual_adler = adler32(&out);
    if expected_adler != actual_adler {
        return Err(InflateError::Adler32Mismatch {
            expected: expected_adler,
            actual: actual_adler,
        });
    }
    Ok(out)
}
