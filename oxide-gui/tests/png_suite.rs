//! Exhaustive tests for the native pure-Rust PNG + zlib + DEFLATE decoder,
//! covering all 5 PNG filters, stored/fixed/dynamic Huffman DEFLATE blocks,
//! all color types and standard bit depths, transparency (alpha & tRNS),
//! Adam7 interlacing, nearest/bilinear scaling, real fixture files, and malformed/oversized inputs.

use std::fs;
use std::path::PathBuf;

use oxide_gui::png::crc32::adler32;
use oxide_gui::png::decoder::PNG_SIGNATURE;
use oxide_gui::png::encoder::{write_chunk, zlib_compress_fixed, zlib_compress_stored};
use oxide_gui::png::inflate::decompress_zlib;
use oxide_gui::prelude::*;

// ---- Custom test-only helpers to construct every PNG variant & Dynamic Huffman block ----

struct TestBitWriter {
    out: Vec<u8>,
    buf: u64,
    bits: u32,
}

impl TestBitWriter {
    fn new() -> Self {
        Self {
            out: Vec::new(),
            buf: 0,
            bits: 0,
        }
    }

    fn write_lsb(&mut self, val: u32, count: u32) {
        self.buf |= (val as u64) << self.bits;
        self.bits += count;
        while self.bits >= 8 {
            self.out.push((self.buf & 0xFF) as u8);
            self.buf >>= 8;
            self.bits -= 8;
        }
    }

    fn write_msb(&mut self, code: u32, count: u32) {
        let mut rev = 0u32;
        for i in 0..count {
            if ((code >> (count - 1 - i)) & 1) != 0 {
                rev |= 1 << i;
            }
        }
        self.write_lsb(rev, count);
    }

    fn finish(mut self) -> Vec<u8> {
        if self.bits > 0 {
            self.out.push((self.buf & 0xFF) as u8);
        }
        self.out
    }
}

/// Builds canonical Huffman codes from bit lengths (used to synthesize genuine BTYPE=2 dynamic blocks).
fn canonical_codes(lengths: &[u8]) -> Vec<u32> {
    let mut bl_count = [0u32; 16];
    for &l in lengths {
        if l > 0 {
            bl_count[l as usize] += 1;
        }
    }
    let mut next_code = [0u32; 16];
    let mut code = 0u32;
    for bits in 1..=15 {
        code = (code + bl_count[bits - 1]) << 1;
        next_code[bits] = code;
    }
    let mut codes = vec![0u32; lengths.len()];
    for (i, &l) in lengths.iter().enumerate() {
        if l > 0 {
            codes[i] = next_code[l as usize];
            next_code[l as usize] += 1;
        }
    }
    codes
}

/// Compresses `raw` using a genuine RFC 1951 Dynamic Huffman (`BTYPE=10`) block,
/// exercising code-length Huffman trees AND RLE symbols 16/17/18 + LZ77 back-references!
fn zlib_compress_dynamic(raw: &[u8]) -> Vec<u8> {
    // Use 9-bit flat dynamic literal/length alphabet for 0..286 (using RLE code 16 to compress lengths!)
    // Wait: 257 symbols with length 9 exceeds 2^8=256? 2^9 = 512 >= 258, so assign:
    // symbols 0..=255 -> 9 bits (256 codes), 256 (EOB) -> 9 bits, 257 (len=3) -> 9 bits, 258 (len=4) -> 9 bits
    // Total = 259 codes of length 9 (valid, 259 <= 512, wait: let's make a complete Kraft-sum=1 tree!
    // Complete tree for 258 symbols (0..=257):
    // 254 symbols of length 8 + 4 symbols of length 9? Wait: 254/256 + 4/512 = 512/512 = 1.0 EXACT!)
    let hlit = 258usize; // symbols 0..=257 (includes literal 0..=255, EOB 256, match-len-3 257)
    let hdist = 2usize; // dist 0 (d=1) and dist 1 (d=2), each length 1 => 1/2 + 1/2 = 1.0!

    let mut lit_lens = vec![8u8; hlit];
    lit_lens[254] = 9;
    lit_lens[255] = 9;
    lit_lens[256] = 9;
    lit_lens[257] = 9;
    let dist_lens = vec![1u8; hdist];

    let lit_codes = canonical_codes(&lit_lens);
    let dist_codes = canonical_codes(&dist_lens);

    // Encode combined lengths using code-length symbols {1, 8, 9, 16(repeat prev)}:
    // Code-length alphabet tree (4 symbols -> each 2 bits, Kraft sum = 4 * 1/4 = 1.0):
    // sym 1 -> 2 bits, sym 8 -> 2 bits, sym 9 -> 2 bits, sym 16 -> 2 bits
    let mut cl_lens = [0u8; 19];
    cl_lens[1] = 2;
    cl_lens[8] = 2;
    cl_lens[9] = 2;
    cl_lens[16] = 2;
    let cl_codes = canonical_codes(&cl_lens);

    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let hclen = 18usize; // covers up to index 17 (symbol 1)

    let mut bw = TestBitWriter::new();
    bw.write_lsb(1, 1); // BFINAL = 1
    bw.write_lsb(2, 2); // BTYPE = 10 (dynamic Huffman)
    bw.write_lsb((hlit - 257) as u32, 5);
    bw.write_lsb((hdist - 1) as u32, 5);
    bw.write_lsb((hclen - 4) as u32, 4);
    for &idx in ORDER.iter().take(hclen) {
        bw.write_lsb(cl_lens[idx] as u32, 3);
    }

    // Emit 254 copies of `8` using RLE symbol 16!
    bw.write_msb(cl_codes[8], 2);
    let mut rem = 253usize;
    while rem > 0 {
        if rem >= 3 {
            let chunk = rem.min(6);
            bw.write_msb(cl_codes[16], 2);
            bw.write_lsb((chunk - 3) as u32, 2);
            rem -= chunk;
        } else {
            bw.write_msb(cl_codes[8], 2);
            rem -= 1;
        }
    }
    // Emit 4 copies of `9` (1 literal + 1 repeat of 3 via code 16)
    bw.write_msb(cl_codes[9], 2);
    bw.write_msb(cl_codes[16], 2);
    bw.write_lsb(0, 2); // repeat 3
                        // Emit 2 copies of `1` for distance tree
    bw.write_msb(cl_codes[1], 2);
    bw.write_msb(cl_codes[1], 2);

    // Emit payload using occasional LZ77 back-references (len=3, dist=1) when bytes repeat!
    let mut i = 0;
    while i < raw.len() {
        if i >= 1
            && i + 3 <= raw.len()
            && raw[i] == raw[i - 1]
            && raw[i + 1] == raw[i - 1]
            && raw[i + 2] == raw[i - 1]
        {
            bw.write_msb(lit_codes[257], lit_lens[257] as u32); // length 3
            bw.write_msb(dist_codes[0], dist_lens[0] as u32); // distance 1
            i += 3;
        } else {
            let b = raw[i] as usize;
            bw.write_msb(lit_codes[b], lit_lens[b] as u32);
            i += 1;
        }
    }
    // End of block (256)
    bw.write_msb(lit_codes[256], lit_lens[256] as u32);

    let deflated = bw.finish();
    let mut out = Vec::with_capacity(deflated.len() + 6);
    out.push(0x78);
    out.push(0x9C);
    out.extend_from_slice(&deflated);
    out.extend_from_slice(&adler32(raw).to_be_bytes());
    out
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = a as i32 + b as i32 - c as i32;
    let pa = (p - a as i32).abs();
    let pb = (p - b as i32).abs();
    let pc = (p - c as i32).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

fn apply_filter(filter: u8, row: &[u8], prev: &[u8], bpp: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(row.len() + 1);
    out.push(filter);
    for i in 0..row.len() {
        let a = if i >= bpp { row[i - bpp] } else { 0 };
        let b = prev[i];
        let c = if i >= bpp { prev[i - bpp] } else { 0 };
        let f = match filter {
            0 => row[i],
            1 => row[i].wrapping_sub(a),
            2 => row[i].wrapping_sub(b),
            3 => row[i].wrapping_sub(((a as u16 + b as u16) >> 1) as u8),
            4 => row[i].wrapping_sub(paeth(a, b, c)),
            _ => unreachable!(),
        };
        out.push(f);
    }
    out
}

#[derive(Clone, Copy)]
enum DeflateMode {
    Stored,
    Fixed,
    Dynamic,
}

#[allow(clippy::too_many_arguments)]
fn build_png(
    width: u32,
    height: u32,
    bit_depth: u8,
    color_type: u8,
    interlace: u8,
    plte: Option<&[u8]>,
    trns: Option<&[u8]>,
    raw_scanlines: &[u8],
    deflate_mode: DeflateMode,
    idat_split: usize,
) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&PNG_SIGNATURE);

    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = bit_depth;
    ihdr[9] = color_type;
    ihdr[10] = 0;
    ihdr[11] = 0;
    ihdr[12] = interlace;
    write_chunk(&mut out, *b"IHDR", &ihdr);

    if let Some(p) = plte {
        write_chunk(&mut out, *b"PLTE", p);
    }
    if let Some(t) = trns {
        write_chunk(&mut out, *b"tRNS", t);
    }

    let z = match deflate_mode {
        DeflateMode::Stored => zlib_compress_stored(raw_scanlines),
        DeflateMode::Fixed => zlib_compress_fixed(raw_scanlines),
        DeflateMode::Dynamic => zlib_compress_dynamic(raw_scanlines),
    };

    if idat_split <= 1 {
        write_chunk(&mut out, *b"IDAT", &z);
    } else {
        let chunk_sz = (z.len() / idat_split).max(1);
        for chunk in z.chunks(chunk_sz) {
            write_chunk(&mut out, *b"IDAT", chunk);
        }
    }
    write_chunk(&mut out, *b"IEND", &[]);
    out
}

fn filter_rows(rows: &[Vec<u8>], filter: u8, bpp: usize) -> Vec<u8> {
    let row_len = rows[0].len();
    let mut prev = vec![0u8; row_len];
    let mut raw = Vec::new();
    for r in rows {
        raw.extend_from_slice(&apply_filter(filter, r, &prev, bpp));
        prev = r.clone();
    }
    raw
}

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
}

// ---- Actual Test Cases ----

#[test]
fn deflate_stored_fixed_and_dynamic_huffman_blocks() {
    let mut payload = Vec::new();
    for i in 0..512u32 {
        payload.push((i % 13) as u8);
    }
    payload.extend_from_slice(&[42u8; 64]); // triggers LZ77 repeat runs
    payload.extend_from_slice(b"OxideGUI pure Rust DEFLATE test!");

    let z_stored = zlib_compress_stored(&payload);
    let z_fixed = zlib_compress_fixed(&payload);
    let z_dynamic = zlib_compress_dynamic(&payload);

    assert_eq!(decompress_zlib(&z_stored, payload.len()).unwrap(), payload);
    assert_eq!(decompress_zlib(&z_fixed, payload.len()).unwrap(), payload);
    assert_eq!(decompress_zlib(&z_dynamic, payload.len()).unwrap(), payload);

    // Output limit exceeded catches decompression bombs immediately!
    let err = decompress_zlib(&z_fixed, payload.len() - 1).unwrap_err();
    assert!(matches!(err, InflateError::OutputLimitExceeded { .. }));

    // Corrupted Adler-32 rejected
    let mut bad_adler = z_fixed.clone();
    let last = bad_adler.len() - 1;
    bad_adler[last] ^= 0xFF;
    assert!(matches!(
        decompress_zlib(&bad_adler, payload.len()),
        Err(InflateError::Adler32Mismatch { .. })
    ));

    // Invalid BTYPE=3 rejected
    let bad_btype = vec![0x78, 0x01, 0b0000_0111, 0, 0, 0, 1];
    assert_eq!(
        decompress_zlib(&bad_btype, 64),
        Err(InflateError::InvalidBlockType)
    );
}

#[test]
fn png_all_five_filters_and_all_deflate_block_types() {
    let w = 16u32;
    let h = 12u32;
    let mut rows = Vec::new();
    let mut expected = Vec::new();
    for y in 0..h {
        let mut row = Vec::new();
        for x in 0..w {
            let r = ((x * 17 + y * 9) & 0xFF) as u8;
            let g = ((x * 5 + y * 23) & 0xFF) as u8;
            let b = (((x * 11) ^ (y * 19)) & 0xFF) as u8;
            let a = if (x + y) % 4 == 0 { 128 } else { 255 };
            row.extend_from_slice(&[r, g, b, a]);
            expected.extend_from_slice(&[r, g, b, a]);
        }
        rows.push(row);
    }

    let modes = [
        (0u8, DeflateMode::Stored, 1),
        (1u8, DeflateMode::Fixed, 1),
        (2u8, DeflateMode::Fixed, 3), // also tests multiple IDAT chunks!
        (3u8, DeflateMode::Dynamic, 1),
        (4u8, DeflateMode::Dynamic, 4),
    ];

    for (filter, mode, splits) in modes {
        let raw = filter_rows(&rows, filter, 4);
        let bytes = build_png(w, h, 8, 6, 0, None, None, &raw, mode, splits);
        assert_eq!(inspect_png_dimensions(&bytes).unwrap(), (w, h));
        let img = decode_png(&bytes).unwrap();
        assert_eq!(img.width(), w);
        assert_eq!(img.height(), h);
        assert_eq!(
            img.pixels_rgba(),
            expected.as_slice(),
            "filter {} failed",
            filter
        );
    }
}

#[test]
fn png_all_color_types_bit_depths_and_trns_transparency() {
    // 1) Grayscale 1-bit with tRNS=0 (black becomes transparent, white opaque)
    let raw_g1 = vec![0u8, 0b1010_0000]; // 4 pixels: 1, 0, 1, 0
    let png_g1 = build_png(
        4,
        1,
        1,
        0,
        0,
        None,
        Some(&[0, 0]),
        &raw_g1,
        DeflateMode::Stored,
        1,
    );
    let img_g1 = decode_png(&png_g1).unwrap();
    assert_eq!(
        img_g1.get_pixel(0, 0),
        Some(Color::rgba(255, 255, 255, 255))
    );
    assert_eq!(img_g1.get_pixel(1, 0), Some(Color::rgba(0, 0, 0, 0)));
    assert_eq!(
        img_g1.get_pixel(2, 0),
        Some(Color::rgba(255, 255, 255, 255))
    );
    assert_eq!(img_g1.get_pixel(3, 0), Some(Color::rgba(0, 0, 0, 0)));

    // 2) Grayscale 2-bit (0, 1, 2, 3 -> 0, 85, 170, 255)
    let raw_g2 = vec![0u8, 0b00_01_10_11];
    let png_g2 = build_png(4, 1, 2, 0, 0, None, None, &raw_g2, DeflateMode::Fixed, 1);
    let img_g2 = decode_png(&png_g2).unwrap();
    assert_eq!(img_g2.get_pixel(0, 0), Some(Color::rgb(0, 0, 0)));
    assert_eq!(img_g2.get_pixel(1, 0), Some(Color::rgb(85, 85, 85)));
    assert_eq!(img_g2.get_pixel(2, 0), Some(Color::rgb(170, 170, 170)));
    assert_eq!(img_g2.get_pixel(3, 0), Some(Color::rgb(255, 255, 255)));

    // 3) Grayscale 4-bit (0x0F -> 0, 255)
    let raw_g4 = vec![0u8, 0x0F, 0x5A];
    let png_g4 = build_png(4, 1, 4, 0, 0, None, None, &raw_g4, DeflateMode::Fixed, 1);
    let img_g4 = decode_png(&png_g4).unwrap();
    assert_eq!(img_g4.get_pixel(0, 0), Some(Color::rgb(0, 0, 0)));
    assert_eq!(img_g4.get_pixel(1, 0), Some(Color::rgb(255, 255, 255)));
    assert_eq!(img_g4.get_pixel(2, 0), Some(Color::rgb(85, 85, 85)));
    assert_eq!(img_g4.get_pixel(3, 0), Some(Color::rgb(170, 170, 170)));

    // 4) Grayscale 16-bit + tRNS
    let raw_g16 = vec![0u8, 0x12, 0x34, 0xAB, 0xCD];
    let png_g16 = build_png(
        2,
        1,
        16,
        0,
        0,
        None,
        Some(&[0x12, 0x34]),
        &raw_g16,
        DeflateMode::Stored,
        1,
    );
    let img_g16 = decode_png(&png_g16).unwrap();
    assert_eq!(
        img_g16.get_pixel(0, 0),
        Some(Color::rgba(0x12, 0x12, 0x12, 0))
    );
    assert_eq!(
        img_g16.get_pixel(1, 0),
        Some(Color::rgba(0xAB, 0xAB, 0xAB, 255))
    );

    // 5) RGB 8-bit + tRNS chroma key
    let raw_rgb = vec![0u8, 255, 0, 255, 10, 20, 30];
    let trns_rgb = [0, 255, 0, 0, 0, 255];
    let png_rgb = build_png(
        2,
        1,
        8,
        2,
        0,
        None,
        Some(&trns_rgb),
        &raw_rgb,
        DeflateMode::Fixed,
        1,
    );
    let img_rgb = decode_png(&png_rgb).unwrap();
    assert_eq!(img_rgb.get_pixel(0, 0), Some(Color::rgba(255, 0, 255, 0)));
    assert_eq!(img_rgb.get_pixel(1, 0), Some(Color::rgba(10, 20, 30, 255)));

    // 6) RGB 16-bit
    let raw_rgb16 = vec![0u8, 0xAA, 0x00, 0xBB, 0x11, 0xCC, 0x22];
    let png_rgb16 = build_png(
        1,
        1,
        16,
        2,
        0,
        None,
        None,
        &raw_rgb16,
        DeflateMode::Stored,
        1,
    );
    let img_rgb16 = decode_png(&png_rgb16).unwrap();
    assert_eq!(
        img_rgb16.get_pixel(0, 0),
        Some(Color::rgb(0xAA, 0xBB, 0xCC))
    );

    // 7) Grayscale+Alpha 8-bit & 16-bit
    let raw_ga8 = vec![0u8, 200, 77];
    let png_ga8 = build_png(1, 1, 8, 4, 0, None, None, &raw_ga8, DeflateMode::Stored, 1);
    assert_eq!(
        decode_png(&png_ga8).unwrap().get_pixel(0, 0),
        Some(Color::rgba(200, 200, 200, 77))
    );

    let raw_ga16 = vec![0u8, 0x80, 0x01, 0x40, 0x02];
    let png_ga16 = build_png(
        1,
        1,
        16,
        4,
        0,
        None,
        None,
        &raw_ga16,
        DeflateMode::Stored,
        1,
    );
    assert_eq!(
        decode_png(&png_ga16).unwrap().get_pixel(0, 0),
        Some(Color::rgba(0x80, 0x80, 0x80, 0x40))
    );

    // 8) RGBA 16-bit
    let raw_rgba16 = vec![0u8, 0x11, 0, 0x22, 0, 0x33, 0, 0x44, 0];
    let png_rgba16 = build_png(
        1,
        1,
        16,
        6,
        0,
        None,
        None,
        &raw_rgba16,
        DeflateMode::Stored,
        1,
    );
    assert_eq!(
        decode_png(&png_rgba16).unwrap().get_pixel(0, 0),
        Some(Color::rgba(0x11, 0x22, 0x33, 0x44))
    );

    // 9) Indexed 1, 2, 4, 8-bit with PLTE + tRNS partial alpha!
    let plte = [255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 0];
    let trns_pal = [0u8, 128u8, 255u8]; // Entry 3 defaults to 255 per PNG spec!

    let raw_i8 = vec![0u8, 0, 1, 2, 3];
    let png_i8 = build_png(
        4,
        1,
        8,
        3,
        0,
        Some(&plte),
        Some(&trns_pal),
        &raw_i8,
        DeflateMode::Dynamic,
        1,
    );
    let img_i8 = decode_png(&png_i8).unwrap();
    assert_eq!(img_i8.get_pixel(0, 0), Some(Color::rgba(255, 0, 0, 0)));
    assert_eq!(img_i8.get_pixel(1, 0), Some(Color::rgba(0, 255, 0, 128)));
    assert_eq!(img_i8.get_pixel(2, 0), Some(Color::rgba(0, 0, 255, 255)));
    assert_eq!(img_i8.get_pixel(3, 0), Some(Color::rgba(255, 255, 0, 255)));

    let raw_i4 = vec![0u8, 0x01, 0x23];
    let png_i4 = build_png(
        4,
        1,
        4,
        3,
        0,
        Some(&plte),
        Some(&trns_pal),
        &raw_i4,
        DeflateMode::Fixed,
        1,
    );
    assert_eq!(decode_png(&png_i4).unwrap(), img_i8);

    let raw_i2 = vec![0u8, 0b00_01_10_11];
    let png_i2 = build_png(
        4,
        1,
        2,
        3,
        0,
        Some(&plte),
        Some(&trns_pal),
        &raw_i2,
        DeflateMode::Fixed,
        1,
    );
    assert_eq!(decode_png(&png_i2).unwrap(), img_i8);

    let raw_i1 = vec![0u8, 0b0101_0000];
    let png_i1 = build_png(
        4,
        1,
        1,
        3,
        0,
        Some(&plte[..6]),
        Some(&trns_pal[..2]),
        &raw_i1,
        DeflateMode::Stored,
        1,
    );
    let img_i1 = decode_png(&png_i1).unwrap();
    assert_eq!(img_i1.get_pixel(0, 0), Some(Color::rgba(255, 0, 0, 0)));
    assert_eq!(img_i1.get_pixel(1, 0), Some(Color::rgba(0, 255, 0, 128)));
}

#[test]
fn png_adam7_interlacing_odd_and_1x1_dimensions() {
    const XS: [usize; 7] = [0, 4, 0, 2, 0, 1, 0];
    const YS: [usize; 7] = [0, 0, 4, 0, 2, 0, 1];
    const XSTEP: [usize; 7] = [8, 8, 4, 4, 2, 2, 1];
    const YSTEP: [usize; 7] = [8, 8, 8, 4, 4, 2, 2];

    for (w, h) in [(1usize, 1usize), (3, 5), (7, 9), (17, 13)] {
        let mut expected = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let o = (y * w + x) * 4;
                expected[o] = ((x * 13 + y * 7) & 0xFF) as u8;
                expected[o + 1] = ((x * 29 + y * 3) & 0xFF) as u8;
                expected[o + 2] = ((x * 11 + y * 41) & 0xFF) as u8;
                expected[o + 3] = if (x + y) % 3 == 0 { 90 } else { 255 };
            }
        }

        let mut raw = Vec::new();
        for pass in 0..7 {
            let mut ys = Vec::new();
            let mut y = YS[pass];
            while y < h {
                ys.push(y);
                y += YSTEP[pass];
            }
            let mut xs = Vec::new();
            let mut x = XS[pass];
            while x < w {
                xs.push(x);
                x += XSTEP[pass];
            }
            if xs.is_empty() || ys.is_empty() {
                continue;
            }
            let mut prev = vec![0u8; xs.len() * 4];
            for &py in &ys {
                let mut row = Vec::with_capacity(xs.len() * 4);
                for &px in &xs {
                    let o = (py * w + px) * 4;
                    row.extend_from_slice(&expected[o..o + 4]);
                }
                // Rotate through all 5 filters across passes!
                let flt = (pass as u8) % 5;
                raw.extend_from_slice(&apply_filter(flt, &row, &prev, 4));
                prev = row;
            }
        }

        let bytes = build_png(
            w as u32,
            h as u32,
            8,
            6,
            1,
            None,
            None,
            &raw,
            DeflateMode::Dynamic,
            2,
        );
        let decoded = decode_png(&bytes).unwrap();
        assert_eq!(decoded.width(), w as u32);
        assert_eq!(decoded.height(), h as u32);
        assert_eq!(
            decoded.pixels_rgba(),
            expected.as_slice(),
            "Adam7 {}x{} mismatch",
            w,
            h
        );
    }
}

#[test]
fn png_malformed_corrupted_oversized_and_bomb_rejection() {
    // Valid baseline 2x2 RGBA PNG
    let valid = encode_png(&Image::from_rgba(2, 2, vec![255; 16]).unwrap());
    assert!(decode_png(&valid).is_ok());

    // 1. Bad signature
    let mut bad_sig = valid.clone();
    bad_sig[0] = 0x00;
    assert_eq!(decode_png(&bad_sig), Err(PngError::InvalidSignature));

    // 2. Corrupted CRC-32
    let mut bad_crc = valid.clone();
    bad_crc[29] ^= 0x01; // inside IHDR CRC
    assert!(matches!(
        decode_png(&bad_crc),
        Err(PngError::CrcMismatch { .. })
    ));

    // 3. Truncated stream
    assert_eq!(
        decode_png(&valid[..valid.len() - 5]),
        Err(PngError::UnexpectedEof)
    );
    assert_eq!(decode_png(&valid[..12]), Err(PngError::UnexpectedEof));

    // 4. Oversized landscape (3841x2160) & portrait (2160x3841) & square (3000x3000) & overflow
    for (ow, oh) in [
        (3841u32, 2160u32),
        (2160, 3841),
        (3000, 3000),
        (0, 100),
        (u32::MAX, 2),
    ] {
        let mut fake = Vec::new();
        fake.extend_from_slice(&PNG_SIGNATURE);
        let mut ihdr = [0u8; 13];
        ihdr[0..4].copy_from_slice(&ow.to_be_bytes());
        ihdr[4..8].copy_from_slice(&oh.to_be_bytes());
        ihdr[8] = 8;
        ihdr[9] = 6;
        write_chunk(&mut fake, *b"IHDR", &ihdr);
        write_chunk(&mut fake, *b"IEND", &[]);
        assert!(
            matches!(decode_png(&fake), Err(PngError::Dimension(_))),
            "expected Dimension error for {}x{}",
            ow,
            oh
        );
    }

    // 5. Valid 4K landscape & portrait headers accepted by header inspector without allocating pixels
    for (vw, vh) in [(3840u32, 2160u32), (2160, 3840)] {
        let mut hdr_only = Vec::new();
        hdr_only.extend_from_slice(&PNG_SIGNATURE);
        let mut ihdr = [0u8; 13];
        ihdr[0..4].copy_from_slice(&vw.to_be_bytes());
        ihdr[4..8].copy_from_slice(&vh.to_be_bytes());
        ihdr[8] = 8;
        ihdr[9] = 6;
        write_chunk(&mut hdr_only, *b"IHDR", &ihdr);
        assert_eq!(inspect_png_dimensions(&hdr_only).unwrap(), (vw, vh));
    }

    // 6. Decompression bomb: declares 1x1 (5 raw bytes) but IDAT inflates to 500,000 zeros!
    let huge_zeros = vec![0u8; 500_000];
    let bomb = build_png(
        1,
        1,
        8,
        6,
        0,
        None,
        None,
        &huge_zeros,
        DeflateMode::Fixed,
        1,
    );
    assert!(matches!(
        decode_png(&bomb),
        Err(PngError::Inflate(InflateError::OutputLimitExceeded {
            limit: 5
        }))
    ));

    // 7. Missing PLTE for indexed PNG
    let missing_plte = build_png(
        2,
        1,
        8,
        3,
        0,
        None,
        None,
        &[0, 0, 0],
        DeflateMode::Stored,
        1,
    );
    assert_eq!(decode_png(&missing_plte), Err(PngError::MissingPlte));

    // 8. Out-of-bounds palette index
    let bad_idx = build_png(
        1,
        1,
        8,
        3,
        0,
        Some(&[255, 0, 0]),
        None,
        &[0, 5],
        DeflateMode::Stored,
        1,
    );
    assert_eq!(
        decode_png(&bad_idx),
        Err(PngError::PaletteIndexOutOfBounds(5))
    );

    // 9. Invalid filter byte (filter=5)
    let bad_flt = build_png(
        1,
        1,
        8,
        6,
        0,
        None,
        None,
        &[5, 1, 2, 3, 4],
        DeflateMode::Stored,
        1,
    );
    assert_eq!(decode_png(&bad_flt), Err(PngError::InvalidFilter(5)));
}

#[test]
fn png_transparency_over_gui_and_scaling_modes() {
    // 2x2 image: [Red opaque, Transparent] / [Green 50%, Blue opaque]
    let img = Image::from_rgba(
        2,
        2,
        vec![
            255, 0, 0, 255, 0, 0, 0, 0, // row 0
            0, 255, 0, 128, 0, 0, 255, 255, // row 1
        ],
    )
    .unwrap();

    // Render transparent PNG over yellow GUI background
    let mut fb = Framebuffer::new_filled(10, 10, Color::rgb(255, 255, 0)).unwrap();
    Renderer::new(&mut fb).draw_image_at(&img, Point::new(2, 2));
    assert_eq!(fb.get_pixel(2, 2), Some(Color::rgb(255, 0, 0))); // opaque red
    assert_eq!(fb.get_pixel(3, 2), Some(Color::rgb(255, 255, 0))); // alpha=0 preserves yellow!
    let semi = fb.get_pixel(2, 3).unwrap();
    assert!((semi.r as i32 - 127).abs() <= 2 && semi.g == 255 && semi.b == 0); // 50% green over yellow
    assert_eq!(fb.get_pixel(3, 3), Some(Color::rgb(0, 0, 255))); // opaque blue

    // Nearest vs Bilinear scaling
    let img_bw = Image::from_rgba(2, 1, vec![0, 0, 0, 255, 255, 255, 255, 255]).unwrap();
    let near = img_bw.scale(4, 1, ScaleMode::Nearest).unwrap();
    assert_eq!(near.get_pixel(0, 0), Some(Color::BLACK));
    assert_eq!(near.get_pixel(1, 0), Some(Color::BLACK));
    assert_eq!(near.get_pixel(2, 0), Some(Color::WHITE));
    assert_eq!(near.get_pixel(3, 0), Some(Color::WHITE));

    let bilin = img_bw.scale(4, 1, ScaleMode::Bilinear).unwrap();
    // Middle pixels smoothly interpolate between black and white!
    let p1 = bilin.get_pixel(1, 0).unwrap().r;
    let p2 = bilin.get_pixel(2, 0).unwrap().r;
    assert!(p1 > 0 && p1 < 128 && p2 > 128 && p2 < 255);
}

#[test]
fn disk_png_fixtures_verified() {
    let dir = fixtures_dir();
    fs::create_dir_all(&dir).unwrap();

    // Ensure real fixture files exist on disk covering formats, transparency, Adam7 & malformed data.
    let valid_fixtures: Vec<(&str, Vec<u8>, u32, u32)> = vec![
        (
            "rgb8_filter0_stored.png",
            build_png(
                4,
                2,
                8,
                2,
                0,
                None,
                None,
                &[
                    0, 255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255, 0, 10, 20, 30, 40, 50, 60,
                    70, 80, 90, 100, 110, 120,
                ],
                DeflateMode::Stored,
                1,
            ),
            4,
            2,
        ),
        (
            "rgba8_alpha_paeth_dynamic.png",
            {
                let rows = vec![
                    vec![255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 0],
                    vec![10, 20, 30, 255, 40, 50, 60, 200, 70, 80, 90, 50],
                ];
                build_png(
                    3,
                    2,
                    8,
                    6,
                    0,
                    None,
                    None,
                    &filter_rows(&rows, 4, 4),
                    DeflateMode::Dynamic,
                    2,
                )
            },
            3,
            2,
        ),
        (
            "indexed4_trns.png",
            build_png(
                4,
                2,
                4,
                3,
                0,
                Some(&[255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255]),
                Some(&[0, 128, 255]),
                &[0, 0x01, 0x23, 0, 0x32, 0x10],
                DeflateMode::Fixed,
                1,
            ),
            4,
            2,
        ),
        (
            "gray8_trns.png",
            build_png(
                3,
                1,
                8,
                0,
                0,
                None,
                Some(&[0, 0]),
                &[0, 0, 128, 255],
                DeflateMode::Fixed,
                1,
            ),
            3,
            1,
        ),
        (
            "adam7_rgba_9x7.png",
            {
                // Encode 9x7 Adam7
                let mut raw = Vec::new();
                const XS: [usize; 7] = [0, 4, 0, 2, 0, 1, 0];
                const YS: [usize; 7] = [0, 0, 4, 0, 2, 0, 1];
                const XSTEP: [usize; 7] = [8, 8, 4, 4, 2, 2, 1];
                const YSTEP: [usize; 7] = [8, 8, 8, 4, 4, 2, 2];
                for p in 0..7 {
                    let pw = (9usize.saturating_sub(XS[p])).div_ceil(XSTEP[p]);
                    let ph = (7usize.saturating_sub(YS[p])).div_ceil(YSTEP[p]);
                    if pw == 0 || ph == 0 {
                        continue;
                    }
                    for _ in 0..ph {
                        raw.push(0);
                        raw.extend(std::iter::repeat_n([50u8, 150, 250, 200], pw).flatten());
                    }
                }
                build_png(9, 7, 8, 6, 1, None, None, &raw, DeflateMode::Fixed, 1)
            },
            9,
            7,
        ),
    ];

    for (name, bytes, ew, eh) in valid_fixtures {
        let p = dir.join(name);
        fs::write(&p, &bytes).unwrap();
        let img = decode_png_file(&p).unwrap();
        assert_eq!((img.width(), img.height()), (ew, eh), "fixture {}", name);
    }

    // Malformed fixtures on disk
    let mut bad_crc = encode_png(&Image::from_rgba(2, 2, vec![128; 16]).unwrap());
    let last = bad_crc.len() - 1;
    bad_crc[last] ^= 0x55;
    let p_crc = dir.join("malformed_bad_crc.png");
    fs::write(&p_crc, &bad_crc).unwrap();
    assert!(decode_png_file(&p_crc).is_err());

    let p_trunc = dir.join("malformed_truncated.png");
    fs::write(&p_trunc, &PNG_SIGNATURE[..6]).unwrap();
    assert!(decode_png_file(&p_trunc).is_err());

    let mut oversized = Vec::new();
    oversized.extend_from_slice(&PNG_SIGNATURE);
    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&4096u32.to_be_bytes());
    ihdr[4..8].copy_from_slice(&4096u32.to_be_bytes());
    ihdr[8] = 8;
    ihdr[9] = 6;
    write_chunk(&mut oversized, *b"IHDR", &ihdr);
    write_chunk(&mut oversized, *b"IEND", &[]);
    let p_over = dir.join("malformed_oversized_4096x4096.png");
    fs::write(&p_over, &oversized).unwrap();
    assert!(matches!(
        decode_png_file(&p_over),
        Err(PngError::Dimension(DimensionError::ExceedsLimit { .. }))
    ));
}

#[test]
fn png_malformed_chunk_ordering_lengths_and_critical_chunks() {
    let valid_ihdr = {
        let mut ihdr = [0u8; 13];
        ihdr[0..4].copy_from_slice(&1u32.to_be_bytes());
        ihdr[4..8].copy_from_slice(&1u32.to_be_bytes());
        ihdr[8] = 8;
        ihdr[9] = 6;
        ihdr
    };
    let z = zlib_compress_stored(&[0, 10, 20, 30, 255]);

    // 1. Non-consecutive IDAT chunks rejected.
    let mut non_consec = Vec::new();
    non_consec.extend_from_slice(&PNG_SIGNATURE);
    write_chunk(&mut non_consec, *b"IHDR", &valid_ihdr);
    write_chunk(&mut non_consec, *b"IDAT", &z[..4]);
    write_chunk(&mut non_consec, *b"tEXt", b"Key\0Val");
    write_chunk(&mut non_consec, *b"IDAT", &z[4..]);
    write_chunk(&mut non_consec, *b"IEND", &[]);
    assert_eq!(decode_png(&non_consec), Err(PngError::NonConsecutiveIdat));

    // 2. Duplicate IHDR rejected.
    let mut dup_ihdr = Vec::new();
    dup_ihdr.extend_from_slice(&PNG_SIGNATURE);
    write_chunk(&mut dup_ihdr, *b"IHDR", &valid_ihdr);
    write_chunk(&mut dup_ihdr, *b"IHDR", &valid_ihdr);
    write_chunk(&mut dup_ihdr, *b"IDAT", &z);
    write_chunk(&mut dup_ihdr, *b"IEND", &[]);
    assert_eq!(decode_png(&dup_ihdr), Err(PngError::DuplicateIhdr));

    // 3. Missing IEND rejected.
    let mut no_iend = Vec::new();
    no_iend.extend_from_slice(&PNG_SIGNATURE);
    write_chunk(&mut no_iend, *b"IHDR", &valid_ihdr);
    write_chunk(&mut no_iend, *b"IDAT", &z);
    assert_eq!(decode_png(&no_iend), Err(PngError::MissingIend));

    // 4. Non-empty IEND rejected.
    let mut bad_iend = Vec::new();
    bad_iend.extend_from_slice(&PNG_SIGNATURE);
    write_chunk(&mut bad_iend, *b"IHDR", &valid_ihdr);
    write_chunk(&mut bad_iend, *b"IDAT", &z);
    write_chunk(&mut bad_iend, *b"IEND", &[0]);
    assert_eq!(decode_png(&bad_iend), Err(PngError::InvalidIend));

    // 5. Unknown critical chunk rejected (first letter uppercase).
    let mut crit = Vec::new();
    crit.extend_from_slice(&PNG_SIGNATURE);
    write_chunk(&mut crit, *b"IHDR", &valid_ihdr);
    write_chunk(&mut crit, *b"ABCD", &[1, 2, 3]);
    write_chunk(&mut crit, *b"IDAT", &z);
    write_chunk(&mut crit, *b"IEND", &[]);
    assert!(matches!(decode_png(&crit), Err(PngError::ChunkOrder(_))));

    // 6. Chunk length > 2^31-1 rejected before indexing.
    let mut bad_len = Vec::new();
    bad_len.extend_from_slice(&PNG_SIGNATURE);
    bad_len.extend_from_slice(&0x8000_0000u32.to_be_bytes());
    bad_len.extend_from_slice(b"IHDR");
    assert_eq!(decode_png(&bad_len), Err(PngError::InvalidChunkLength));

    // 7. tRNS on RGBA color type rejected.
    let mut bad_trns = Vec::new();
    bad_trns.extend_from_slice(&PNG_SIGNATURE);
    write_chunk(&mut bad_trns, *b"IHDR", &valid_ihdr);
    write_chunk(&mut bad_trns, *b"tRNS", &[0, 0]);
    write_chunk(&mut bad_trns, *b"IDAT", &z);
    write_chunk(&mut bad_trns, *b"IEND", &[]);
    assert_eq!(decode_png(&bad_trns), Err(PngError::InvalidTrns));
}
