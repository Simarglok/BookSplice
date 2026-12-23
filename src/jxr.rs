// JPEG XR (ITU-T T.832, "HD Photo") decoder and a small JPEG/PNG encoder, so
// Kindle images can be shown by EPUB readers and browsers. Pure Rust, std
// only, no unsafe; hostile input gives Err, never a panic.
//
// The decoder is a port of Microsoft's jxrlib (image/decode, image/sys),
// which carries this notice:
//
//   New BSD License (BSD)
//
//   Copyright (c) 2009, Microsoft
//   All rights reserved.
//
//   Redistribution and use in source and binary forms, with or without
//   modification, are permitted provided that the following conditions are
//   met:
//
//   * Redistributions of source code must retain the above copyright notice,
//   this list of conditions and the following disclaimer.
//
//   * Redistributions in binary form must reproduce the above copyright
//   notice, this list of conditions and the following disclaimer in the
//   documentation and/or other materials provided with the distribution.
//
//   THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS
//   IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO,
//   THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR
//   PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR
//   CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL,
//   EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO,
//   PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR
//   PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF
//   LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING
//   NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
//   SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
#![allow(
    clippy::needless_range_loop,
    clippy::too_many_arguments,
    clippy::identity_op,
    clippy::erasing_op,
    clippy::collapsible_else_if,
    clippy::collapsible_if,
    clippy::nonminimal_bool
)]

type R<T> = Result<T, String>;

const MAX_PIXELS: u64 = 100_000_000;

// Internal and external color formats.
const Y_ONLY: u32 = 0;
const YUV_420: u32 = 1;
const YUV_422: u32 = 2;
const YUV_444: u32 = 3;
const CMYK: u32 = 4;
const NCOMPONENT: u32 = 6;
const CF_RGB: u32 = 7;

// Bit depths.
const BD_1: u32 = 0;
const BD_8: u32 = 1;
const BD_16: u32 = 2;
const BD_16S: u32 = 3;
const BD_32: u32 = 5;
const BD_32S: u32 = 6;
const BD_32F: u32 = 7;
const BD_1ALT: u32 = 15;

// Subbands.
const SB_ALL: u32 = 0;
const SB_NO_FLEXBITS: u32 = 1;
const SB_NO_HIGHPASS: u32 = 2;
const SB_DC_ONLY: u32 = 3;

const OL_NONE: u32 = 0;
const OL_TWO: u32 = 2;

/// True for a JPEG XR file (TIFF-like container with the "II\xbc" magic).
pub fn is_jxr(d: &[u8]) -> bool {
    d.len() >= 4 && d[0] == b'I' && d[1] == b'I' && d[2] == 0xbc && d[3] <= 1
}

/// Decodes a JPEG XR image and re-encodes it for the web: JPEG (quality ~90)
/// for opaque images, PNG for images with alpha. Returns (bytes, media type).
pub fn to_web(d: &[u8]) -> Result<(Vec<u8>, &'static str), String> {
    let (w, h, ch, px) = decode(d)?;
    if ch == 4 || ch == 2 {
        // Drop the alpha channel when it is fully opaque.
        if px.chunks(ch as usize).all(|p| p[ch as usize - 1] == 255) {
            let rgb: Vec<u8> = px
                .chunks(ch as usize)
                .flat_map(|p| p[..ch as usize - 1].iter().copied())
                .collect();
            return Ok((encode_jpeg(w, h, ch - 1, &rgb, 90)?, "image/jpeg"));
        }
        return Ok((encode_png(w, h, ch, &px)?, "image/png"));
    }
    Ok((encode_jpeg(w, h, ch, &px, 90)?, "image/jpeg"))
}

/// Pixels: width, height, channels (1 gray, 3 RGB, 4 RGBA), 8-bit samples
/// row-major.
pub fn decode(d: &[u8]) -> Result<(u32, u32, u8, Vec<u8>), String> {
    let c = parse_container(d)?;
    let main = decode_stream(c.image)?;
    let (w, h) = (main.w, main.h);
    let mut ch = main.ch;
    let mut px = main.px;
    let mut alpha = main.alpha;
    if alpha.is_none() {
        if let Some(a) = c.alpha {
            let ai = decode_stream(a)?;
            if ai.w != w || ai.h != h {
                return Err("alpha plane size differs from the image".into());
            }
            // The planar alpha codestream is a gray image.
            let mut v = Vec::with_capacity((w * h) as usize);
            for p in ai.px.chunks(ai.ch as usize) {
                v.push(p[0]);
            }
            alpha = Some(v);
        }
    }
    if let Some(a) = alpha {
        let n = (w as usize) * (h as usize);
        if a.len() != n {
            return Err("bad alpha plane".into());
        }
        let mut out = Vec::with_capacity(n * 4);
        for i in 0..n {
            let (r, g, b) = if ch == 1 {
                (px[i], px[i], px[i])
            } else {
                (px[i * 3], px[i * 3 + 1], px[i * 3 + 2])
            };
            let av = a[i];
            if c.premul && av < 255 {
                let un = |v: u8| -> u8 {
                    if av == 0 {
                        0
                    } else {
                        ((v as u32 * 255 + av as u32 / 2) / av as u32).min(255) as u8
                    }
                };
                out.extend_from_slice(&[un(r), un(g), un(b), av]);
            } else {
                out.extend_from_slice(&[r, g, b, av]);
            }
        }
        px = out;
        ch = 4;
    }
    Ok((w, h, ch, px))
}

// ---------------------------------------------------------------------------
// Container (TIFF-like IFD)

struct Container<'a> {
    image: &'a [u8],
    alpha: Option<&'a [u8]>,
    premul: bool,
}

fn parse_container(d: &[u8]) -> R<Container<'_>> {
    if d.starts_with(b"WMPHOTO\0") {
        return Ok(Container {
            image: d,
            alpha: None,
            premul: false,
        });
    }
    if !is_jxr(d) {
        return Err("not a JPEG XR image".into());
    }
    let bad = || "bad JPEG XR container".to_string();
    let rd16 = |o: usize| -> Option<u32> {
        d.get(o..o.checked_add(2)?)
            .map(|b| u16::from_le_bytes([b[0], b[1]]) as u32)
    };
    let rd32 = |o: usize| -> Option<u32> {
        d.get(o..o.checked_add(4)?)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let ifd = rd32(4).ok_or_else(bad)? as usize;
    let n = rd16(ifd).ok_or_else(bad)? as usize;
    let (mut img_off, mut img_len, mut a_off, mut a_len) = (None, None, None, None);
    let mut premul = false;
    for i in 0..n.min(4096) {
        let e = ifd + 2 + 12 * i;
        let (Some(tag), Some(ty), Some(cnt)) = (rd16(e), rd16(e + 2), rd32(e + 4)) else {
            return Err(bad());
        };
        let val = if ty == 3 { rd16(e + 8) } else { rd32(e + 8) }.ok_or_else(bad)?;
        match tag {
            0xbc01 if cnt == 16 => {
                if let Some(g) = d.get(val as usize..(val as usize).saturating_add(16)) {
                    const PRE: [u8; 15] = [
                        0x24, 0xc3, 0xdd, 0x6f, 0x03, 0x4e, 0xfe, 0x4b, 0xb1, 0x85, 0x3d, 0x77,
                        0x76, 0x8d, 0xc9,
                    ];
                    const PRGBA: [u8; 16] = [
                        0x50, 0xa6, 0xc4, 0x3c, 0x27, 0xa5, 0x37, 0x4d, 0xa9, 0x16, 0x31, 0x42,
                        0xc7, 0xeb, 0xed, 0xba,
                    ];
                    premul = (g[..15] == PRE && matches!(g[15], 0x10 | 0x17 | 0x1a)) || g == PRGBA;
                }
            }
            0xbcc0 => img_off = Some(val as usize),
            0xbcc1 => img_len = Some(val as usize),
            0xbcc2 => a_off = Some(val as usize),
            0xbcc3 => a_len = Some(val as usize),
            _ => {}
        }
    }
    let slice = |off: usize, len: Option<usize>| -> Option<&[u8]> {
        if off >= d.len() {
            return None;
        }
        let end = match len {
            Some(l) if l > 0 => off.saturating_add(l).min(d.len()),
            _ => d.len(),
        };
        Some(&d[off..end])
    };
    let image = slice(img_off.ok_or_else(bad)?, img_len).ok_or_else(bad)?;
    let alpha = match a_off {
        Some(o) if o > 0 && a_len != Some(0) => slice(o, a_len),
        _ => None,
    };
    Ok(Container {
        image,
        alpha,
        premul,
    })
}

// ---------------------------------------------------------------------------
// Bit reader, most significant bit first. Reads past the end give zeros and
// are reported by `over`.

#[derive(Clone, Copy)]
struct Bits<'a> {
    d: &'a [u8],
    pos: usize,
    bad: bool,
}

impl<'a> Bits<'a> {
    fn new(d: &'a [u8], byte: usize) -> Self {
        Bits {
            d,
            pos: byte.saturating_mul(8),
            bad: false,
        }
    }
    #[inline]
    fn peek(&self, n: u32) -> u32 {
        if n == 0 {
            return 0;
        }
        let byte = self.pos >> 3;
        let sh = (self.pos & 7) as u32;
        let v = match self.d.get(byte..byte.wrapping_add(8)) {
            Some(b) => u64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]),
            None => {
                let mut v = 0u64;
                for i in 0..8 {
                    v = (v << 8) | *self.d.get(byte.wrapping_add(i)).unwrap_or(&0) as u64;
                }
                v
            }
        };
        ((v << sh) >> (64 - n)) as u32
    }
    #[inline]
    fn skip(&mut self, n: u32) {
        self.pos = self.pos.saturating_add(n as usize);
    }
    #[inline]
    fn get(&mut self, n: u32) -> u32 {
        let v = self.peek(n);
        self.skip(n);
        v
    }
    #[inline]
    fn bit(&mut self) -> u32 {
        self.get(1)
    }
    // 0 or -1
    #[inline]
    fn sign(&mut self) -> i32 {
        -(self.get(1) as i32)
    }
    // Reads n bits; if non-zero, one more bit gives the sign.
    #[inline]
    fn get_s(&mut self, n: u32) -> i32 {
        let r = self.peek(n + 1) as i32;
        let v = ((r >> 1) ^ (-(r & 1))) + (r & 1);
        self.skip(n + (v != 0) as u32);
        v
    }
    fn align(&mut self) {
        self.pos = self.pos.saturating_add(7) & !7;
    }
    fn failed(&self) -> bool {
        self.bad || self.pos > self.d.len().saturating_mul(8)
    }
    // Variable length word with escape (VLW_ESC).
    fn vlw(&mut self) -> u64 {
        let s = self.get(8) as u64;
        if s >= 0xfd {
            0
        } else if s < 0xfb {
            (s << 8) | self.get(8) as u64
        } else if s == 0xfb {
            self.get(32) as u64
        } else {
            let hi = self.get(32) as u64;
            (hi << 32) | self.get(32) as u64
        }
    }
}

// ---------------------------------------------------------------------------
// Adaptive Huffman tables (adapthuff.c). Codes are (value, length) pairs.

const C4: [(u8, u8); 4] = [(1, 1), (1, 2), (0, 3), (1, 3)];
const C5A: [(u8, u8); 5] = [(1, 1), (1, 2), (1, 3), (0, 4), (1, 4)];
const C5B: [(u8, u8); 5] = [(1, 1), (0, 3), (1, 3), (2, 3), (3, 3)];
const C6A: [(u8, u8); 6] = [(1, 1), (0, 5), (1, 3), (1, 5), (1, 2), (1, 4)];
const C6B: [(u8, u8); 6] = [(1, 2), (0, 4), (2, 2), (1, 4), (3, 2), (1, 3)];
const C6C: [(u8, u8); 6] = [(0, 4), (1, 4), (1, 2), (2, 2), (3, 2), (1, 3)];
const C6D: [(u8, u8); 6] = [(0, 5), (1, 5), (1, 2), (1, 1), (1, 4), (1, 3)];
const C7A: [(u8, u8); 7] = [(1, 2), (2, 2), (3, 2), (1, 3), (1, 4), (0, 5), (1, 5)];
const C7B: [(u8, u8); 7] = [(1, 1), (1, 2), (1, 3), (1, 4), (1, 5), (0, 6), (1, 6)];
const C8: [(u8, u8); 8] = [
    (2, 2),
    (1, 3),
    (1, 5),
    (1, 4),
    (3, 2),
    (2, 3),
    (0, 5),
    (3, 3),
];
const C9A: [(u8, u8); 9] = [
    (2, 3),
    (0, 5),
    (2, 4),
    (1, 5),
    (2, 5),
    (1, 1),
    (3, 3),
    (3, 5),
    (3, 4),
];
const C9B: [(u8, u8); 9] = [
    (1, 1),
    (1, 3),
    (2, 3),
    (1, 4),
    (1, 6),
    (3, 3),
    (1, 5),
    (0, 7),
    (1, 7),
];
const C12: [[(u8, u8); 12]; 5] = [
    [
        (1, 5),
        (1, 6),
        (0, 7),
        (1, 7),
        (4, 5),
        (2, 3),
        (5, 5),
        (1, 1),
        (6, 5),
        (1, 4),
        (7, 5),
        (3, 3),
    ],
    [
        (2, 4),
        (2, 5),
        (0, 6),
        (1, 6),
        (3, 4),
        (2, 3),
        (3, 5),
        (3, 2),
        (3, 3),
        (4, 3),
        (1, 5),
        (5, 3),
    ],
    [
        (3, 2),
        (1, 3),
        (0, 7),
        (1, 7),
        (1, 5),
        (2, 3),
        (2, 7),
        (3, 3),
        (4, 3),
        (5, 3),
        (3, 7),
        (1, 4),
    ],
    [
        (1, 3),
        (3, 2),
        (0, 7),
        (1, 5),
        (2, 5),
        (2, 3),
        (1, 7),
        (3, 3),
        (3, 5),
        (4, 3),
        (1, 6),
        (5, 3),
    ],
    [
        (2, 3),
        (1, 1),
        (1, 7),
        (1, 4),
        (2, 7),
        (3, 3),
        (0, 8),
        (2, 4),
        (3, 7),
        (3, 4),
        (1, 8),
        (1, 5),
    ],
];

const fn build_lut(codes: &[(u8, u8)]) -> [u16; 256] {
    let mut lut = [0u16; 256];
    let mut s = 0;
    while s < codes.len() {
        let (c, l) = codes[s];
        let start = (c as usize) << (8 - l);
        let n = 1usize << (8 - l);
        let mut i = 0;
        while i < n {
            lut[start + i] = ((s as u16) << 4) | l as u16;
            i += 1;
        }
        s += 1;
    }
    lut
}

// Table numbers in LUTS.
const T4: u8 = 0;
const T5: u8 = 1; // +t, t < 2
const T6: u8 = 3; // +t, t < 4
const T7: u8 = 7; // +t, t < 2
const T8: u8 = 9;
const T9: u8 = 10; // +t, t < 2
const T12: u8 = 12; // +t, t < 5

static LUTS: [[u16; 256]; 17] = [
    build_lut(&C4),
    build_lut(&C5A),
    build_lut(&C5B),
    build_lut(&C6A),
    build_lut(&C6B),
    build_lut(&C6C),
    build_lut(&C6D),
    build_lut(&C7A),
    build_lut(&C7B),
    build_lut(&C8),
    build_lut(&C9A),
    build_lut(&C9B),
    build_lut(&C12[0]),
    build_lut(&C12[1]),
    build_lut(&C12[2]),
    build_lut(&C12[3]),
    build_lut(&C12[4]),
];

static D5: [i32; 5] = [0, -1, 0, 1, 1];
static D6: [i32; 18] = [-1, 1, 1, 1, 0, 1, -2, 0, 0, 2, 0, 0, -1, -1, 0, 1, -2, 0];
static D7: [i32; 7] = [1, 0, -1, -1, -1, -1, -1];
static D9: [i32; 9] = [2, 2, 1, 1, -1, -2, -2, -2, -3];
static D12: [i32; 48] = [
    1, 1, 1, 1, 1, 0, 0, -1, 2, 1, 0, 0, 2, 2, -1, -1, -1, 0, -2, -1, 0, 0, -2, -1, -1, 1, 0,
    2, 0, 0, 0, 0, -2, 0, 1, 1, 0, 1, 0, 1, -2, 0, -1, -1, -2, -1, -2, -2,
];

#[derive(Clone, Copy)]
struct Ah {
    nsym: usize,
    t: i32,
    d: i32,
    d1: i32,
    up: i32,
    lo: i32,
    init: bool,
    lut: u8,
    delta: &'static [i32],
    delta1: &'static [i32],
}

impl Ah {
    fn new(nsym: usize) -> Ah {
        Ah {
            nsym,
            t: 0,
            d: 0,
            d1: 0,
            up: 0,
            lo: 0,
            init: false,
            lut: T4,
            delta: &[],
            delta1: &[],
        }
    }

    // AdaptDiscriminant
    fn adapt(&mut self) {
        const MAXT: [i32; 13] = [0, 0, 0, 0, 1, 2, 4, 2, 2, 2, 0, 0, 5];
        const SECOND: [bool; 13] = [
            false, false, false, false, false, false, true, false, false, false, false, false,
            true,
        ];
        let n = self.nsym;
        let maxt = MAXT[n];
        if !self.init {
            self.init = true;
            self.d = 0;
            self.d1 = 0;
            self.t = SECOND[n] as i32;
        }
        let dl = self.d;
        let dh = if SECOND[n] { self.d1 } else { self.d };
        let mut change = false;
        if dl < self.lo {
            self.t -= 1;
            change = true;
        } else if dh > self.up {
            self.t += 1;
            change = true;
        }
        if change {
            self.d = 0;
            self.d1 = 0;
        }
        self.d = self.d.clamp(-64, 64);
        self.d1 = self.d1.clamp(-64, 64);
        self.t = self.t.clamp(0, (maxt - 1).max(0));
        let t = self.t;
        self.lo = if t == 0 { i32::MIN } else { -8 };
        self.up = if t == maxt - 1 { 1 << 30 } else { 8 };
        let tu = t as usize;
        match n {
            4 => {
                self.lut = T4;
                self.delta = &[];
            }
            5 => {
                self.lut = T5 + t as u8;
                self.delta = &D5;
            }
            6 => {
                self.lut = T6 + t as u8;
                let r1 = tu - (t + 1 == maxt) as usize;
                let r = (tu + (t == 0) as usize).saturating_sub(1);
                self.delta1 = &D6[r1 * 6..r1 * 6 + 6];
                self.delta = &D6[r * 6..r * 6 + 6];
            }
            7 => {
                self.lut = T7 + t as u8;
                self.delta = &D7;
            }
            8 => {
                self.lut = T8;
                self.delta = &[];
            }
            9 => {
                self.lut = T9 + t as u8;
                self.delta = &D9;
            }
            _ => {
                self.lut = T12 + t as u8;
                let r1 = tu - (t + 1 == maxt) as usize;
                let r = (tu + (t == 0) as usize).saturating_sub(1);
                self.delta1 = &D12[r1 * 12..r1 * 12 + 12];
                self.delta = &D12[r * 12..r * 12 + 12];
            }
        }
    }

    #[inline]
    fn read(&self, b: &mut Bits) -> usize {
        let e = LUTS[self.lut as usize][b.peek(8) as usize];
        let len = (e & 15) as u32;
        if len == 0 {
            b.bad = true;
            b.skip(8);
            return 0;
        }
        b.skip(len);
        let s = (e >> 4) as usize;
        if s >= self.nsym {
            b.bad = true;
            return 0;
        }
        s
    }

    // Reads a symbol and updates the discriminants.
    #[inline]
    fn read_adapt(&mut self, b: &mut Bits) -> usize {
        let s = self.read(b);
        self.d += self.delta.get(s).copied().unwrap_or(0);
        self.d1 += self.delta1.get(s).copied().unwrap_or(0);
        s
    }
}

// ---------------------------------------------------------------------------
// Coding context (one per tile column)

const CTDC: usize = 5;
const CONTEXTX: usize = 8;
const MAXTOTAL: u32 = 32767;

#[derive(Clone, Copy, Default)]
struct Scan {
    scan: u8,
    total: u32,
}

#[derive(Clone, Copy, Default)]
struct Model {
    state: [i32; 2],
    bits: [i32; 2],
    band: usize, // 0 DC, 1 LP, 2 AC
}

#[derive(Clone)]
struct Ctx {
    cbpcy: Ah,
    cbpcy1: Ah,
    ah: [Ah; 21],
    scan_lp: [Scan; 16],
    scan_h: [Scan; 16],
    scan_v: [Scan; 16],
    m_dc: Model,
    m_lp: Model,
    m_ac: Model,
    cbp_count0: [i32; 2],
    cbp_count1: [i32; 2],
    cbp_state: [i32; 2],
    count_max: i32,
    count_zero: i32,
    trim: i32,
}

const ZZ_LP: [u8; 16] = [0, 1, 4, 5, 2, 8, 6, 9, 3, 12, 10, 7, 13, 11, 14, 15];
const ZZ_H: [usize; 16] = [0, 1, 4, 5, 2, 8, 6, 9, 3, 12, 10, 7, 13, 11, 14, 15];
const ZZ_V: [usize; 16] = [0, 4, 8, 5, 1, 12, 9, 6, 2, 13, 3, 15, 7, 10, 14, 11];
const DCT_INDEX0: [usize; 16] = [0, 5, 1, 6, 10, 12, 8, 14, 2, 4, 3, 7, 9, 13, 11, 15];
const DCT_INDEX2: [usize; 16] = [
    0, 128, 64, 208, 32, 240, 48, 224, 16, 192, 80, 144, 112, 176, 96, 160,
];
const BLK_OFFSET: [usize; 16] = [
    0, 64, 16, 80, 128, 192, 144, 208, 32, 96, 48, 112, 160, 224, 176, 240,
];
const BLK_OFFSET_UV: [usize; 4] = [0, 32, 16, 48];
const BLK_OFFSET_UV_422: [usize; 8] = [0, 64, 16, 80, 32, 96, 48, 112];

impl Ctx {
    fn new(cf: u32) -> Ctx {
        const ALPHABET: [usize; 21] = [5, 4, 8, 7, 7, 12, 6, 6, 12, 6, 6, 7, 7, 12, 6, 6, 12, 6, 6, 7, 7];
        let cbp = if cf == Y_ONLY || cf == NCOMPONENT || cf == CMYK { 5 } else { 9 };
        let mut c = Ctx {
            cbpcy: Ah::new(cbp),
            cbpcy1: Ah::new(5),
            ah: [Ah::new(4); 21],
            scan_lp: [Scan::default(); 16],
            scan_h: [Scan::default(); 16],
            scan_v: [Scan::default(); 16],
            m_dc: Model::default(),
            m_lp: Model::default(),
            m_ac: Model::default(),
            cbp_count0: [0; 2],
            cbp_count1: [0; 2],
            cbp_state: [0; 2],
            count_max: 0,
            count_zero: 0,
            trim: 0,
        };
        for k in 0..21 {
            c.ah[k] = Ah::new(ALPHABET[k]);
        }
        c.reset();
        c
    }

    // ResetCodingContextDec
    fn reset(&mut self) {
        self.cbpcy.init = false;
        self.cbpcy1.init = false;
        for a in self.ah.iter_mut() {
            a.init = false;
        }
        self.adapt_lp();
        self.adapt_hp();
        for i in 0..16 {
            self.scan_lp[i].scan = ZZ_LP[i];
            self.scan_h[i].scan = DCT_INDEX0[ZZ_H[i]] as u8;
            self.scan_v[i].scan = DCT_INDEX0[ZZ_V[i]] as u8;
        }
        self.m_ac = Model {
            band: 2,
            ..Model::default()
        };
        self.m_lp = Model {
            band: 1,
            bits: [4, 4],
            ..Model::default()
        };
        self.m_dc = Model {
            band: 0,
            bits: [8, 8],
            ..Model::default()
        };
        self.count_max = 1;
        self.count_zero = 1;
        self.cbp_count0 = [-4, -4];
        self.cbp_count1 = [4, 4];
        self.cbp_state = [0, 0];
    }

    fn adapt_lp(&mut self) {
        for k in 0..CONTEXTX + CTDC {
            self.ah[k].adapt();
        }
    }

    fn adapt_hp(&mut self) {
        self.cbpcy.adapt();
        self.cbpcy1.adapt();
        for k in 0..CONTEXTX {
            self.ah[k + CONTEXTX + CTDC].adapt();
        }
    }
}

// UpdateModelMB
fn update_model(cf: u32, nch: usize, lm: &mut [i32; 2], m: &mut Model) {
    const W0: [i32; 3] = [240, 12, 1];
    const W1: [[i32; 16]; 3] = [
        [0, 240, 120, 80, 60, 48, 40, 34, 30, 27, 24, 22, 20, 18, 17, 16],
        [0, 12, 6, 4, 3, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1],
        [0, 16, 8, 5, 4, 3, 3, 2, 2, 2, 2, 1, 1, 1, 1, 1],
    ];
    const W2: [i32; 6] = [120, 37, 2, 120, 18, 1];
    let band = m.band;
    lm[0] = lm[0].wrapping_mul(W0[band]);
    if cf == YUV_420 {
        lm[1] = lm[1].wrapping_mul(W2[band]);
    } else if cf == YUV_422 {
        lm[1] = lm[1].wrapping_mul(W2[3 + band]);
    } else {
        lm[1] = lm[1].wrapping_mul(W1[band][(nch.clamp(1, 16)) - 1]);
        if band == 2 {
            lm[1] >>= 4;
        }
    }
    for j in 0..2 {
        let mut ms = m.state[j];
        let mut delta = (lm[j].wrapping_sub(70)) >> 2;
        if delta <= -8 {
            delta += 4;
            if delta < -16 {
                delta = -16;
            }
            ms += delta;
            if ms < -8 {
                if m.bits[j] == 0 {
                    ms = -8;
                } else {
                    ms = 0;
                    m.bits[j] -= 1;
                }
            }
        } else if delta >= 8 {
            delta -= 4;
            if delta > 15 {
                delta = 15;
            }
            ms += delta;
            if ms > 8 {
                if m.bits[j] >= 15 {
                    m.bits[j] = 15;
                    ms = 8;
                } else {
                    ms = 0;
                    m.bits[j] += 1;
                }
            }
        }
        m.state[j] = ms;
        if cf == Y_ONLY {
            break;
        }
    }
}

// ---------------------------------------------------------------------------
// Quantizers

#[derive(Clone, Copy, Default)]
struct Q {
    index: u8,
    qp: i32,
}

// remapQP
fn remap_qp(q: &mut Q, shift: i32, scaled: bool) {
    let i = q.index as i32;
    if i == 0 {
        q.qp = 1;
    } else if !scaled {
        let (man, exp) = if i < 32 {
            ((i + 3) >> 2, 0)
        } else if i < 48 {
            ((16 + (i & 0xf) + 1) >> 1, (i >> 4) - 2)
        } else {
            (16 + (i & 0xf), (i >> 4) - 3)
        };
        q.qp = man << exp;
    } else {
        let (man, exp) = if i < 16 {
            (i, shift)
        } else {
            (16 + (i & 0xf), (i >> 4) - 1 + shift)
        };
        q.qp = man << exp;
    }
}

// formatQuantizer
fn format_q(q: &mut [Q; 16], mode: u32, nch: usize, shifted_uv: bool, scaled: bool) {
    for ch in 0..nch.min(16) {
        if ch > 0 {
            if mode == 0 {
                q[ch] = q[0];
            } else if mode == 1 {
                q[ch] = q[1];
            }
        }
        let shift = if ch > 0 && shifted_uv { 0 } else { 1 };
        remap_qp(&mut q[ch], shift, scaled);
    }
}

// readQuantizer / readQuantizerSB
fn read_q_indexes(b: &mut Bits, idx: &mut [u8; 16], nch: usize) -> u32 {
    if nch >= 16 {
        return 0;
    }
    let mode = if nch > 1 { b.get(2) } else { 0 };
    idx[0] = b.get(8) as u8;
    if mode == 1 {
        idx[1] = b.get(8) as u8;
    } else if mode > 0 {
        for i in 1..nch {
            idx[i] = b.get(8) as u8;
        }
    }
    mode
}

#[derive(Clone)]
struct TileQ {
    dc: [Q; 16],
    lp: Vec<[Q; 16]>,
    hp: Vec<[Q; 16]>,
    bits_lp: u32,
    bits_hp: u32,
}

impl TileQ {
    fn new() -> TileQ {
        let q = [Q { index: 0, qp: 1 }; 16];
        TileQ {
            dc: q,
            lp: vec![q],
            hp: vec![q],
            bits_lp: 0,
            bits_hp: 0,
        }
    }
}

fn dquant_bits(n: usize) -> u32 {
    if n < 2 {
        0
    } else if n < 4 {
        1
    } else if n < 6 {
        2
    } else if n < 10 {
        3
    } else {
        4
    }
}

// ---------------------------------------------------------------------------
// Headers

struct ImgHdr {
    subversion: u32,
    hard_tiles: bool,
    freq: bool,
    orientation: u32,
    index_table: bool,
    overlap: u32,
    trim_flex: bool,
    alpha: bool,
    cf_ext: u32,
    bd: u32,
    black_white: bool,
    width: usize, // inscribed size
    height: usize,
    extra_top: usize,
    extra_left: usize,
    full_w: usize, // coded size including extra pixels
    full_h: usize,
    tile_x: Vec<usize>, // MB column where each tile column starts
    tile_y: Vec<usize>,
}

#[derive(Clone, Copy)]
struct PlaneHdr {
    cf: u32,
    scaled: bool,
    sb: u32,
    nch: usize,
    nlen: u32,
    qp_mode: u32,
    qp_dc: [u8; 16],
    qp_lp: [u8; 16],
    qp_hp: [u8; 16],
}

fn read_image_header(b: &mut Bits) -> R<ImgHdr> {
    if b.d.get(..8) != Some(b"WMPHOTO\0".as_slice()) {
        return Err("bad JPEG XR codestream signature".into());
    }
    b.skip(64);
    if b.get(4) != 1 {
        return Err("unsupported JPEG XR codec version".into());
    }
    let subversion = b.get(4);
    if subversion != 0 && subversion != 1 && subversion != 9 {
        return Err("unsupported JPEG XR codec subversion".into());
    }
    let tiling = b.bit() == 1;
    let freq = b.bit() == 1;
    let orientation = b.get(3);
    let index_table = b.bit() == 1;
    let overlap = b.get(2);
    if overlap == 3 {
        return Err("bad JPEG XR overlap mode".into());
    }
    let short = b.bit() == 1;
    b.bit(); // long word
    let windowing = b.bit() == 1;
    let trim_flex = b.bit() == 1;
    let tile_stretch = b.bit() == 1;
    b.bit(); // red/blue swap (5/6/10 bit formats only)
    b.bit(); // reserved
    let alpha = b.bit() == 1;
    let cf_ext = b.get(4);
    let mut bd = b.get(4);
    let mut black_white = false;
    if bd == BD_1ALT {
        bd = BD_1;
        black_white = true;
    }
    let szbits = if short { 16 } else { 32 };
    let mut width = b.get(szbits) as usize + 1;
    let mut height = b.get(szbits) as usize + 1;
    let (mut nv, mut nh) = (0usize, 0usize);
    if tiling {
        nv = b.get(12) as usize;
        nh = b.get(12) as usize;
    }
    if !index_table && (freq || nv + nh > 0) {
        return Err("JPEG XR tiles without an index table".into());
    }
    let tbits = if short { 8 } else { 16 };
    let mut tile_x = vec![0usize; nv + 1];
    for i in 0..nv {
        tile_x[i + 1] = tile_x[i] + b.get(tbits) as usize;
    }
    let mut tile_y = vec![0usize; nh + 1];
    for i in 0..nh {
        tile_y[i + 1] = tile_y[i] + b.get(tbits) as usize;
    }
    if tile_stretch {
        for _ in 0..(nv + 1) * (nh + 1) {
            b.get(8);
        }
    }
    let (mut et, mut el, mut eb, mut er) = (0usize, 0usize, 0usize, 0usize);
    if windowing {
        et = b.get(6) as usize;
        el = b.get(6) as usize;
        eb = b.get(6) as usize;
        er = b.get(6) as usize;
    } else {
        if width & 15 != 0 {
            er = 16 - (width & 15);
        }
        if height & 15 != 0 {
            eb = 16 - (height & 15);
        }
    }
    if ((width + el + er) & 15) + ((height + et + eb) & 15) != 0 {
        // Old-style windowing: the coded size is a multiple of 16 and the
        // right/bottom margins are cut off.
        if (width & 15) + (height & 15) + el + et != 0 || width <= er || height <= eb {
            return Err("bad JPEG XR window".into());
        }
        width -= er;
        height -= eb;
    }
    let full_w = width + el + er;
    let full_h = height + et + eb;
    if (full_w as u64) * (full_h as u64) > MAX_PIXELS {
        return Err("JPEG XR image is too large".into());
    }
    let (mbw, mbh) = (full_w.div_ceil(16), full_h.div_ceil(16));
    for t in tile_x.windows(2) {
        if t[1] <= t[0] || t[1] >= mbw {
            return Err("bad JPEG XR tiling".into());
        }
    }
    for t in tile_y.windows(2) {
        if t[1] <= t[0] || t[1] >= mbh {
            return Err("bad JPEG XR tiling".into());
        }
    }
    b.align();
    Ok(ImgHdr {
        subversion,
        hard_tiles: subversion == 9,
        freq,
        orientation,
        index_table,
        overlap,
        trim_flex,
        alpha,
        cf_ext,
        bd,
        black_white,
        width,
        height,
        extra_top: et,
        extra_left: el,
        full_w,
        full_h,
        tile_x,
        tile_y,
    })
}

// ReadImagePlaneHeader
fn read_plane_header(b: &mut Bits, bd: u32) -> R<PlaneHdr> {
    let cf = b.get(3);
    if cf > NCOMPONENT || cf == 5 {
        return Err("unsupported JPEG XR color format".into());
    }
    let scaled = b.bit() == 1;
    let sb = b.get(4);
    if sb > SB_DC_ONLY {
        return Err("unsupported JPEG XR subband mode".into());
    }
    let nch = match cf {
        Y_ONLY => 1,
        YUV_420 => {
            b.get(8);
            3
        }
        YUV_422 => {
            b.get(8);
            3
        }
        YUV_444 => {
            b.get(8);
            3
        }
        NCOMPONENT => {
            let n = b.get(4) as usize + 1;
            b.get(4);
            n
        }
        _ => 4, // CMYK
    };
    let mut nlen = 0;
    match bd {
        BD_16 | BD_16S | BD_32 | BD_32S => nlen = b.get(8),
        BD_32F => {
            nlen = b.get(8);
            b.get(8);
        }
        _ => {}
    }
    let mut p = PlaneHdr {
        cf,
        scaled,
        sb,
        nch,
        nlen,
        qp_mode: 0,
        qp_dc: [0; 16],
        qp_lp: [0; 16],
        qp_hp: [0; 16],
    };
    let mut m = 0u32;
    if b.bit() == 1 {
        m += read_q_indexes(b, &mut p.qp_dc, nch) << 3;
    } else {
        m += 1;
    }
    if sb != SB_DC_ONLY {
        if b.bit() == 0 {
            m += 0x200;
            if b.bit() == 1 {
                m += read_q_indexes(b, &mut p.qp_lp, nch) << 5;
            } else {
                m += 2;
            }
        } else {
            m += ((m & 1) << 1) + ((m & 0x18) << 2);
        }
        if sb != SB_NO_HIGHPASS {
            if b.bit() == 0 {
                m += 0x400;
                if b.bit() == 1 {
                    m += read_q_indexes(b, &mut p.qp_hp, nch) << 7;
                } else {
                    m += 4;
                }
            } else {
                m += ((m & 2) << 1) + ((m & 0x60) << 2);
            }
        }
    }
    if sb == SB_DC_ONLY {
        m |= 0x200;
    } else if sb == SB_NO_HIGHPASS {
        m |= 0x400;
    }
    if m & 0x600 == 0 {
        return Err("bad JPEG XR quantizer header".into());
    }
    p.qp_mode = m;
    b.align();
    Ok(p)
}

// ---------------------------------------------------------------------------
// Per-plane decoder state (CWMImageStrCodec)

#[derive(Clone, Copy, Default)]
struct Pred {
    dc: i32,
    qp: u8,
    ad: [i32; 6],
    cbp: i32,
}

#[derive(Clone, Copy)]
struct MbInfo {
    dc: [[i32; 16]; 16],
    qlp: u8,
    qhp: u8,
    cbp: [i32; 16],
    diff_cbp: [i32; 16],
    orient: i32,
}

const PAD: usize = 512;

struct Sc {
    p: PlaneHdr,
    nch: usize,
    cf: u32,
    tiles: Vec<TileQ>,
    ctx: Vec<Ctx>,
    pred: Vec<Vec<Pred>>,      // current row, per channel
    pred_prev: Vec<Vec<Pred>>, // previous row
    a0: Vec<Vec<i32>>,         // previous MB row, per channel
    a1: Vec<Vec<i32>>,         // current MB row
    mb: MbInfo,
    // tile position (getTilePos)
    tcol: usize,
    trow: usize,
    ctx_left: bool,
    ctx_top: bool,
    reset_ctx: bool,
    reset_rgi: bool,
    // transform state for hard tiles and chroma corners
    t_mbx: usize,
    t_mby: usize,
    t_tilex: usize,
    t_tiley: usize,
    vert_tb: bool,
    hori_tb: bool,
    one_left: bool,
    one_right: bool,
    pred_before: [[i32; 2]; 2],
    pred_after: [[i32; 2]; 2],
}

fn chroma_stride(cf: u32) -> usize {
    match cf {
        YUV_420 => 64,
        YUV_422 => 128,
        Y_ONLY => 0,
        _ => 256,
    }
}

impl Sc {
    fn new(p: PlaneHdr, mbw: usize, ntc: usize) -> R<Sc> {
        let nch = p.nch;
        let cf = p.cf;
        let mut t0 = TileQ::new();
        // StrDecInit: frame-uniform quantizers
        if p.qp_mode & 1 == 0 {
            for ch in 0..nch.min(16) {
                t0.dc[ch].index = p.qp_dc[ch];
            }
            format_q(&mut t0.dc, (p.qp_mode >> 3) & 3, nch, true, p.scaled);
        }
        if p.sb != SB_DC_ONLY {
            if p.qp_mode & 2 == 0 {
                if p.qp_mode & 0x200 == 0 {
                    t0.lp[0] = t0.dc;
                } else {
                    for ch in 0..nch.min(16) {
                        t0.lp[0][ch].index = p.qp_lp[ch];
                    }
                    format_q(&mut t0.lp[0], (p.qp_mode >> 5) & 3, nch, true, p.scaled);
                }
            }
            if p.sb != SB_NO_HIGHPASS && p.qp_mode & 4 == 0 {
                if p.qp_mode & 0x400 == 0 {
                    t0.hp[0] = t0.lp[0];
                } else {
                    for ch in 0..nch.min(16) {
                        t0.hp[0][ch].index = p.qp_hp[ch];
                    }
                    format_q(&mut t0.hp[0], (p.qp_mode >> 7) & 3, nch, false, p.scaled);
                }
            }
        }
        let cs = chroma_stride(cf);
        let mut a0 = Vec::with_capacity(nch);
        for ch in 0..nch {
            let st = if ch == 0 { 256 } else { cs };
            a0.push(vec![0i32; mbw * st + 2 * PAD]);
        }
        let a1 = a0.clone();
        let ctx = Ctx::new(cf);
        Ok(Sc {
            p,
            nch,
            cf,
            tiles: vec![t0; ntc],
            ctx: vec![ctx; ntc],
            pred: vec![vec![Pred::default(); mbw]; nch],
            pred_prev: vec![vec![Pred::default(); mbw]; nch],
            a0,
            a1,
            mb: MbInfo {
                dc: [[0; 16]; 16],
                qlp: 0,
                qhp: 0,
                cbp: [0; 16],
                diff_cbp: [0; 16],
                orient: 0,
            },
            tcol: 0,
            trow: 0,
            ctx_left: false,
            ctx_top: false,
            reset_ctx: false,
            reset_rgi: false,
            t_mbx: 0,
            t_mby: 0,
            t_tilex: 0,
            t_tiley: 0,
            vert_tb: false,
            hori_tb: false,
            one_left: false,
            one_right: false,
            pred_before: [[0; 2]; 2],
            pred_after: [[0; 2]; 2],
        })
    }

    fn stride(&self, ch: usize) -> usize {
        if ch == 0 {
            256
        } else {
            chroma_stride(self.cf)
        }
    }

    // getTilePos
    fn tile_pos(&mut self, mbx: usize, mby: usize, h: &ImgHdr, mbw: usize) {
        let nv = h.tile_x.len() - 1;
        let nh = h.tile_y.len() - 1;
        if mbx == 0 {
            self.tcol = 0;
        } else if self.tcol < nv && mbx == h.tile_x[self.tcol + 1] {
            self.tcol += 1;
        }
        if mby == 0 {
            self.trow = 0;
        } else if self.trow < nh && mby == h.tile_y[self.trow + 1] {
            self.trow += 1;
        }
        self.ctx_left = mbx == h.tile_x[self.tcol];
        self.ctx_top = mby == h.tile_y[self.trow];
        let r = (mbx.wrapping_sub(h.tile_x[self.tcol]) & 0xf) == 0;
        self.reset_ctx = r;
        self.reset_rgi = r;
        if self.tcol == nv {
            if mbx + 1 == mbw {
                self.reset_ctx = true;
            }
        } else if mbx + 1 == h.tile_x[self.tcol + 1] {
            self.reset_ctx = true;
        }
    }

    // readTileHeaderDC / LP / HP
    fn tile_header_dc(&mut self, b: &mut Bits) {
        if self.p.qp_mode & 1 != 0 {
            let nch = self.nch;
            let t = &mut self.tiles[self.tcol];
            let mut idx = [0u8; 16];
            let mode = read_q_indexes(b, &mut idx, nch);
            for ch in 0..nch.min(16) {
                t.dc[ch].index = idx[ch];
            }
            format_q(&mut t.dc, mode, nch, true, self.p.scaled);
        }
    }

    fn tile_header_lp(&mut self, b: &mut Bits) {
        if self.p.sb != SB_DC_ONLY && self.p.qp_mode & 2 != 0 {
            let nch = self.nch;
            let scaled = self.p.scaled;
            let t = &mut self.tiles[self.tcol];
            t.bits_lp = 0;
            if b.bit() == 1 {
                t.lp = vec![t.dc];
            } else {
                let n = b.get(4) as usize + 1;
                t.bits_lp = dquant_bits(n);
                t.lp = vec![[Q::default(); 16]; n];
                for i in 0..n {
                    let mut idx = [0u8; 16];
                    let mode = read_q_indexes(b, &mut idx, nch);
                    for ch in 0..nch.min(16) {
                        t.lp[i][ch].index = idx[ch];
                    }
                    format_q(&mut t.lp[i], mode, nch, true, scaled);
                }
            }
        }
    }

    fn tile_header_hp(&mut self, b: &mut Bits) {
        let sb = self.p.sb;
        if sb != SB_DC_ONLY && sb != SB_NO_HIGHPASS && self.p.qp_mode & 4 != 0 {
            let nch = self.nch;
            let scaled = self.p.scaled;
            let t = &mut self.tiles[self.tcol];
            t.bits_hp = 0;
            if b.bit() == 1 {
                t.hp = t.lp.clone();
            } else {
                let n = b.get(4) as usize + 1;
                t.bits_hp = dquant_bits(n);
                t.hp = vec![[Q::default(); 16]; n];
                for i in 0..n {
                    let mut idx = [0u8; 16];
                    let mode = read_q_indexes(b, &mut idx, nch);
                    for ch in 0..nch.min(16) {
                        t.hp[i][ch].index = idx[ch];
                    }
                    format_q(&mut t.hp[i], mode, nch, false, scaled);
                }
            }
        }
    }
}

fn decode_qp_index(b: &mut Bits, bits: u32) -> u8 {
    if b.bit() == 0 {
        return 0;
    }
    (b.get(bits) + 1) as u8
}

// DecodeSignificantAbsLevel
fn decode_abs_level(ah: &mut Ah, b: &mut Bits) -> i32 {
    const REMAP: [i32; 6] = [2, 3, 4, 6, 10, 14];
    const FIXED: [u32; 6] = [0, 0, 1, 2, 2, 2];
    let i = ah.read(b);
    ah.d += ah.delta.get(i).copied().unwrap_or(0);
    if i < 2 {
        i as i32 + 2
    } else if i < 6 {
        REMAP[i] + b.get(FIXED[i]) as i32
    } else {
        let mut f = b.get(4) + 4;
        if f == 19 {
            f += b.get(2);
            if f == 22 {
                f += b.get(3);
            }
        }
        2i32.wrapping_add(1i32.wrapping_shl(f))
            .wrapping_add(b.get(f) as i32)
    }
}

// DecodeSignificantRun
fn decode_run(max_run: i32, ah: &Ah, b: &mut Bits) -> i32 {
    const REMAP: [i32; 15] = [1, 2, 3, 5, 7, 1, 2, 3, 5, 7, 1, 2, 3, 4, 5];
    const BIN: [i32; 15] = [-1, -1, -1, -1, 2, 2, 2, 1, 1, 1, 1, 0, 0, 0, 0];
    const FLC: [u32; 15] = [0, 0, 1, 1, 3, 0, 0, 1, 1, 2, 0, 0, 0, 0, 1];
    if max_run < 5 {
        if max_run == 1 || b.bit() == 1 {
            return 1;
        }
        if max_run == 2 || b.bit() == 1 {
            return 2;
        }
        if max_run == 3 || b.bit() == 1 {
            return 3;
        }
        return 4;
    }
    if max_run > 14 {
        b.bad = true;
        return 1;
    }
    let i = ah.read(b) + BIN[max_run as usize] as usize * 5;
    let i = i.min(14);
    REMAP[i] + b.get(FLC[i]) as i32
}

// DecodeIndex
fn decode_index(loc: i32, ah: &mut Ah, b: &mut Bits) -> i32 {
    if loc < 15 {
        ah.read_adapt(b) as i32
    } else if loc == 15 {
        if b.bit() == 0 {
            0
        } else if b.bit() == 0 {
            2
        } else {
            1 + 2 * b.bit() as i32
        }
    } else {
        b.bit() as i32
    }
}

// DecodeBlock (lowpass): run/level pairs into rl. Returns the count.
fn decode_block(chroma: bool, rl: &mut [i32; 32], ah: &mut [Ah; 21], b: &mut Bits, mut loc: i32) -> usize {
    let o = CTDC + chroma as usize * 3;
    let idx = ah[o].read_adapt(b) as i32;
    let mut sr = idx & 1;
    let mut srn = idx >> 2;
    let mut cont = sr & srn;
    let sign = b.sign();
    rl[1] = if idx & 2 != 0 {
        (decode_abs_level(&mut ah[6 + CTDC + cont as usize], b) ^ sign) - sign
    } else {
        1 | sign
    };
    rl[0] = 0;
    if sr == 0 {
        rl[0] = decode_run(15 - loc, &ah[0], b);
    }
    loc += rl[0] + 1;
    let mut n = 1usize;
    while srn != 0 {
        if n >= 16 {
            b.bad = true;
            return n;
        }
        sr = srn & 1;
        rl[n * 2] = 0;
        if sr == 0 {
            rl[n * 2] = decode_run(15 - loc, &ah[0], b);
        }
        loc += rl[n * 2] + 1;
        let idx = decode_index(loc, &mut ah[o + 1 + cont as usize], b);
        srn = idx >> 1;
        cont &= srn;
        let sign = b.sign();
        rl[n * 2 + 1] = if idx & 1 != 0 {
            (decode_abs_level(&mut ah[6 + CTDC + cont as usize], b) ^ sign) - sign
        } else {
            1 | sign
        };
        n += 1;
    }
    n
}

fn swap_scan(scan: &mut [Scan; 16], i: usize) {
    scan[i].total = scan[i].total.wrapping_add(1);
    if i > 0 && scan[i].total > scan[i - 1].total {
        scan.swap(i, i - 1);
    }
}

// DecodeBlockHighpass
fn decode_block_hp(chroma: bool, ah: &mut [Ah; 21], b: &mut Bits, qp: i32, coef: &mut [i32], scan: &mut [Scan; 16]) -> usize {
    let o = CTDC + CONTEXTX;
    let p1 = o + chroma as usize * 3;
    let mut loc: i32 = 1;
    let idx = ah[p1].read_adapt(b) as i32;
    let sr = idx & 1;
    let mut srn = idx >> 2;
    let mut cont = sr & srn;
    let sign = b.sign();
    let mut level = (qp ^ sign).wrapping_sub(sign);
    if idx & 2 != 0 {
        level = level.wrapping_mul(decode_abs_level(&mut ah[6 + o + cont as usize], b));
    }
    if sr == 0 {
        loc += decode_run(15 - loc, &ah[0], b);
    }
    loc &= 0xf;
    let l = loc as usize;
    coef[scan[l].scan as usize & 15] = level;
    swap_scan(scan, l);
    loc = (loc + 1) & 0xf;
    let mut n = 1;
    while srn != 0 {
        let sr = srn & 1;
        if sr == 0 {
            loc += decode_run(15 - loc, &ah[0], b);
            if loc >= 16 {
                return 16;
            }
        }
        let idx = decode_index(loc + 1, &mut ah[p1 + 1 + cont as usize], b);
        srn = idx >> 1;
        cont &= srn;
        let sign = b.sign();
        let mut level = (qp ^ sign).wrapping_sub(sign);
        if idx & 1 != 0 {
            level = level.wrapping_mul(decode_abs_level(&mut ah[6 + o + cont as usize], b));
        }
        let l = (loc & 15) as usize;
        coef[scan[l].scan as usize & 15] = level;
        swap_scan(scan, l);
        loc = (loc + 1) & 0xf;
        n += 1;
        if n > 16 {
            b.bad = true;
            return n;
        }
    }
    n
}

// DecodeBlockAdaptive: highpass block plus flexbits
fn decode_block_adaptive<'a>(
    no_skip: bool,
    chroma: bool,
    ah: &mut [Ah; 21],
    b: &mut Bits<'a>,
    fl: Option<&mut Bits<'a>>,
    coef: &mut [i32],
    scan: &mut [Scan; 16],
    model_bits: i32,
    trim: i32,
    qp: i32,
    skip_flex: bool,
) -> usize {
    let mut flex = model_bits - trim;
    if flex < 0 || skip_flex {
        flex = 0;
    }
    let mut n = 0;
    if no_skip {
        let qp1 = qp.wrapping_shl(model_bits as u32);
        n = decode_block_hp(chroma, ah, b, qp1, coef, scan);
    }
    if flex > 0 {
        let fb = match fl {
            Some(f) => f,
            None => b,
        };
        let flex = flex as u32;
        let qp1 = if qp + trim == 1 { 1 } else { qp.wrapping_shl(trim as u32) };
        for k in 1..16 {
            let c = &mut coef[DCT_INDEX0[k]];
            if *c < 0 {
                let f = fb.get(flex) as i32;
                *c = c.wrapping_sub(qp1.wrapping_mul(f));
            } else if *c > 0 {
                let f = fb.get(flex) as i32;
                *c = c.wrapping_add(qp1.wrapping_mul(f));
            } else {
                *c = qp1.wrapping_mul(fb.get_s(flex));
            }
        }
    }
    n
}

// Decoding flags shared by the planes (CWMDecoderParameters).
#[derive(Clone, Copy)]
struct Dp {
    lp: bool,
    hp: bool,
    skip_flex: bool,
    spatial: bool,
}

// DecodeMacroblockDC
fn decode_mb_dc(sc: &mut Sc, b: &mut Bits, dp: Dp) -> R<()> {
    let cf = sc.cf;
    let nch = sc.nch;
    let t = &sc.tiles[sc.tcol];
    let ctx = &mut sc.ctx[sc.tcol];
    let mb = &mut sc.mb;
    for i in 0..nch {
        mb.dc[i] = [0; 16];
    }
    mb.qlp = 0;
    mb.qhp = 0;
    if dp.spatial && sc.p.sb != SB_DC_ONLY {
        if t.bits_lp > 0 {
            mb.qlp = decode_qp_index(b, t.bits_lp);
        }
        if sc.p.sb != SB_NO_HIGHPASS && t.bits_hp > 0 {
            mb.qhp = decode_qp_index(b, t.bits_hp);
        }
    }
    if t.bits_hp == 0 && t.hp.len() > 1 {
        mb.qhp = mb.qlp;
    }
    if mb.qlp as usize >= t.lp.len() || mb.qhp as usize >= t.hp.len() {
        return Err("bad JPEG XR quantizer index".into());
    }
    let mut lm = [0i32; 2];
    let mut mbits = ctx.m_dc.bits[0];
    if cf == Y_ONLY || cf == CMYK || cf == NCOMPONENT {
        let mut li = 0;
        for i in 0..nch {
            let mut q = 0i32;
            if b.bit() == 1 {
                q = decode_abs_level(&mut ctx.ah[3], b) - 1;
                lm[li] += 1;
            }
            if mbits > 0 {
                q = q.wrapping_shl(mbits as u32) | b.get(mbits as u32) as i32;
            }
            if q != 0 && b.bit() == 1 {
                q = q.wrapping_neg();
            }
            mb.dc[i][0] = q;
            li = 1;
            mbits = ctx.m_dc.bits[1];
        }
    } else {
        let idx = ctx.ah[2].read(b) as i32;
        let mut qy = idx >> 2;
        let mut qu = (idx >> 1) & 1;
        let mut qv = idx & 1;
        if qy != 0 {
            qy = decode_abs_level(&mut ctx.ah[3], b) - 1;
            lm[0] += 1;
        }
        if mbits > 0 {
            qy = qy.wrapping_shl(mbits as u32) | b.get(mbits as u32) as i32;
        }
        if qy != 0 && b.bit() == 1 {
            qy = qy.wrapping_neg();
        }
        mb.dc[0][0] = qy;
        mbits = ctx.m_dc.bits[1];
        if qu != 0 {
            qu = decode_abs_level(&mut ctx.ah[4], b) - 1;
            lm[1] += 1;
        }
        if mbits > 0 {
            qu = qu.wrapping_shl(mbits as u32) | b.get(mbits as u32) as i32;
        }
        if qu != 0 && b.bit() == 1 {
            qu = qu.wrapping_neg();
        }
        mb.dc[1][0] = qu;
        if qv != 0 {
            qv = decode_abs_level(&mut ctx.ah[4], b) - 1;
            lm[1] += 1;
        }
        if mbits > 0 {
            qv = qv.wrapping_shl(mbits as u32) | b.get(mbits as u32) as i32;
        }
        if qv != 0 && b.bit() == 1 {
            qv = qv.wrapping_neg();
        }
        mb.dc[2][0] = qv;
    }
    update_model(cf, nch, &mut lm, &mut ctx.m_dc);
    if sc.p.sb == SB_DC_ONLY && sc.reset_ctx {
        for k in 2..5 {
            ctx.ah[k].adapt();
        }
    }
    Ok(())
}

// DecodeMacroblockLowpass
fn decode_mb_lp(sc: &mut Sc, b: &mut Bits, dp: Dp) -> R<()> {
    let cf = sc.cf;
    let nch = sc.nch;
    let full = if cf == YUV_420 || cf == YUV_422 { 2 } else { nch };
    let t = &sc.tiles[sc.tcol];
    let ctx = &mut sc.ctx[sc.tcol];
    let mb = &mut sc.mb;
    if !dp.spatial && t.bits_lp > 0 {
        mb.qlp = decode_qp_index(b, t.bits_lp);
        if mb.qlp as usize >= t.lp.len() {
            return Err("bad JPEG XR quantizer index".into());
        }
    }
    if sc.reset_rgi {
        ctx.scan_lp[0].total = MAXTOTAL;
        for k in 1..16 {
            ctx.scan_lp[k].total = 34 - 2 * k as u32;
        }
    }
    let mut cbp: u32 = 0;
    if cf == YUV_420 || cf == YUV_422 || cf == YUV_444 {
        let (mut cm, mut cz) = (ctx.count_max, ctx.count_zero);
        let imax = full as u32 * 4 - 5;
        if cz <= 0 || cm < 0 {
            if b.bit() == 1 {
                cbp = 1;
                let k = b.get(full as u32 - 1);
                if k != 0 {
                    cbp = k * 2 + b.bit();
                }
            }
            if cm < cz {
                cbp = imax.wrapping_sub(cbp);
            }
        } else {
            cbp = b.get(full as u32);
        }
        cm += 1 - 4 * (cbp == imax) as i32;
        cz += 1 - 4 * (cbp == 0) as i32;
        ctx.count_max = cm.clamp(-8, 7);
        ctx.count_zero = cz.clamp(-8, 7);
    } else {
        for ch in 0..nch.min(32) {
            cbp |= b.bit() << ch;
        }
    }
    let mut lm = [0i32; 2];
    let mut li = 0;
    let mut mbits = ctx.m_lp.bits[0];
    let mut rl = [0i32; 32];
    for ch in 0..full {
        let chroma_sub = (cf == YUV_420 || cf == YUV_422) && ch > 0;
        if cbp & 1 != 0 {
            let loc = 1 + 9 * (cf == YUV_420 && ch == 1) as i32 + (cf == YUV_422 && ch == 1) as i32;
            let n = decode_block(ch > 0, &mut rl, &mut ctx.ah, b, loc);
            lm[li] += n as i32;
            if chroma_sub {
                let mut tmp = [0i32; 16];
                let mut idx = 0i32;
                for k in 0..n {
                    idx = idx.wrapping_add(rl[k * 2]);
                    tmp[(idx & 0xf) as usize] = rl[k * 2 + 1];
                    idx = idx.wrapping_add(1);
                }
                const REMAP: [usize; 7] = [4, 1, 2, 3, 5, 6, 7];
                let rm = &REMAP[(cf == YUV_420) as usize..];
                let count = if cf == YUV_420 { 6 } else { 14 };
                for k in 0..count {
                    mb.dc[(k & 1) + 1][rm[k >> 1]] = tmp[k];
                }
            } else {
                let mut idx = 1i32;
                for k in 0..n {
                    idx = idx.wrapping_add(rl[k * 2]);
                    if !(1..16).contains(&idx) {
                        return Err("bad JPEG XR lowpass run".into());
                    }
                    let i = idx as usize;
                    mb.dc[ch][ctx.scan_lp[i].scan as usize] = rl[k * 2 + 1];
                    swap_scan(&mut ctx.scan_lp, i);
                    idx += 1;
                }
            }
        }
        if mbits > 0 {
            let mb32 = mbits as u32;
            if chroma_sub {
                let kmax = if cf == YUV_420 { 4 } else { 8 };
                for k in 1..kmax {
                    for c in 1..3 {
                        let v = mb.dc[c][k];
                        mb.dc[c][k] = if v > 0 {
                            v.wrapping_shl(mb32).wrapping_add(b.get(mb32) as i32)
                        } else if v < 0 {
                            v.wrapping_shl(mb32).wrapping_sub(b.get(mb32) as i32)
                        } else {
                            let m = b.get(mb32) as i32;
                            if m != 0 && b.bit() == 1 {
                                -m
                            } else {
                                m
                            }
                        };
                    }
                }
            } else {
                for k in 1..16 {
                    let v = mb.dc[ch][k];
                    mb.dc[ch][k] = if v > 0 {
                        v.wrapping_shl(mb32).wrapping_add(b.get(mb32) as i32)
                    } else if v < 0 {
                        v.wrapping_shl(mb32).wrapping_sub(b.get(mb32) as i32)
                    } else {
                        b.get_s(mb32)
                    };
                }
            }
        }
        li = 1;
        mbits = ctx.m_lp.bits[1];
        cbp >>= 1;
    }
    update_model(cf, nch, &mut lm, &mut ctx.m_lp);
    if sc.reset_ctx {
        ctx.adapt_lp();
    }
    Ok(())
}

// Reads a 4-way CBP code (used for the block count and the 4:4:4 chroma).
fn read_cbp4(sym: usize, b: &mut Bits) -> i32 {
    match sym {
        0 => 1 << b.get(2),
        1 => {
            let k = b.get(2);
            if k == 0 {
                3
            } else if k == 1 {
                5
            } else {
                const T: [i32; 4] = [6, 9, 10, 12];
                T[(k * 2 + b.bit() - 4) as usize & 3]
            }
        }
        2 => 0xf ^ (1 << b.get(2)),
        _ => 0xf,
    }
}

// DecodeCBP
fn decode_cbp(sc: &mut Sc, b: &mut Bits) {
    let cf = sc.cf;
    let nch = if cf == NCOMPONENT || cf == CMYK { sc.nch } else { 1 };
    let ctx = &mut sc.ctx[sc.tcol];
    for i in 0..nch {
        let (mut cy, mut cu, mut cv) = (0i32, 0i32, 0i32);
        let s = ctx.cbpcy1.read_adapt(b);
        let num = if s == 0 { 0 } else { read_cbp4(s - 1, b) };
        for blk in 0..4 {
            if num & (1 << blk) == 0 {
                continue;
            }
            const FLC: [u32; 6] = [0, 2, 1, 2, 2, 0];
            const OFF: [usize; 6] = [0, 4, 2, 8, 12, 1];
            const OUT: [i32; 16] = [0, 15, 3, 12, 1, 2, 4, 8, 5, 6, 9, 10, 7, 11, 13, 14];
            let sym = ctx.cbpcy.read_adapt(b);
            let mut val = sym + 1;
            let mut nb = 0i32;
            if val >= 6 {
                nb = if b.bit() == 1 {
                    0x10
                } else if b.bit() == 1 {
                    0x20
                } else {
                    0x30
                };
                if val == 9 {
                    if b.bit() == 1 {
                    } else if b.bit() == 1 {
                        val = 10;
                    } else {
                        val = 11;
                    }
                }
                val -= 6;
            }
            let val = val.min(5);
            let mut c1 = OFF[val];
            if FLC[val] > 0 {
                c1 += b.get(FLC[val]) as usize;
            }
            nb += OUT[c1 & 15];
            match cf {
                YUV_444 => {
                    cy |= (nb & 0xf) << (blk * 4);
                    for k in 0..2 {
                        if (nb >> (k + 4)) & 1 != 0 {
                            let code = ctx.ah[1].read(b);
                            let code = match code {
                                1 => read_cbp4(1, b),
                                0 => read_cbp4(0, b),
                                2 => read_cbp4(2, b),
                                _ => 0xf,
                            };
                            if k == 0 {
                                cu |= code << (blk * 4);
                            } else {
                                cv |= code << (blk * 4);
                            }
                        }
                    }
                }
                YUV_420 => {
                    cy |= (nb & 0xf) << (blk * 4);
                    cu |= ((nb >> 4) & 1) << blk;
                    cv |= ((nb >> 5) & 1) << blk;
                }
                YUV_422 => {
                    cy |= (nb & 0xf) << (blk * 4);
                    const SH: [i32; 4] = [0, 1, 4, 5];
                    for k in 0..2 {
                        if (nb >> (k + 4)) & 1 != 0 {
                            let mut code = 5;
                            if b.bit() == 1 {
                                code = 1;
                            } else if b.bit() == 1 {
                                code = 4;
                            }
                            code <<= SH[blk];
                            if k == 0 {
                                cu |= code;
                            } else {
                                cv |= code;
                            }
                        }
                    }
                }
                _ => cy |= nb << (blk * 4),
            }
        }
        sc.mb.diff_cbp[i] = cy;
        if cf == YUV_420 || cf == YUV_444 || cf == YUV_422 {
            sc.mb.diff_cbp[1] = cu;
            sc.mb.diff_cbp[2] = cv;
        }
    }
}

fn num_ones(i: i32) -> i32 {
    (i & 0xffff).count_ones() as i32
}

fn sat32(x: &mut i32) {
    if (*x).wrapping_add(16) as u32 >= 32 {
        *x = if *x < 0 { -16 } else { 15 };
    }
}

fn cbp_model_update(ctx: &mut Ctx, c1: usize, norig: i32) {
    ctx.cbp_count0[c1] += norig - 3;
    sat32(&mut ctx.cbp_count0[c1]);
    ctx.cbp_count1[c1] += 16 - norig - 3;
    sat32(&mut ctx.cbp_count1[c1]);
    ctx.cbp_state[c1] = if ctx.cbp_count0[c1] < 0 {
        if ctx.cbp_count0[c1] < ctx.cbp_count1[c1] {
            1
        } else {
            2
        }
    } else if ctx.cbp_count1[c1] < 0 {
        2
    } else {
        0
    };
}

// predCBPDec
fn pred_cbp(sc: &mut Sc, mbx: usize) {
    let cf = sc.cf;
    let nch = if cf == YUV_420 || cf == YUV_422 { 1 } else { sc.nch };
    let (left, top) = (sc.ctx_left, sc.ctx_top);
    let ctx = &mut sc.ctx[sc.tcol];
    for c in 0..nch {
        let c1 = (c != 0) as usize;
        let mut cbp = sc.mb.diff_cbp[c];
        if ctx.cbp_state[c1] == 0 {
            if left {
                if top {
                    cbp ^= 1;
                } else {
                    cbp ^= (sc.pred_prev[c][mbx].cbp >> 10) & 1;
                }
            } else {
                cbp ^= (sc.pred[c][mbx - 1].cbp >> 5) & 1;
            }
            cbp ^= 0x02 & (cbp << 1);
            cbp ^= 0x10 & (cbp << 3);
            cbp ^= 0x20 & (cbp << 1);
            cbp ^= (cbp & 0x33) << 2;
            cbp ^= (cbp & 0xcc) << 6;
            cbp ^= (cbp & 0x3300) << 2;
        } else if ctx.cbp_state[c1] == 2 {
            cbp ^= 0xffff;
        }
        cbp_model_update(ctx, c1, num_ones(cbp));
        sc.mb.cbp[c] = cbp;
        sc.pred[c][mbx].cbp = cbp;
    }
    if cf == YUV_420 || cf == YUV_422 {
        for c in 1..3 {
            let mut cbp = sc.mb.diff_cbp[c];
            if ctx.cbp_state[1] == 0 {
                if cf == YUV_420 {
                    if left {
                        if top {
                            cbp ^= 1;
                        } else {
                            cbp ^= (sc.pred_prev[c][mbx].cbp >> 2) & 1;
                        }
                    } else {
                        cbp ^= (sc.pred[c][mbx - 1].cbp >> 1) & 1;
                    }
                    cbp ^= 0x02 & (cbp << 1);
                    cbp ^= (cbp & 0x3) << 2;
                } else {
                    if left {
                        if top {
                            cbp ^= 1;
                        } else {
                            cbp ^= (sc.pred_prev[c][mbx].cbp >> 6) & 1;
                        }
                    } else {
                        cbp ^= (sc.pred[c][mbx - 1].cbp >> 1) & 1;
                    }
                    cbp ^= (cbp & 0x1) << 1;
                    cbp ^= (cbp & 0x3) << 2;
                    cbp ^= (cbp & 0xc) << 2;
                    cbp ^= (cbp & 0x30) << 2;
                }
            } else if ctx.cbp_state[1] == 2 {
                cbp ^= if cf == YUV_420 { 0xf } else { 0xff };
            }
            let norig = num_ones(cbp) * if cf == YUV_420 { 4 } else { 2 };
            cbp_model_update(ctx, 1, norig);
            sc.mb.cbp[c] = cbp;
            sc.pred[c][mbx].cbp = cbp;
        }
    }
}

// DecodeCoeffs: highpass coefficients of all blocks into the row buffers.
fn decode_coeffs<'a>(sc: &mut Sc, mbx: usize, b: &mut Bits<'a>, mut fl: Option<&mut Bits<'a>>, dp: Dp) -> R<()> {
    let cf = sc.cf;
    let nch = sc.nch;
    let planes = if cf == YUV_420 || cf == YUV_422 { 1 } else { nch };
    let t = &sc.tiles[sc.tcol];
    let ctx = &mut sc.ctx[sc.tcol];
    let mb = &sc.mb;
    let mut model_bits = ctx.m_ac.bits[0];
    let mut lm = [0i32; 2];
    let mut li = 0;
    let vert = mb.orient == 1;
    let mut chroma = false;
    let nblocks = match cf {
        YUV_420 => 6,
        YUV_422 => 8,
        _ => 4,
    };
    let mut cbpy: i64 = mb.cbp[0] as i64 & 0xffff_ffff;
    if cf == YUV_420 {
        cbpy += ((mb.cbp[1] as i64) << 16) + ((mb.cbp[2] as i64) << 20);
    } else if cf == YUV_422 {
        cbpy += ((mb.cbp[1] as i64) << 16) + ((mb.cbp[2] as i64) << 24);
    }
    let trim = ctx.trim;
    let qidx = mb.qhp as usize;
    for i in 0..planes {
        let mut index = 0usize;
        for blk in 0..nblocks {
            let qch = if planes > 1 {
                i
            } else if blk > 3 {
                if cf == YUV_420 {
                    blk - 3
                } else {
                    blk / 2 - 1
                }
            } else {
                0
            };
            let qp = t.hp.get(qidx).map(|q| q[qch & 15].qp).unwrap_or(1);
            for sub in 0..4 {
                let (buf, off) = if blk >= 4 {
                    if cf == YUV_420 {
                        (blk - 3, BLK_OFFSET_UV[sub])
                    } else {
                        (1 + (1 & (blk >> 1)), (blk & 1) * 32 + BLK_OFFSET_UV_422[sub])
                    }
                } else {
                    (i, BLK_OFFSET[index & 15])
                };
                let base = PAD + mbx * (if buf == 0 { 256 } else { chroma_stride(cf) }) + off;
                let row = &mut sc.a1[buf];
                let Some(coef) = row.get_mut(base..base + 16) else {
                    return Err("JPEG XR buffer error".into());
                };
                let scan = if vert { &mut ctx.scan_v } else { &mut ctx.scan_h };
                let n = decode_block_adaptive(
                    cbpy & 1 != 0,
                    chroma,
                    &mut ctx.ah,
                    b,
                    fl.as_deref_mut(),
                    coef,
                    scan,
                    model_bits,
                    trim,
                    qp,
                    dp.skip_flex,
                );
                if n > 16 {
                    return Err("bad JPEG XR highpass block".into());
                }
                lm[li] += n as i32;
                index += 1;
                cbpy >>= 1;
            }
            if blk == 3 {
                model_bits = ctx.m_ac.bits[1];
                li = 1;
                chroma = true;
            }
        }
        cbpy = mb.cbp[(i + 1) & 15] as i64 & 0xffff_ffff;
    }
    update_model(cf, nch, &mut lm, &mut ctx.m_ac);
    Ok(())
}

// DecodeMacroblockHighpass
fn decode_mb_hp<'a>(sc: &mut Sc, mbx: usize, b: &mut Bits<'a>, fl: Option<&mut Bits<'a>>, dp: Dp) -> R<()> {
    {
        let ctx = &mut sc.ctx[sc.tcol];
        if sc.reset_rgi {
            ctx.scan_h[0].total = MAXTOTAL;
            ctx.scan_v[0].total = MAXTOTAL;
            for k in 1..16 {
                ctx.scan_h[k].total = 34 - 2 * k as u32;
                ctx.scan_v[k].total = 34 - 2 * k as u32;
            }
        }
        let t = &sc.tiles[sc.tcol];
        if !dp.spatial && t.bits_hp > 0 {
            sc.mb.qhp = decode_qp_index(b, t.bits_hp);
            if sc.mb.qhp as usize >= t.hp.len() {
                return Err("bad JPEG XR quantizer index".into());
            }
        } else if t.bits_hp == 0 && t.hp.len() > 1 {
            sc.mb.qhp = sc.mb.qlp;
        }
    }
    decode_cbp(sc, b);
    pred_cbp(sc, mbx);
    decode_coeffs(sc, mbx, b, fl, dp)?;
    if sc.reset_ctx {
        sc.ctx[sc.tcol].adapt_hp();
    }
    Ok(())
}

fn get_ac_pred_mode(mb: &MbInfo, cf: u32) -> i32 {
    let a = |v: i32| v.wrapping_abs();
    let c = &mb.dc[0];
    let mut sh = a(c[1]).wrapping_add(a(c[2])).wrapping_add(a(c[3]));
    let mut sv = a(c[4]).wrapping_add(a(c[8])).wrapping_add(a(c[12]));
    if cf != Y_ONLY && cf != NCOMPONENT {
        let (u, v) = (&mb.dc[1], &mb.dc[2]);
        sh = sh.wrapping_add(a(u[1])).wrapping_add(a(v[1]));
        if cf == YUV_420 {
            sv = sv.wrapping_add(a(u[2])).wrapping_add(a(v[2]));
        } else if cf == YUV_422 {
            sv = sv
                .wrapping_add(a(u[2]))
                .wrapping_add(a(v[2]))
                .wrapping_add(a(u[6]))
                .wrapping_add(a(v[6]));
            sh = sh.wrapping_add(a(u[5])).wrapping_add(a(v[5]));
        } else {
            sv = sv.wrapping_add(a(u[4])).wrapping_add(a(v[4]));
        }
    }
    if (sh as i64) * 4 < sv as i64 {
        1
    } else if (sv as i64) * 4 < sh as i64 {
        0
    } else {
        2
    }
}

fn get_dcac_pred_mode(sc: &Sc, mbx: usize) -> i32 {
    let dcmode;
    if sc.ctx_left && sc.ctx_top {
        dcmode = 3;
    } else if sc.ctx_left {
        dcmode = 1;
    } else if sc.ctx_top {
        dcmode = 0;
    } else {
        let a = |v: i32| (v as i64).abs();
        let il = sc.pred[0][mbx - 1].dc;
        let it = sc.pred_prev[0][mbx].dc;
        let itl = sc.pred_prev[0][mbx - 1].dc;
        let (sh, sv);
        if sc.cf == Y_ONLY || sc.cf == NCOMPONENT {
            sh = a(itl.wrapping_sub(il));
            sv = a(itl.wrapping_sub(it));
        } else {
            let scale = match sc.cf {
                YUV_420 => 8,
                YUV_422 => 4,
                _ => 2,
            };
            let (tu, lu, tlu) = (sc.pred_prev[1][mbx].dc, sc.pred[1][mbx - 1].dc, sc.pred_prev[1][mbx - 1].dc);
            let (tv, lv, tlv) = (sc.pred_prev[2][mbx].dc, sc.pred[2][mbx - 1].dc, sc.pred_prev[2][mbx - 1].dc);
            sh = a(itl.wrapping_sub(il)) * scale + a(tlu.wrapping_sub(lu)) + a(tlv.wrapping_sub(lv));
            sv = a(itl.wrapping_sub(it)) * scale + a(tlu.wrapping_sub(tu)) + a(tlv.wrapping_sub(tv));
        }
        dcmode = if sh * 4 < sv {
            1
        } else if sv * 4 < sh {
            0
        } else {
            2
        };
    }
    let mut admode = 2;
    if dcmode == 1 && sc.mb.qlp == sc.pred_prev[0][mbx].qp {
        admode = 1;
    }
    if dcmode == 0 && sc.mb.qlp == sc.pred[0][mbx - 1].qp {
        admode = 0;
    }
    dcmode + (admode << 2)
}

// predDCACDec
fn pred_dcac(sc: &mut Sc, mbx: usize) {
    let cf = sc.cf;
    let nch = if cf == YUV_420 || cf == YUV_422 { 1 } else { sc.nch };
    let mode = get_dcac_pred_mode(sc, mbx);
    let dcm = mode & 3;
    let adm = mode & 0xc;
    let (pred, prev, mb) = (&sc.pred, &sc.pred_prev, &mut sc.mb);
    for c in 0..nch {
        let o = &mut mb.dc[c];
        if dcm == 1 {
            o[0] = o[0].wrapping_add(prev[c][mbx].dc);
        } else if dcm == 0 {
            o[0] = o[0].wrapping_add(pred[c][mbx - 1].dc);
        } else if dcm == 2 {
            o[0] = o[0].wrapping_add(((pred[c][mbx - 1].dc as i64 + prev[c][mbx].dc as i64) >> 1) as i32);
        }
        if adm == 4 {
            let r = &prev[c][mbx].ad;
            o[4] = o[4].wrapping_add(r[3]);
            o[8] = o[8].wrapping_add(r[4]);
            o[12] = o[12].wrapping_add(r[5]);
        } else if adm == 0 {
            let r = &pred[c][mbx - 1].ad;
            o[1] = o[1].wrapping_add(r[0]);
            o[2] = o[2].wrapping_add(r[1]);
            o[3] = o[3].wrapping_add(r[2]);
        }
    }
    if cf == YUV_420 || cf == YUV_422 {
        for c in 1..3 {
            let o = &mut mb.dc[c];
            if dcm == 1 {
                o[0] = o[0].wrapping_add(prev[c][mbx].dc);
            } else if dcm == 0 {
                o[0] = o[0].wrapping_add(pred[c][mbx - 1].dc);
            } else if dcm == 2 {
                o[0] = o[0].wrapping_add(((pred[c][mbx - 1].dc as i64 + prev[c][mbx].dc as i64 + 1) >> 1) as i32);
            }
            if cf == YUV_420 {
                if adm == 4 {
                    o[2] = o[2].wrapping_add(prev[c][mbx].ad[1]);
                } else if adm == 0 {
                    o[1] = o[1].wrapping_add(pred[c][mbx - 1].ad[0]);
                }
            } else {
                if adm == 4 {
                    o[4] = o[4].wrapping_add(prev[c][mbx].ad[4]);
                    o[2] = o[2].wrapping_add(prev[c][mbx].ad[3]);
                    o[6] = o[6].wrapping_add(o[2]);
                } else if adm == 0 {
                    o[4] = o[4].wrapping_add(pred[c][mbx - 1].ad[4]);
                    o[1] = o[1].wrapping_add(pred[c][mbx - 1].ad[0]);
                    o[5] = o[5].wrapping_add(pred[c][mbx - 1].ad[2]);
                } else if dcm == 1 {
                    o[6] = o[6].wrapping_add(o[2]);
                }
            }
        }
    }
    mb.orient = 2 - get_ac_pred_mode(mb, cf);
}

// dequantizeMacroblock
fn dequantize(sc: &mut Sc, mbx: usize) {
    let cf = sc.cf;
    let t = &sc.tiles[sc.tcol];
    let mb = &sc.mb;
    for i in 0..sc.nch {
        let st = if i == 0 { 256 } else { chroma_stride(cf) };
        let base = PAD + mbx * st;
        let buf = &mut sc.a1[i];
        let o = &mb.dc[i];
        buf[base] = o[0].wrapping_mul(t.dc[i & 15].qp);
        if sc.p.sb != SB_DC_ONLY {
            let q = t.lp.get(mb.qlp as usize).map(|q| q[i & 15].qp).unwrap_or(1);
            if i == 0 || (cf != YUV_422 && cf != YUV_420) {
                for k in 1..16 {
                    buf[base + DCT_INDEX2[k]] = o[k].wrapping_mul(q);
                }
            } else if cf == YUV_422 {
                const P: [usize; 8] = [0, 64, 16, 80, 32, 96, 48, 112];
                for k in 1..8 {
                    buf[base + P[k]] = o[k].wrapping_mul(q);
                }
            } else {
                buf[base + 32] = o[1].wrapping_mul(q);
                buf[base + 16] = o[2].wrapping_mul(q);
                buf[base + 48] = o[3].wrapping_mul(q);
            }
        }
    }
}

// predACDec: highpass prediction inside the macroblock.
fn pred_ac(sc: &mut Sc, mbx: usize) {
    let cf = sc.cf;
    let nch = if cf == YUV_420 || cf == YUV_422 { 1 } else { sc.nch };
    let mode = 2 - sc.mb.orient;
    for i in 0..nch {
        let base = PAD + mbx * 256;
        let s = &mut sc.a1[i];
        if mode == 1 {
            for &bi in &[1usize, 2, 3, 5, 6, 7, 9, 10, 11, 13, 14, 15] {
                let o = base + 16 * bi;
                for k in [2usize, 10, 9] {
                    s[o + k] = s[o + k].wrapping_add(s[o - 16 + k]);
                }
            }
        } else if mode == 0 {
            for j in (64..256).step_by(16) {
                let o = base + j;
                for k in [1usize, 5, 6] {
                    s[o + k] = s[o + k].wrapping_add(s[o - 64 + k]);
                }
            }
        }
    }
    if cf == YUV_420 {
        for c in 1..3 {
            let base = PAD + mbx * 64;
            let s = &mut sc.a1[c];
            if mode == 1 {
                for j in [1usize, 3] {
                    let o = base + 16 * j;
                    for k in [2usize, 10, 9] {
                        s[o + k] = s[o + k].wrapping_add(s[o - 16 + k]);
                    }
                }
            } else if mode == 0 {
                for j in [2usize, 3] {
                    let o = base + 16 * j;
                    for k in [1usize, 5, 6] {
                        s[o + k] = s[o + k].wrapping_add(s[o - 32 + k]);
                    }
                }
            }
        }
    } else if cf == YUV_422 {
        for c in 1..3 {
            let base = PAD + mbx * 128;
            let s = &mut sc.a1[c];
            if mode == 1 {
                for j in 2..8 {
                    let o = base + BLK_OFFSET_UV_422[j];
                    for k in [10usize, 2, 9] {
                        s[o + k] = s[o + k].wrapping_add(s[o - 16 + k]);
                    }
                }
            } else if mode == 0 {
                for j in (1..8).step_by(2) {
                    let o = base + BLK_OFFSET_UV_422[j];
                    for k in [1usize, 5, 6] {
                        s[o + k] = s[o + k].wrapping_add(s[o - 64 + k]);
                    }
                }
            }
        }
    }
}

// updatePredInfo
fn update_pred(sc: &mut Sc, mbx: usize) {
    let cf = sc.cf;
    let nch = if cf == YUV_420 || cf == YUV_422 { 1 } else { sc.nch };
    let mb = &sc.mb;
    for c in 0..nch {
        let p = &mut sc.pred[c][mbx];
        let o = &mb.dc[c];
        p.dc = o[0];
        p.qp = mb.qlp;
        p.ad = [o[1], o[2], o[3], o[4], o[8], o[12]];
    }
    if cf == YUV_420 || cf == YUV_422 {
        for c in 1..3 {
            let p = &mut sc.pred[c][mbx];
            let o = &mb.dc[c];
            p.dc = o[0];
            p.qp = mb.qlp;
            p.ad[0] = o[1];
            p.ad[1] = o[2];
            if cf == YUV_422 {
                p.ad[2] = o[5];
                p.ad[3] = o[6];
                p.ad[4] = o[4];
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Inverse transform and overlap filters (strInvTransform.c). The two macroblock
// rows are addressed like jxrlib's pointers: row (0 = previous, 1 = current)
// and an offset from the start of the row buffer. Arithmetic is done in i64,
// which matches jxrlib for every valid stream and cannot overflow.

#[derive(Clone, Copy)]
struct P(usize, isize);

impl P {
    #[inline]
    fn o(self, d: isize) -> P {
        P(self.0, self.1 + d)
    }
}

struct Rw<'a> {
    r: [&'a mut [i32]; 2],
}

impl Rw<'_> {
    #[inline]
    fn g(&self, p: P) -> i64 {
        let i = p.1 + PAD as isize;
        if i < 0 {
            return 0;
        }
        self.r[p.0].get(i as usize).copied().unwrap_or(0) as i64
    }
    #[inline]
    fn s(&mut self, p: P, v: i64) {
        let i = p.1 + PAD as isize;
        if i >= 0 {
            if let Some(x) = self.r[p.0].get_mut(i as usize) {
                *x = v as i32;
            }
        }
    }
    #[inline]
    fn g4(&self, p: [P; 4]) -> [i64; 4] {
        [self.g(p[0]), self.g(p[1]), self.g(p[2]), self.g(p[3])]
    }
    #[inline]
    fn s4(&mut self, p: [P; 4], v: [i64; 4]) {
        for k in 0..4 {
            self.s(p[k], v[k]);
        }
    }
}

#[inline]
fn dct2x2dn(v: &mut [i64; 16], a: usize, b: usize, c: usize, d: usize) {
    let (mut pa, mut pb, cc, mut pd) = (v[a], v[b], v[c], v[d]);
    pa += pd;
    pb -= cc;
    let t = (pa - pb) >> 1;
    let pc = t - pd;
    pd = t - cc;
    pa -= pd;
    pb += pc;
    v[a] = pa;
    v[b] = pb;
    v[c] = pc;
    v[d] = pd;
}

#[inline]
fn dct2x2up(v: &mut [i64; 16], a: usize, b: usize, c: usize, d: usize) {
    let (mut pa, mut pb, cc, mut pd) = (v[a], v[b], v[c], v[d]);
    pa += pd;
    pb -= cc;
    let t = (pa - pb + 1) >> 1;
    let pc = t - pd;
    pd = t - cc;
    pa -= pd;
    pb += pc;
    v[a] = pa;
    v[b] = pb;
    v[c] = pc;
    v[d] = pd;
}

#[inline]
fn irot2(a: &mut i64, b: &mut i64) {
    *a -= (*b * 3 + 4) >> 3;
    *b += (*a * 3 + 4) >> 3;
}

#[inline]
fn irot1(a: &mut i64, b: &mut i64) {
    *a -= (*b + 1) >> 1;
    *b += (*a + 1) >> 1;
}

fn inv_odd(v: &mut [i64; 16], ia: usize, ib: usize, ic: usize, id: usize) {
    let (mut a, mut b, mut c, mut d) = (v[ia], v[ib], v[ic], v[id]);
    b += d;
    a -= c;
    d -= b >> 1;
    c += (a + 1) >> 1;
    irot2(&mut a, &mut b);
    irot2(&mut c, &mut d);
    c -= (b + 1) >> 1;
    d = ((a + 1) >> 1) - d;
    b += c;
    a -= d;
    v[ia] = a;
    v[ib] = b;
    v[ic] = c;
    v[id] = d;
}

fn inv_odd_odd(v: &mut [i64; 16], ia: usize, ib: usize, ic: usize, id: usize) {
    let (mut a, mut b, mut c, mut d) = (v[ia], v[ib], v[ic], v[id]);
    d += a;
    c -= b;
    let t1 = d >> 1;
    a -= t1;
    let t2 = c >> 1;
    b += t2;
    a -= (b * 3 + 3) >> 3;
    b += (a * 3 + 3) >> 2;
    a -= (b * 3 + 4) >> 3;
    b -= t2;
    a += t1;
    c += b;
    d -= a;
    v[ia] = a;
    v[ib] = -b;
    v[ic] = -c;
    v[id] = d;
}

fn inv_odd_odd_post(x: [i64; 4]) -> [i64; 4] {
    let [mut a, mut b, mut c, mut d] = x;
    d += a;
    c -= b;
    let t1 = d >> 1;
    a -= t1;
    let t2 = c >> 1;
    b += t2;
    a -= (b * 3 + 6) >> 3;
    b += (a * 3 + 2) >> 2;
    a -= (b * 3 + 4) >> 3;
    b -= t2;
    a += t1;
    c += b;
    d -= a;
    [a, b, c, d]
}

// The 4x4 core transform on v (positions in jxrlib's in-block order).
fn idct4x4(v: &mut [i64; 16]) {
    dct2x2up(v, 0, 1, 2, 3);
    inv_odd(v, 5, 4, 7, 6);
    inv_odd(v, 10, 8, 11, 9);
    inv_odd_odd(v, 15, 14, 13, 12);
    dct2x2dn(v, 0, 4, 8, 12);
    dct2x2dn(v, 1, 5, 9, 13);
    dct2x2dn(v, 2, 6, 10, 14);
    dct2x2dn(v, 3, 7, 11, 15);
}

// strIDCT4x4Stage1: one block of 16 contiguous coefficients.
fn idct_stage1(rw: &mut Rw, p: P) {
    let mut v = [0i64; 16];
    for k in 0..16 {
        v[k] = rw.g(p.o(k as isize));
    }
    idct4x4(&mut v);
    for k in 0..16 {
        rw.s(p.o(k as isize), v[k]);
    }
}

// strIDCT4x4Stage2: the block DCs of one macroblock (stride 16). Same
// transform as stage 1 once the samples are mapped to the same positions.
fn idct_stage2(rw: &mut Rw, p: P) {
    // in-block position k of stage 1 <- block offset of stage 2
    const M: [isize; 16] = [0, 64, 16, 80, 192, 128, 208, 144, 48, 112, 32, 96, 240, 176, 224, 160];
    let mut v = [0i64; 16];
    for k in 0..16 {
        v[k] = rw.g(p.o(M[k]));
    }
    idct4x4(&mut v);
    for k in 0..16 {
        rw.s(p.o(M[k]), v[k]);
    }
}

fn normalize_dec(rw: &mut Rw, p: P) {
    for k in 0..16 {
        let q = p.o(16 * k);
        let x = rw.g(q);
        rw.s(q, x + x);
    }
}

fn dct2x2_p(rw: &mut Rw, p: [P; 4], dec: bool) {
    let x = rw.g4(p);
    let mut v = [0i64; 16];
    v[..4].copy_from_slice(&x);
    dct2x2dn(&mut v, 0, 1, 2, 3);
    let m = if dec { 2 } else { 1 };
    rw.s4(p, [v[0] * m, v[1] * m, v[2] * m, v[3] * m]);
}

fn post2(rw: &mut Rw, pa: P, pb: P, alt: bool) {
    let (mut a, mut b) = (rw.g(pa), rw.g(pb));
    if alt {
        b += (a + 2) >> 2;
        a += (b + 1) >> 1;
        a += b >> 5;
        a += b >> 9;
        a += b >> 13;
        b += (a + 2) >> 2;
    } else {
        b += (a + 4) >> 3;
        a += (b + 2) >> 2;
        b += (a + 4) >> 3;
    }
    rw.s(pa, a);
    rw.s(pb, b);
}

fn post2x2(rw: &mut Rw, p: [P; 4], alt: bool) {
    let [mut a, mut b, mut c, mut d] = rw.g4(p);
    a += d;
    b += c;
    d -= (a + 1) >> 1;
    c -= (b + 1) >> 1;
    b += (a + 2) >> 2;
    a += (b + 1) >> 1;
    if alt {
        a += b >> 5;
        a += b >> 9;
        a += b >> 13;
    }
    b += (a + 2) >> 2;
    d += (a + 1) >> 1;
    c += (b + 1) >> 1;
    a -= d;
    b -= c;
    rw.s4(p, [a, b, c, d]);
}

fn hst_dec1_edge(a: &mut i64, d: &mut i64) {
    let (mut x, mut y) = (*a, *d);
    x += y;
    y = (x >> 1) - y;
    x += (y * 3) >> 3;
    y += (x * 3) >> 4;
    y += x >> 7;
    y -= x >> 10;
    x += (y * 3 + 4) >> 3;
    y -= x >> 1;
    x += y;
    *a = x;
    *d = -y;
}

fn post4(rw: &mut Rw, p: [P; 4], alt: bool) {
    let [mut a, mut b, mut c, mut d] = rw.g4(p);
    a += d;
    b += c;
    d -= (a + 1) >> 1;
    c -= (b + 1) >> 1;
    if alt {
        hst_dec1_edge(&mut a, &mut d);
        hst_dec1_edge(&mut b, &mut c);
        irot1(&mut c, &mut d);
        d += (a + 1) >> 1;
        c += (b + 1) >> 1;
        a -= d;
        b -= c;
    } else {
        irot1(&mut c, &mut d);
        d += (a + 1) >> 1;
        c += (b + 1) >> 1;
        a -= d - ((d * 3 + 16) >> 5);
        b -= c - ((c * 3 + 16) >> 5);
        d += (a * 3 + 8) >> 4;
        c += (b * 3 + 8) >> 4;
        a += (d * 3 + 16) >> 5;
        b += (c * 3 + 16) >> 5;
    }
    rw.s4(p, [a, b, c, d]);
}

fn hst_dec1(a: &mut i64, d: &mut i64, alt: bool) {
    let (mut x, mut y) = (*a, *d);
    x += y;
    y = (x >> 1) - y;
    x += (y * 3) >> 3;
    y += (x * 3) >> 4;
    if alt {
        y += x >> 7;
        y -= x >> 10;
    }
    *a = x;
    *d = y;
}

fn hst_dec(a: &mut i64, b: &mut i64, c: &mut i64, d: &mut i64) {
    let (mut x, mut y, mut z, mut w) = (*a, *b, *c, *d);
    y -= z;
    x += (w * 3 + 4) >> 3;
    w -= y >> 1;
    z = ((x - y) >> 1) - z;
    *c = w;
    *d = z;
    *a = x - z;
    *b = y + w;
}

fn clip_dcl(dcl: i64, alt: i64) -> i64 {
    if dcl > 0 {
        if alt > 0 {
            dcl.min(alt)
        } else {
            0
        }
    } else if dcl < 0 {
        if alt < 0 {
            dcl.max(alt)
        } else {
            0
        }
    } else {
        0
    }
}

// The 4x4 overlap filter shared by strPost4x4Stage1Split(_alternate) and
// strPost4x4Stage2Split(_alternate). Operand groups as in jxrlib:
// q0 = p0 side, q2, q1, q3 with q[k] the k-th member of each group.
fn post4x4(rw: &mut Rw, q0: [P; 4], q2: [P; 4], q1: [P; 4], q3: [P; 4], alt: bool, dcl: Option<(i64, bool)>) {
    let mut v0 = rw.g4(q0);
    let mut v1 = rw.g4(q1);
    let mut v2 = rw.g4(q2);
    let mut v3 = rw.g4(q3);
    for k in 0..4 {
        let mut t = [0i64; 16];
        t[0] = v0[k];
        t[1] = v2[k];
        t[2] = v1[k];
        t[3] = v3[k];
        dct2x2dn(&mut t, 0, 1, 2, 3);
        v0[k] = t[0];
        v2[k] = t[1];
        v1[k] = t[2];
        v3[k] = t[3];
    }
    v3 = inv_odd_odd_post(v3);
    {
        let (a, b) = v1.split_at_mut(3);
        irot1(&mut a[2], &mut b[0]);
    }
    {
        let (a, b) = v1.split_at_mut(1);
        irot1(&mut a[0], &mut b[0]);
    }
    {
        let (a, b) = v2.split_at_mut(3);
        irot1(&mut a[1], &mut b[0]);
    }
    {
        let (a, b) = v2.split_at_mut(2);
        irot1(&mut a[0], &mut b[0]);
    }
    for k in 0..4 {
        hst_dec1(&mut v0[k], &mut v3[k], alt);
    }
    for k in 0..4 {
        let (mut a, mut b, mut c, mut d) = (v0[k], v2[k], v1[k], v3[k]);
        hst_dec(&mut a, &mut b, &mut c, &mut d);
        v0[k] = a;
        v2[k] = b;
        v1[k] = c;
        v3[k] = d;
    }
    if let Some((hpqp, absent)) = dcl {
        for k in 0..4 {
            let tmp = (v0[k] + v1[k] + v2[k] + v3[k]) >> 1;
            let mut l = (tmp * 595 + 65536) >> 17;
            if (l.abs() < hpqp && hpqp > 20) || absent {
                let alt_l = (v0[k] - v1[k] - v2[k] + v3[k]) >> 1;
                l = clip_dcl(l, alt_l) >> 1;
                // DCCompensate(p0, p2, p1, p3)
                v0[k] -= l;
                v3[k] -= l;
                v2[k] += l;
                v1[k] += l;
            }
        }
    }
    rw.s4(q0, v0);
    rw.s4(q1, v1);
    rw.s4(q2, v2);
    rw.s4(q3, v3);
}

fn grp(p: P, offs: [isize; 4]) -> [P; 4] {
    [p.o(offs[0]), p.o(offs[1]), p.o(offs[2]), p.o(offs[3])]
}

// strPost4x4Stage1Split(_alternate)
fn post_stage1_split(rw: &mut Rw, p0: P, p1: P, off: isize, alt: bool, dcl: Option<(i64, bool)>) {
    let p2 = p0.o(72 - off);
    let p3 = p1.o(64 - off);
    let q0 = grp(p0.o(12), [0, 1, 2, 3]);
    let q1 = grp(p1.o(4), [0, 1, 2, 3]);
    let q2 = grp(p2, [0, 1, 2, 3]);
    let q3 = grp(p3, [0, 1, 2, 3]);
    post4x4(rw, q0, q2, q1, q3, alt, dcl);
}

fn post_stage1(rw: &mut Rw, p: P, off: isize, alt: bool, dcl: Option<(i64, bool)>) {
    post_stage1_split(rw, p, p.o(16), off, alt, dcl);
}

// strPost4x4Stage2Split(_alternate)
fn post_stage2_split(rw: &mut Rw, p0: P, p1: P, alt: bool) {
    let q0 = [p0.o(-96), p0.o(-32), p0.o(-80), p0.o(-16)];
    let q2 = [p0.o(96), p0.o(32), p0.o(112), p0.o(48)];
    let q1 = [p1.o(-112), p1.o(-48), p1.o(-128), p1.o(-64)];
    let q3 = [p1.o(80), p1.o(16), p1.o(64), p1.o(0)];
    // jxrlib applies the rotations of stage 2 to a differently ordered
    // operand set; reorder q3/q1/q2 so post4x4 sees the same structure.
    post4x4_stage2(rw, q0, q2, q1, q3, alt);
}

// Stage 2 differs from post4x4 only in which members the rotations pair.
fn post4x4_stage2(rw: &mut Rw, q0: [P; 4], q2: [P; 4], q1: [P; 4], q3: [P; 4], alt: bool) {
    let mut v0 = rw.g4(q0);
    let mut v1 = rw.g4(q1);
    let mut v2 = rw.g4(q2);
    let mut v3 = rw.g4(q3);
    for k in 0..4 {
        let mut t = [0i64; 16];
        t[0] = v0[k];
        t[1] = v2[k];
        t[2] = v1[k];
        t[3] = v3[k];
        dct2x2dn(&mut t, 0, 1, 2, 3);
        v0[k] = t[0];
        v2[k] = t[1];
        v1[k] = t[2];
        v3[k] = t[3];
    }
    // invOddOddPost(p1 + 0, p1 + 64, p1 + 16, p1 + 80) = (q3[3], q3[2], q3[1], q3[0])
    let r = inv_odd_odd_post([v3[3], v3[2], v3[1], v3[0]]);
    v3 = [r[3], r[2], r[1], r[0]];
    // IROTATE1(p0[48], p0[32]) = (q2[3], q2[1]); (p0[112], p0[96]) = (q2[2], q2[0])
    {
        let (mut a, mut b) = (v2[3], v2[1]);
        irot1(&mut a, &mut b);
        v2[3] = a;
        v2[1] = b;
        let (mut a, mut b) = (v2[2], v2[0]);
        irot1(&mut a, &mut b);
        v2[2] = a;
        v2[0] = b;
    }
    // IROTATE1(p1[-64], p1[-128]) = (q1[3], q1[2]); (p1[-48], p1[-112]) = (q1[1], q1[0])
    {
        let (mut a, mut b) = (v1[3], v1[2]);
        irot1(&mut a, &mut b);
        v1[3] = a;
        v1[2] = b;
        let (mut a, mut b) = (v1[1], v1[0]);
        irot1(&mut a, &mut b);
        v1[1] = a;
        v1[0] = b;
    }
    for k in 0..4 {
        hst_dec1(&mut v0[k], &mut v3[k], alt);
    }
    // strHSTdec(p0 - 96, p1 - 112, p0 + 96, p1 + 80) = (q0, q1, q2, q3)
    for k in 0..4 {
        let (mut a, mut b, mut c, mut d) = (v0[k], v1[k], v2[k], v3[k]);
        hst_dec(&mut a, &mut b, &mut c, &mut d);
        v0[k] = a;
        v1[k] = b;
        v2[k] = c;
        v3[k] = d;
    }
    rw.s4(q0, v0);
    rw.s4(q1, v1);
    rw.s4(q2, v2);
    rw.s4(q3, v3);
}

fn row_ptrs(r0: P, r1: P, d: isize) -> (P, P) {
    (r0.o(d), r1.o(d))
}

// invTransformMacroblock (subversion 0)
fn transform_mb(sc: &mut Sc, mbx: usize, mby: usize, mbw: usize, mbh: usize, ol: u32) {
    let cf = sc.cf;
    let left = mbx == 0;
    let right = mbx == mbw;
    let top = mby == 0;
    let bottom = mby == mbh;
    let tob = top || bottom;
    let lor = left || right;
    let bor = bottom || right;
    let nch = if cf == YUV_420 || cf == YUV_422 { 1 } else { sc.nch };
    let hp_absent = sc.p.sb == SB_NO_HIGHPASS || sc.p.sb == SB_DC_ONLY;
    let tile = &sc.tiles[sc.tcol];
    let qhp = sc.mb.qhp as usize;
    let hpqp = |i: usize| -> i64 {
        if hp_absent {
            255
        } else {
            tile.hp.get(qhp).map(|q| q[i & 15].qp as i64).unwrap_or(1)
        }
    };
    for i in 0..nch {
        let st = sc.stride(i) as isize;
        let hq = hpqp(i);
        let dcl = Some((hq, hp_absent));
        let (b0, b1) = (&mut sc.a0[i], &mut sc.a1[i]);
        let mut rw = Rw { r: [b0, b1] };
        let (p0, p1) = row_ptrs(P(0, 0), P(1, 0), mbx as isize * st);
        if !bor {
            idct_stage2(&mut rw, p1);
            if sc.p.scaled && i != 0 {
                normalize_dec(&mut rw, p1);
            }
        }
        if ol == OL_TWO {
            if lor && !tob {
                let j = if left { 0 } else { -128 };
                post4(&mut rw, [p0.o(j + 32), p0.o(j + 48), p1.o(j), p1.o(j + 16)], false);
                post4(&mut rw, [p0.o(j + 96), p0.o(j + 112), p1.o(j + 64), p1.o(j + 80)], false);
            }
            if !lor {
                if tob {
                    let p = if top { p1 } else { p0.o(32) };
                    post4(&mut rw, [p.o(-128), p.o(-64), p, p.o(64)], false);
                    post4(&mut rw, [p.o(-112), p.o(-48), p.o(16), p.o(80)], false);
                } else {
                    post_stage2_split(&mut rw, p0, p1, false);
                }
            }
        }
        if !top {
            let mut j = if left { 32 } else { -96 };
            while j < if right { 32 } else { 160 } {
                idct_stage1(&mut rw, p0.o(j));
                idct_stage1(&mut rw, p0.o(j + 16));
                j += 64;
            }
        }
        if !bottom {
            let mut j = if left { 0 } else { -128 };
            while j < if right { 0 } else { 128 } {
                idct_stage1(&mut rw, p1.o(j));
                idct_stage1(&mut rw, p1.o(j + 16));
                j += 64;
            }
        }
        if ol != OL_NONE {
            if lor {
                let j = if left { 10 } else { -64 + 14 };
                if !top {
                    let p = p0.o(16 + j);
                    post4(&mut rw, [p, p.o(-2), p.o(6), p.o(8)], false);
                    post4(&mut rw, [p.o(1), p.o(-1), p.o(7), p.o(9)], false);
                    post4(&mut rw, [p.o(16), p.o(14), p.o(22), p.o(24)], false);
                    post4(&mut rw, [p.o(17), p.o(15), p.o(23), p.o(25)], false);
                }
                if !bottom {
                    let p = p1.o(j);
                    post4(&mut rw, [p, p.o(-2), p.o(6), p.o(8)], false);
                    post4(&mut rw, [p.o(1), p.o(-1), p.o(7), p.o(9)], false);
                }
                if !tob {
                    post4(&mut rw, [p0.o(48 + j), p0.o(48 + j - 2), p1.o(j - 10), p1.o(j - 8)], false);
                    post4(&mut rw, [p0.o(48 + j + 1), p0.o(48 + j - 1), p1.o(j - 9), p1.o(j - 7)], false);
                }
            }
            let mut j = if left { 0 } else { -192 };
            let jend = if right { -64 } else { 64 };
            while j < jend {
                if top {
                    let p = p1.o(j);
                    post4(&mut rw, [p.o(5), p.o(4), p.o(64), p.o(65)], false);
                    post4(&mut rw, [p.o(7), p.o(6), p.o(66), p.o(67)], false);
                    post_stage1(&mut rw, p1.o(j), 0, false, dcl);
                } else if bottom {
                    post_stage1(&mut rw, p0.o(16 + j), 0, false, dcl);
                    post_stage1(&mut rw, p0.o(32 + j), 0, false, dcl);
                    let p = p0.o(48 + j);
                    post4(&mut rw, [p.o(15), p.o(14), p.o(74), p.o(75)], false);
                    post4(&mut rw, [p.o(13), p.o(12), p.o(72), p.o(73)], false);
                } else {
                    post_stage1(&mut rw, p0.o(16 + j), 0, false, dcl);
                    post_stage1(&mut rw, p0.o(32 + j), 0, false, dcl);
                    post_stage1_split(&mut rw, p0.o(48 + j), p1.o(j), 0, false, dcl);
                    post_stage1(&mut rw, p1.o(j), 0, false, dcl);
                }
                j += 64;
            }
        }
    }

    if cf == YUV_420 {
        for i in 0..2 {
            let hq = hpqp(i);
            let dcl = Some((hq, hp_absent));
            let (b0, b1) = (&mut sc.a0[1 + i], &mut sc.a1[1 + i]);
            let mut rw = Rw { r: [b0, b1] };
            let (p0, p1) = row_ptrs(P(0, 0), P(1, 0), mbx as isize * 64);
            if !bor {
                dct2x2_p(&mut rw, [p1, p1.o(32), p1.o(16), p1.o(48)], sc.p.scaled);
            }
            if ol == OL_TWO {
                if lor && !tob {
                    let j = if left { 0 } else { -32 };
                    post2(&mut rw, p0.o(j + 16), p1.o(j), false);
                }
                if !lor {
                    if tob {
                        let p = if top { p1 } else { p0.o(16) };
                        post2(&mut rw, p.o(-32), p, false);
                    } else {
                        post2x2(&mut rw, [p0.o(-16), p0.o(16), p1.o(-32), p1], false);
                    }
                }
            }
            if !top {
                let mut j = if left { 16 } else { -16 };
                while j < if right { 16 } else { 48 } {
                    idct_stage1(&mut rw, p0.o(j));
                    j += 32;
                }
            }
            if !bottom {
                let mut j = if left { 0 } else { -32 };
                while j < if right { 0 } else { 32 } {
                    idct_stage1(&mut rw, p1.o(j));
                    j += 32;
                }
            }
            if ol != OL_NONE {
                if !left && !top {
                    let jend = if right { -16 } else { 16 };
                    let mut j = -48;
                    while j < jend {
                        if bottom {
                            let p = p0.o(j);
                            post4(&mut rw, [p.o(15), p.o(14), p.o(42), p.o(43)], false);
                            post4(&mut rw, [p.o(13), p.o(12), p.o(40), p.o(41)], false);
                        } else {
                            post_stage1_split(&mut rw, p0.o(j), p1.o(j - 16), 32, false, dcl);
                        }
                        j += 32;
                    }
                    if right {
                        if !bottom {
                            post4(&mut rw, [p0.o(-2), p0.o(-4), p1.o(-28), p1.o(-26)], false);
                            post4(&mut rw, [p0.o(-1), p0.o(-3), p1.o(-27), p1.o(-25)], false);
                        }
                        post4(&mut rw, [p0.o(-18), p0.o(-20), p0.o(-12), p0.o(-10)], false);
                        post4(&mut rw, [p0.o(-17), p0.o(-19), p0.o(-11), p0.o(-9)], false);
                    } else {
                        post_stage1(&mut rw, p0.o(-32), 32, false, dcl);
                    }
                    post_stage1(&mut rw, p0.o(-64), 32, false, dcl);
                } else if top {
                    let mut j = if left { 0 } else { -64 };
                    while j < if right { -32 } else { 0 } {
                        let p = p1.o(j + 4);
                        post4(&mut rw, [p.o(1), p, p.o(28), p.o(29)], false);
                        post4(&mut rw, [p.o(3), p.o(2), p.o(30), p.o(31)], false);
                        j += 32;
                    }
                } else if left {
                    if !bottom {
                        post4(&mut rw, [p0.o(26), p0.o(24), p1, p1.o(2)], false);
                        post4(&mut rw, [p0.o(27), p0.o(25), p1.o(1), p1.o(3)], false);
                    }
                    post4(&mut rw, [p0.o(10), p0.o(8), p0.o(16), p0.o(18)], false);
                    post4(&mut rw, [p0.o(11), p0.o(9), p0.o(17), p0.o(19)], false);
                }
            }
        }
    }

    if cf == YUV_422 {
        for i in 0..2 {
            let hq = hpqp(i);
            let dcl = Some((hq, hp_absent));
            let (b0, b1) = (&mut sc.a0[1 + i], &mut sc.a1[1 + i]);
            let mut rw = Rw { r: [b0, b1] };
            let (p0, p1) = row_ptrs(P(0, 0), P(1, 0), mbx as isize * 128);
            if !bor {
                let a = rw.g(p1) - ((rw.g(p1.o(32)) + 1) >> 1);
                rw.s(p1, a);
                let c = rw.g(p1.o(32)) + a;
                rw.s(p1.o(32), c);
                dct2x2_p(&mut rw, [p1, p1.o(64), p1.o(16), p1.o(80)], sc.p.scaled);
                dct2x2_p(&mut rw, [p1.o(32), p1.o(96), p1.o(48), p1.o(112)], sc.p.scaled);
            }
            if ol == OL_TWO {
                if !bottom {
                    if lor {
                        if !top {
                            let j = if left { 0 } else { -64 };
                            post2(&mut rw, p0.o(48 + j), p1.o(j), false);
                        }
                        let j = if left { 16 } else { -48 };
                        post2(&mut rw, p1.o(j), p1.o(j + 16), false);
                    } else {
                        if top {
                            post2(&mut rw, p1.o(-64), p1, false);
                        } else {
                            post2x2(&mut rw, [p0.o(-16), p0.o(48), p1.o(-64), p1], false);
                        }
                        post2x2(&mut rw, [p1.o(-48), p1.o(16), p1.o(-32), p1.o(32)], false);
                    }
                } else if !lor {
                    post2(&mut rw, p0.o(-16), p0.o(48), false);
                }
            }
            if !top {
                let mut j = if left { 48 } else { -16 };
                while j < if right { 48 } else { 112 } {
                    idct_stage1(&mut rw, p0.o(j));
                    j += 64;
                }
            }
            if !bottom {
                let mut j = if left { 0 } else { -64 };
                while j < if right { 0 } else { 64 } {
                    idct_stage1(&mut rw, p1.o(j));
                    idct_stage1(&mut rw, p1.o(j + 16));
                    idct_stage1(&mut rw, p1.o(j + 32));
                    j += 64;
                }
            }
            if ol != OL_NONE {
                let jstart = if left { 0 } else { -128 };
                let jend = if right { -64 } else { 0 };
                if !top {
                    if lor {
                        let j = if left { 32 + 10 } else { -32 + 14 };
                        let p = p0.o(j);
                        post4(&mut rw, [p, p.o(-2), p.o(6), p.o(8)], false);
                        post4(&mut rw, [p.o(1), p.o(-1), p.o(7), p.o(9)], false);
                    }
                    let mut j = jstart;
                    while j < jend {
                        post_stage1(&mut rw, p0.o(j + 32), 0, false, dcl);
                        j += 64;
                    }
                }
                if !bottom {
                    if lor {
                        let j = if left { 10 } else { -64 + 14 };
                        let mut p = p1.o(j);
                        post4(&mut rw, [p, p.o(-2), p.o(6), p.o(8)], false);
                        post4(&mut rw, [p.o(1), p.o(-1), p.o(7), p.o(9)], false);
                        p = p.o(16);
                        post4(&mut rw, [p, p.o(-2), p.o(6), p.o(8)], false);
                        post4(&mut rw, [p.o(1), p.o(-1), p.o(7), p.o(9)], false);
                    }
                    let mut j = jstart;
                    while j < jend {
                        post_stage1(&mut rw, p1.o(j), 0, false, dcl);
                        post_stage1(&mut rw, p1.o(j + 16), 0, false, dcl);
                        j += 64;
                    }
                }
                if tob {
                    let p = if top { p1.o(5) } else { p0.o(48 + 13) };
                    let mut j = jstart;
                    while j < jend {
                        post4(&mut rw, [p.o(j), p.o(j - 1), p.o(j + 59), p.o(j + 60)], false);
                        post4(&mut rw, [p.o(j + 2), p.o(j + 1), p.o(j + 61), p.o(j + 62)], false);
                        j += 64;
                    }
                } else {
                    if lor {
                        let j = if left { 0 } else { -64 + 4 };
                        post4(&mut rw, [p0.o(j + 58), p0.o(j + 56), p1.o(j), p1.o(j + 2)], false);
                        post4(&mut rw, [p0.o(j + 59), p0.o(j + 57), p1.o(j + 1), p1.o(j + 3)], false);
                    }
                    let mut j = jstart;
                    while j < jend {
                        post_stage1_split(&mut rw, p0.o(j + 48), p1.o(j), 0, false, dcl);
                        j += 64;
                    }
                }
            }
        }
    }
}

// invTransformMacroblock_alteredOperators_hard (subversions 1 and 9)
fn transform_mb_alt(sc: &mut Sc, mbx: usize, mby: usize, mbw: usize, mbh: usize, ol: u32, h: &ImgHdr) {
    let cf = sc.cf;
    let left = mbx == 0;
    let right = mbx == mbw;
    let top = mby == 0;
    let bottom = mby == mbh;
    let tob = top || bottom;
    let lor = left || right;
    let bor = bottom || right;
    let left_adj = mbx == 1;
    let right_adj = mbx + 1 == mbw;
    let nh = h.tile_y.len() - 1;
    let nv = h.tile_x.len() - 1;
    if h.hard_tiles {
        // jxrlib's (asymmetric) tile boundary tracking, kept as is.
        if mbx == 0 {
            sc.vert_tb = false;
            sc.t_tiley = 0;
        }
        sc.one_left = false;
        sc.one_right = false;
        let ty = sc.t_tiley;
        if ty > 0 && ty <= nh && mbx.wrapping_sub(1) == h.tile_y[ty] {
            sc.one_right = true;
        }
        if ty < nh && mbx == h.tile_y[ty + 1] {
            sc.vert_tb = true;
            sc.t_tiley += 1;
        } else {
            sc.vert_tb = false;
        }
        let ty = sc.t_tiley;
        if ty < nh && mbx + 1 == h.tile_y[ty + 1] {
            sc.one_left = true;
        }
        if mby == 0 {
            sc.hori_tb = false;
            sc.t_tilex = 0;
        } else if sc.t_mby != mby && sc.t_tilex < nv && mby == h.tile_x[sc.t_tilex + 1] {
            sc.hori_tb = true;
            sc.t_tilex += 1;
        } else if sc.t_mby != mby {
            sc.hori_tb = false;
        }
    } else {
        sc.vert_tb = false;
        sc.hori_tb = false;
        sc.one_left = false;
        sc.one_right = false;
    }
    sc.t_mbx = mbx;
    sc.t_mby = mby;
    let vtb = sc.vert_tb;
    let htb = sc.hori_tb;
    let one_left = sc.one_left;
    let one_right = sc.one_right;
    let nch = if cf == YUV_420 || cf == YUV_422 { 1 } else { sc.nch };
    let a = true;

    for i in 0..nch {
        let st = sc.stride(i) as isize;
        let (b0, b1) = (&mut sc.a0[i], &mut sc.a1[i]);
        let mut rw = Rw { r: [b0, b1] };
        let (p0, p1) = row_ptrs(P(0, 0), P(1, 0), mbx as isize * st);
        if !bor {
            idct_stage2(&mut rw, p1);
            if sc.p.scaled && i != 0 {
                normalize_dec(&mut rw, p1);
            }
        }
        if ol == OL_TWO {
            if (top || htb) && (left || vtb) {
                post4(&mut rw, [p1, p1.o(64), p1.o(16), p1.o(80)], a);
            }
            if (top || htb) && (right || vtb) {
                post4(&mut rw, [p1.o(-128), p1.o(-64), p1.o(-112), p1.o(-48)], a);
            }
            if (bottom || htb) && (left || vtb) {
                post4(&mut rw, [p0.o(32), p0.o(96), p0.o(48), p0.o(112)], a);
            }
            if (bottom || htb) && (right || vtb) {
                post4(&mut rw, [p0.o(-96), p0.o(-32), p0.o(-80), p0.o(-16)], a);
            }
            if (lor || vtb) && (!tob && !htb) {
                if left || vtb {
                    post4(&mut rw, [p0.o(32), p0.o(48), p1, p1.o(16)], a);
                    post4(&mut rw, [p0.o(96), p0.o(112), p1.o(64), p1.o(80)], a);
                }
                if right || vtb {
                    let j = -128;
                    post4(&mut rw, [p0.o(j + 32), p0.o(j + 48), p1.o(j), p1.o(j + 16)], a);
                    post4(&mut rw, [p0.o(j + 96), p0.o(j + 112), p1.o(j + 64), p1.o(j + 80)], a);
                }
            }
            if !lor {
                if (tob || htb) && !vtb {
                    if top || htb {
                        let p = p1;
                        post4(&mut rw, [p.o(-128), p.o(-64), p, p.o(64)], a);
                        post4(&mut rw, [p.o(-112), p.o(-48), p.o(16), p.o(80)], a);
                    }
                    if bottom || htb {
                        let p = p0.o(32);
                        post4(&mut rw, [p.o(-128), p.o(-64), p, p.o(64)], a);
                        post4(&mut rw, [p.o(-112), p.o(-48), p.o(16), p.o(80)], a);
                    }
                }
                if !tob && !htb && !vtb {
                    post_stage2_split(&mut rw, p0, p1, a);
                }
            }
        }
        if !top {
            let mut j = if left { 32 } else { -96 };
            while j < if right { 32 } else { 160 } {
                idct_stage1(&mut rw, p0.o(j));
                idct_stage1(&mut rw, p0.o(j + 16));
                j += 64;
            }
        }
        if !bottom {
            let mut j = if left { 0 } else { -128 };
            while j < if right { 0 } else { 128 } {
                idct_stage1(&mut rw, p1.o(j));
                idct_stage1(&mut rw, p1.o(j + 16));
                j += 64;
            }
        }
        if ol != OL_NONE {
            if lor || vtb {
                if (top || htb) && (left || vtb) {
                    post4(&mut rw, [p1, p1.o(1), p1.o(2), p1.o(3)], a);
                }
                if (top || htb) && (right || vtb) {
                    post4(&mut rw, [p1.o(-59), p1.o(-60), p1.o(-57), p1.o(-58)], a);
                }
                if (bottom || htb) && (left || vtb) {
                    post4(&mut rw, [p0.o(58), p0.o(59), p0.o(56), p0.o(57)], a);
                }
                if (bottom || htb) && (right || vtb) {
                    post4(&mut rw, [p0.o(-1), p0.o(-2), p0.o(-3), p0.o(-4)], a);
                }
                for side in 0..2 {
                    let on = if side == 0 { left || vtb } else { right || vtb };
                    if !on {
                        continue;
                    }
                    let j = if side == 0 { 10 } else { -64 + 14 };
                    if !top {
                        let p = p0.o(16 + j);
                        post4(&mut rw, [p, p.o(-2), p.o(6), p.o(8)], a);
                        post4(&mut rw, [p.o(1), p.o(-1), p.o(7), p.o(9)], a);
                        post4(&mut rw, [p.o(16), p.o(14), p.o(22), p.o(24)], a);
                        post4(&mut rw, [p.o(17), p.o(15), p.o(23), p.o(25)], a);
                    }
                    if !bottom {
                        let p = p1.o(j);
                        post4(&mut rw, [p, p.o(-2), p.o(6), p.o(8)], a);
                        post4(&mut rw, [p.o(1), p.o(-1), p.o(7), p.o(9)], a);
                    }
                    if !tob && !htb {
                        post4(&mut rw, [p0.o(48 + j), p0.o(48 + j - 2), p1.o(j - 10), p1.o(j - 8)], a);
                        post4(&mut rw, [p0.o(48 + j + 1), p0.o(48 + j - 1), p1.o(j - 9), p1.o(j - 7)], a);
                    }
                }
            }
            let jstart = if left { 0 } else { -192 };
            let jend = if right { -64 } else { 64 };
            if top || htb {
                let mut j = jstart;
                while j < jend {
                    if !vtb || j != -64 {
                        let p = p1.o(j);
                        post4(&mut rw, [p.o(5), p.o(4), p.o(64), p.o(65)], a);
                        post4(&mut rw, [p.o(7), p.o(6), p.o(66), p.o(67)], a);
                        post_stage1(&mut rw, p1.o(j), 0, a, None);
                    }
                    j += 64;
                }
            }
            if bottom || htb {
                let mut j = jstart;
                while j < jend {
                    if !vtb || j != -64 {
                        post_stage1(&mut rw, p0.o(16 + j), 0, a, None);
                        post_stage1(&mut rw, p0.o(32 + j), 0, a, None);
                        let p = p0.o(48 + j);
                        post4(&mut rw, [p.o(15), p.o(14), p.o(74), p.o(75)], a);
                        post4(&mut rw, [p.o(13), p.o(12), p.o(72), p.o(73)], a);
                    }
                    j += 64;
                }
            }
            if !top && !bottom && !htb {
                let mut j = jstart;
                while j < jend {
                    if !vtb || j != -64 {
                        post_stage1(&mut rw, p0.o(16 + j), 0, a, None);
                        post_stage1(&mut rw, p0.o(32 + j), 0, a, None);
                        post_stage1_split(&mut rw, p0.o(48 + j), p1.o(j), 0, a, None);
                        post_stage1(&mut rw, p1.o(j), 0, a, None);
                    }
                    j += 64;
                }
            }
        }
    }

    if cf == YUV_420 {
        for i in 0..2 {
            let mut pb = sc.pred_before[i];
            let mut pa = sc.pred_after[i];
            let (b0, b1) = (&mut sc.a0[1 + i], &mut sc.a1[1 + i]);
            let mut rw = Rw { r: [b0, b1] };
            let (p0, p1) = row_ptrs(P(0, 0), P(1, 0), mbx as isize * 64);
            if !bor {
                dct2x2_p(&mut rw, [p1, p1.o(32), p1.o(16), p1.o(48)], sc.p.scaled);
            }
            if ol == OL_TWO {
                let diff = |rw: &mut Rw, x: P, v: i64| {
                    let t = rw.g(x) - v;
                    rw.s(x, t);
                };
                if (left_adj || one_right) && (top || htb) {
                    let v = rw.g(p1.o(-64 + 32));
                    diff(&mut rw, p1.o(-64), v);
                }
                if (right_adj || one_left) && (top || htb) {
                    pb[0] = rw.g(p1) as i32;
                }
                if (right || vtb) && (top || htb) {
                    diff(&mut rw, p1.o(-64 + 32), pb[0] as i64);
                }
                if (left_adj || one_right) && (bottom || htb) {
                    let v = rw.g(p0.o(-64 + 48));
                    diff(&mut rw, p0.o(-64 + 16), v);
                }
                if (right_adj || one_left) && (bottom || htb) {
                    pb[1] = rw.g(p0.o(16)) as i32;
                }
                if (right || vtb) && (bottom || htb) {
                    diff(&mut rw, p0.o(-64 + 48), pb[1] as i64);
                }
                if (lor || vtb) && !tob && !htb {
                    if left || vtb {
                        post2(&mut rw, p0.o(16), p1, a);
                    }
                    if right || vtb {
                        post2(&mut rw, p0.o(-32 + 16), p1.o(-32), a);
                    }
                }
                if !lor {
                    if (tob || htb) && !vtb {
                        if top || htb {
                            post2(&mut rw, p1.o(-32), p1, a);
                        }
                        if bottom || htb {
                            post2(&mut rw, p0.o(16 - 32), p0.o(16), a);
                        }
                    } else if !tob && !htb && !vtb {
                        post2x2(&mut rw, [p0.o(-16), p0.o(16), p1.o(-32), p1], a);
                    }
                }
                if (left_adj || one_right) && (top || htb) {
                    let v = rw.g(p1.o(-64 + 32));
                    diff(&mut rw, p1.o(-64), -v);
                }
                if (right_adj || one_left) && (top || htb) {
                    pa[0] = rw.g(p1) as i32;
                }
                if (right || vtb) && (top || htb) {
                    diff(&mut rw, p1.o(-64 + 32), -(pa[0] as i64));
                }
                if (left_adj || one_right) && (bottom || htb) {
                    let v = rw.g(p0.o(-64 + 48));
                    diff(&mut rw, p0.o(-64 + 16), -v);
                }
                if (right_adj || one_left) && (bottom || htb) {
                    pa[1] = rw.g(p0.o(16)) as i32;
                }
                if (right || vtb) && (bottom || htb) {
                    diff(&mut rw, p0.o(-64 + 48), -(pa[1] as i64));
                }
            }
            if !top {
                let mut j = if left {
                    48
                } else if left_adj || one_right {
                    -48
                } else {
                    -16
                };
                while j < if right || vtb { 16 } else { 48 } {
                    idct_stage1(&mut rw, p0.o(j));
                    j += 32;
                }
            }
            if !bottom {
                let mut j = if left {
                    32
                } else if left_adj || one_right {
                    -64
                } else {
                    -32
                };
                while j < if right || vtb { 0 } else { 32 } {
                    idct_stage1(&mut rw, p1.o(j));
                    j += 32;
                }
            }
            if ol != OL_NONE {
                if (top || htb) && (left_adj || one_right) {
                    post4(&mut rw, [p1.o(-64), p1.o(-63), p1.o(-62), p1.o(-61)], a);
                }
                if (top || htb) && (right || vtb) {
                    post4(&mut rw, [p1.o(-27), p1.o(-28), p1.o(-25), p1.o(-26)], a);
                }
                if (bottom || htb) && (left_adj || one_right) {
                    let q = p0.o(-64 + 16);
                    post4(&mut rw, [q.o(10), q.o(11), q.o(8), q.o(9)], a);
                }
                if (bottom || htb) && (right || vtb) {
                    post4(&mut rw, [p0.o(-1), p0.o(-2), p0.o(-3), p0.o(-4)], a);
                }
                if !left && !top {
                    if left_adj || one_right {
                        if !bottom && !htb {
                            post4(&mut rw, [p0.o(-64 + 26), p0.o(-64 + 24), p1.o(-64), p1.o(-64 + 2)], a);
                            post4(&mut rw, [p0.o(-64 + 27), p0.o(-64 + 25), p1.o(-63), p1.o(-64 + 3)], a);
                        }
                        post4(&mut rw, [p0.o(-64 + 10), p0.o(-64 + 8), p0.o(-64 + 16), p0.o(-64 + 18)], a);
                        post4(&mut rw, [p0.o(-64 + 11), p0.o(-64 + 9), p0.o(-64 + 17), p0.o(-64 + 19)], a);
                    }
                    if bottom || htb {
                        let p = p0.o(-48);
                        post4(&mut rw, [p.o(15), p.o(14), p.o(42), p.o(43)], a);
                        post4(&mut rw, [p.o(13), p.o(12), p.o(40), p.o(41)], a);
                        if !right && !vtb {
                            let p = p0.o(-16);
                            post4(&mut rw, [p.o(15), p.o(14), p.o(42), p.o(43)], a);
                            post4(&mut rw, [p.o(13), p.o(12), p.o(40), p.o(41)], a);
                        }
                    } else {
                        post_stage1_split(&mut rw, p0.o(-48), p1.o(-16 - 48), 32, a, None);
                        if !right && !vtb {
                            post_stage1_split(&mut rw, p0.o(-16), p1.o(-16 - 16), 32, a, None);
                        }
                    }
                    if right || vtb {
                        if !bottom && !htb {
                            post4(&mut rw, [p0.o(-2), p0.o(-4), p1.o(-28), p1.o(-26)], a);
                            post4(&mut rw, [p0.o(-1), p0.o(-3), p1.o(-27), p1.o(-25)], a);
                        }
                        post4(&mut rw, [p0.o(-18), p0.o(-20), p0.o(-12), p0.o(-10)], a);
                        post4(&mut rw, [p0.o(-17), p0.o(-19), p0.o(-11), p0.o(-9)], a);
                    } else {
                        post_stage1(&mut rw, p0.o(-32), 32, a, None);
                    }
                    post_stage1(&mut rw, p0.o(-64), 32, a, None);
                }
                if top || htb {
                    if !left {
                        let p = p1.o(-64 + 4);
                        post4(&mut rw, [p.o(1), p, p.o(28), p.o(29)], a);
                        post4(&mut rw, [p.o(3), p.o(2), p.o(30), p.o(31)], a);
                    }
                    if !left && !right && !vtb {
                        let p = p1.o(-32 + 4);
                        post4(&mut rw, [p.o(1), p, p.o(28), p.o(29)], a);
                        post4(&mut rw, [p.o(3), p.o(2), p.o(30), p.o(31)], a);
                    }
                }
            }
            sc.pred_before[i] = pb;
            sc.pred_after[i] = pa;
        }
    }

    if cf == YUV_422 {
        for i in 0..2 {
            let mut pb = sc.pred_before[i];
            let mut pa = sc.pred_after[i];
            let (b0, b1) = (&mut sc.a0[1 + i], &mut sc.a1[1 + i]);
            let mut rw = Rw { r: [b0, b1] };
            let (p0, p1) = row_ptrs(P(0, 0), P(1, 0), mbx as isize * 128);
            if !bor {
                let x = rw.g(p1) - ((rw.g(p1.o(32)) + 1) >> 1);
                rw.s(p1, x);
                let c = rw.g(p1.o(32)) + x;
                rw.s(p1.o(32), c);
                dct2x2_p(&mut rw, [p1, p1.o(64), p1.o(16), p1.o(80)], sc.p.scaled);
                dct2x2_p(&mut rw, [p1.o(32), p1.o(96), p1.o(48), p1.o(112)], sc.p.scaled);
            }
            if ol == OL_TWO {
                let diff = |rw: &mut Rw, x: P, v: i64| {
                    let t = rw.g(x) - v;
                    rw.s(x, t);
                };
                if (left_adj || one_right) && (top || htb) {
                    let v = rw.g(p1.o(-128 + 64));
                    diff(&mut rw, p1.o(-128), v);
                }
                if (right_adj || one_left) && (top || htb) {
                    pb[0] = rw.g(p1) as i32;
                }
                if (right || vtb) && (top || htb) {
                    diff(&mut rw, p1.o(-128 + 64), pb[0] as i64);
                }
                if (left_adj || one_right) && (bottom || htb) {
                    let v = rw.g(p0.o(-128 + 112));
                    diff(&mut rw, p0.o(-128 + 48), v);
                }
                if (right_adj || one_left) && (bottom || htb) {
                    pb[1] = rw.g(p0.o(48)) as i32;
                }
                if (right || vtb) && (bottom || htb) {
                    diff(&mut rw, p0.o(-128 + 112), pb[1] as i64);
                }
                if !bottom {
                    if lor || vtb {
                        if !top && !htb {
                            if left || vtb {
                                post2(&mut rw, p0.o(48), p1, a);
                            }
                            if right || vtb {
                                post2(&mut rw, p0.o(48 - 64), p1.o(-64), a);
                            }
                        }
                        if left || vtb {
                            post2(&mut rw, p1.o(16), p1.o(32), a);
                        }
                        if right || vtb {
                            post2(&mut rw, p1.o(-48), p1.o(-32), a);
                        }
                    }
                    if !lor && !vtb {
                        if top || htb {
                            post2(&mut rw, p1.o(-64), p1, a);
                        } else {
                            post2x2(&mut rw, [p0.o(-16), p0.o(48), p1.o(-64), p1], a);
                        }
                        post2x2(&mut rw, [p1.o(-48), p1.o(16), p1.o(-32), p1.o(32)], a);
                    }
                }
                if (bottom || htb) && (!lor && !vtb) {
                    post2(&mut rw, p0.o(-16), p0.o(48), a);
                }
                if (left_adj || one_right) && (top || htb) {
                    let v = rw.g(p1.o(-128 + 64));
                    diff(&mut rw, p1.o(-128), -v);
                }
                if (right_adj || one_left) && (top || htb) {
                    pa[0] = rw.g(p1) as i32;
                }
                if (right || vtb) && (top || htb) {
                    diff(&mut rw, p1.o(-128 + 64), -(pa[0] as i64));
                }
                if (left_adj || one_right) && (bottom || htb) {
                    let v = rw.g(p0.o(-128 + 112));
                    diff(&mut rw, p0.o(-128 + 48), -v);
                }
                if (right_adj || one_left) && (bottom || htb) {
                    pa[1] = rw.g(p0.o(48)) as i32;
                }
                if (right || vtb) && (bottom || htb) {
                    diff(&mut rw, p0.o(-128 + 112), -(pa[1] as i64));
                }
            }
            if !top {
                let mut j = if left {
                    112
                } else if left_adj || one_right {
                    -80
                } else {
                    -16
                };
                while j < if right || vtb { 48 } else { 112 } {
                    idct_stage1(&mut rw, p0.o(j));
                    j += 64;
                }
            }
            if !bottom {
                let mut j = if left {
                    64
                } else if left_adj || one_right {
                    -128
                } else {
                    -64
                };
                while j < if right || vtb { 0 } else { 64 } {
                    idct_stage1(&mut rw, p1.o(j));
                    idct_stage1(&mut rw, p1.o(j + 16));
                    idct_stage1(&mut rw, p1.o(j + 32));
                    j += 64;
                }
            }
            if ol != OL_NONE {
                if (top || htb) && (left_adj || one_right) {
                    post4(&mut rw, [p1.o(-128), p1.o(-127), p1.o(-126), p1.o(-125)], a);
                }
                if (top || htb) && (right || vtb) {
                    post4(&mut rw, [p1.o(-59), p1.o(-60), p1.o(-57), p1.o(-58)], a);
                }
                if (bottom || htb) && (left_adj || one_right) {
                    let q = p0.o(-128 + 48);
                    post4(&mut rw, [q.o(10), q.o(11), q.o(8), q.o(9)], a);
                }
                if (bottom || htb) && (right || vtb) {
                    post4(&mut rw, [p0.o(-1), p0.o(-2), p0.o(-3), p0.o(-4)], a);
                }
                let jstart = if left { 0 } else { -128 };
                let jend = if right || vtb { -64 } else { 0 };
                if !top {
                    if left_adj || one_right {
                        let p = p0.o(32 + 10 - 128);
                        post4(&mut rw, [p, p.o(-2), p.o(6), p.o(8)], a);
                        post4(&mut rw, [p.o(1), p.o(-1), p.o(7), p.o(9)], a);
                    }
                    if right || vtb {
                        let p = p0.o(-32 + 14);
                        post4(&mut rw, [p, p.o(-2), p.o(6), p.o(8)], a);
                        post4(&mut rw, [p.o(1), p.o(-1), p.o(7), p.o(9)], a);
                    }
                    let mut j = jstart;
                    while j < jend {
                        post_stage1(&mut rw, p0.o(j + 32), 0, a, None);
                        j += 64;
                    }
                }
                if !bottom {
                    if left_adj || one_right {
                        let mut p = p1.o(10 - 128);
                        post4(&mut rw, [p, p.o(-2), p.o(6), p.o(8)], a);
                        post4(&mut rw, [p.o(1), p.o(-1), p.o(7), p.o(9)], a);
                        p = p.o(16);
                        post4(&mut rw, [p, p.o(-2), p.o(6), p.o(8)], a);
                        post4(&mut rw, [p.o(1), p.o(-1), p.o(7), p.o(9)], a);
                    }
                    if right || vtb {
                        let mut p = p1.o(-64 + 14);
                        post4(&mut rw, [p, p.o(-2), p.o(6), p.o(8)], a);
                        post4(&mut rw, [p.o(1), p.o(-1), p.o(7), p.o(9)], a);
                        p = p.o(16);
                        post4(&mut rw, [p, p.o(-2), p.o(6), p.o(8)], a);
                        post4(&mut rw, [p.o(1), p.o(-1), p.o(7), p.o(9)], a);
                    }
                    let mut j = jstart;
                    while j < jend {
                        post_stage1(&mut rw, p1.o(j), 0, a, None);
                        post_stage1(&mut rw, p1.o(j + 16), 0, a, None);
                        j += 64;
                    }
                }
                if tob || htb {
                    for side in 0..2 {
                        let on = if side == 0 { top || htb } else { bottom || htb };
                        if !on {
                            continue;
                        }
                        let p = if side == 0 { p1.o(5) } else { p0.o(48 + 13) };
                        let mut j = jstart;
                        while j < jend {
                            post4(&mut rw, [p.o(j), p.o(j - 1), p.o(j + 59), p.o(j + 60)], a);
                            post4(&mut rw, [p.o(j + 2), p.o(j + 1), p.o(j + 61), p.o(j + 62)], a);
                            j += 64;
                        }
                    }
                } else {
                    if left_adj || one_right {
                        let j = -128;
                        post4(&mut rw, [p0.o(j + 58), p0.o(j + 56), p1.o(j), p1.o(j + 2)], a);
                        post4(&mut rw, [p0.o(j + 59), p0.o(j + 57), p1.o(j + 1), p1.o(j + 3)], a);
                    }
                    if right || vtb {
                        let j = -64 + 4;
                        post4(&mut rw, [p0.o(j + 58), p0.o(j + 56), p1.o(j), p1.o(j + 2)], a);
                        post4(&mut rw, [p0.o(j + 59), p0.o(j + 57), p1.o(j + 1), p1.o(j + 3)], a);
                    }
                    let mut j = jstart;
                    while j < jend {
                        post_stage1_split(&mut rw, p0.o(j + 48), p1.o(j), 0, a, None);
                        j += 64;
                    }
                }
            }
            sc.pred_before[i] = pb;
            sc.pred_after[i] = pa;
        }
    }
}

// ---------------------------------------------------------------------------
// Driver (ImageStrDecDecode, processMacroblockDec, readPackets)

const IN4: [[usize; 4]; 4] = [[0, 1, 5, 4], [2, 3, 7, 6], [10, 11, 15, 14], [8, 9, 13, 12]];

// idxCC: position of pixel (row, col) of a 16x16 macroblock in the buffer.
#[inline]
fn idx_cc(r: usize, c: usize) -> usize {
    ((c >> 2) << 6) + ((r >> 2) << 4) + IN4[r & 3][c & 3]
}

// idxCC_420 for the 8x8 chroma macroblock.
#[inline]
fn idx_420(r: usize, c: usize) -> usize {
    ((c >> 2) << 5) + ((r >> 2) << 4) + IN4[r & 3][c & 3]
}

struct Plane {
    w: u32,
    h: u32,
    ch: u8,
    px: Vec<u8>,
    alpha: Option<Vec<u8>>,
}

fn sget<'s, 'a>(st: &'s mut [Bits<'a>], i: usize) -> R<&'s mut Bits<'a>> {
    st.get_mut(i).ok_or_else(|| "bad JPEG XR stream layout".to_string())
}

struct Layout {
    nbio: usize,
    freq: bool,
    csb: usize,
}

impl Layout {
    fn idx(&self, k: usize, band: usize) -> usize {
        if self.nbio == 0 {
            0
        } else if !self.freq {
            k
        } else {
            k * self.csb + band
        }
    }
}

fn packet_header(b: &mut Bits) -> bool {
    let ok = b.get(8) == 0 && b.get(8) == 0 && b.get(8) == 1;
    b.get(8);
    ok
}

// readPackets for the primary plane: seek the streams at the start of a tile
// row, check packet headers, reset contexts; tile headers at tile starts.
fn read_packets<'a>(
    sc: &mut Sc,
    alpha: Option<&mut Sc>,
    st: &mut [Bits<'a>],
    cs: &'a [u8],
    base: usize,
    table: &[u64],
    lay: &Layout,
    h: &ImgHdr,
    mbx: usize,
    mby: usize,
) -> R<()> {
    let nv = h.tile_x.len() - 1;
    if mbx == 0 && mby == h.tile_y[sc.trow] {
        for k in 0..lay.nbio {
            let off = *table.get(lay.nbio * sc.trow + k).ok_or("bad JPEG XR index table")?;
            let pos = usize::try_from(off).ok().and_then(|o| o.checked_add(base)).unwrap_or(usize::MAX / 16);
            st[k] = Bits::new(cs, pos);
        }
        if lay.nbio == 0 {
            st[0] = Bits::new(cs, base);
        }
        for k in 0..=nv {
            let mut trim = 0;
            if !lay.freq {
                let b = sget(st, lay.idx(k, 0))?;
                if !packet_header(b) {
                    return Err("bad JPEG XR packet header".into());
                }
                if h.trim_flex {
                    trim = b.get(4) as i32;
                }
            } else {
                for band in 0..lay.csb.min(3) {
                    if !packet_header(sget(st, lay.idx(k, band))?) {
                        return Err("bad JPEG XR packet header".into());
                    }
                }
                if lay.csb > 3 {
                    let b = sget(st, lay.idx(k, 3))?;
                    packet_header(b); // a bad flexbits packet is not an error
                    if h.trim_flex {
                        trim = b.get(4) as i32;
                    }
                }
            }
            let c = &mut sc.ctx[k];
            if lay.freq && lay.csb <= 3 {
                // trim stays as it was
            } else {
                c.trim = trim;
            }
            c.reset();
        }
    }
    let mut alpha = alpha;
    if sc.ctx_left && sc.ctx_top {
        let k = sc.tcol;
        if let Some(a) = alpha.as_deref_mut() {
            a.tcol = sc.tcol;
            a.trow = sc.trow;
        }
        {
            let b = sget(st, lay.idx(k, 0))?;
            sc.tile_header_dc(b);
            if let Some(a) = alpha.as_deref_mut() {
                a.tile_header_dc(b);
            }
        }
        if lay.csb > 1 {
            let b = sget(st, lay.idx(k, 1))?;
            sc.tile_header_lp(b);
            if let Some(a) = alpha.as_deref_mut() {
                a.tile_header_lp(b);
            }
        }
        if lay.csb > 2 {
            let b = sget(st, lay.idx(k, 2))?;
            sc.tile_header_hp(b);
            if let Some(a) = alpha {
                a.tile_header_hp(b);
            }
        }
    }
    Ok(())
}

fn decode_mb(sc: &mut Sc, st: &mut [Bits], lay: &Layout, dp: Dp, mbx: usize) -> R<()> {
    let k = sc.tcol;
    decode_mb_dc(sc, sget(st, lay.idx(k, 0))?, dp)?;
    if dp.lp {
        decode_mb_lp(sc, sget(st, lay.idx(k, 1))?, dp)?;
    }
    pred_dcac(sc, mbx);
    dequantize(sc, mbx);
    if dp.hp {
        let ia = lay.idx(k, 2);
        if lay.freq && lay.nbio > 0 && lay.csb > 3 {
            let ifl = lay.idx(k, 3);
            if ifl >= st.len() || ia >= ifl {
                return Err("bad JPEG XR stream layout".into());
            }
            let (s0, s1) = st.split_at_mut(ifl);
            decode_mb_hp(sc, mbx, &mut s0[ia], Some(&mut s1[0]), dp)?;
        } else {
            decode_mb_hp(sc, mbx, sget(st, ia)?, None, dp)?;
        }
        pred_ac(sc, mbx);
    }
    update_pred(sc, mbx);
    Ok(())
}

fn transform(sc: &mut Sc, h: &ImgHdr, mbx: usize, mby: usize, mbw: usize, mbh: usize) {
    if h.subversion == 0 {
        transform_mb(sc, mbx, mby, mbw, mbh, h.overlap);
    } else {
        transform_mb_alt(sc, mbx, mby, mbw, mbh, h.overlap, h);
    }
}

fn decode_stream(cs: &[u8]) -> R<Plane> {
    let mut hb = Bits::new(cs, 0);
    let h = read_image_header(&mut hb)?;
    let p = read_plane_header(&mut hb, h.bd)?;
    let pa = if h.alpha {
        let mut a = read_plane_header(&mut hb, h.bd)?;
        a.cf = Y_ONLY;
        a.nch = 1;
        Some(a)
    } else {
        None
    };
    if hb.failed() {
        return Err("truncated JPEG XR header".into());
    }
    // What we can turn into 8-bit gray / RGB.
    match h.bd {
        BD_8 => {}
        BD_16 => {
            if p.nlen > 15 || pa.map(|a| a.nlen > 15) == Some(true) {
                return Err("bad JPEG XR 16-bit shift".into());
            }
        }
        BD_1 => {
            if p.cf != Y_ONLY || h.cf_ext != Y_ONLY {
                return Err("bad JPEG XR black and white image".into());
            }
        }
        _ => return Err(format!("unsupported JPEG XR bit depth {}", h.bd)),
    }
    let rgb = match (h.cf_ext, p.cf) {
        (_, Y_ONLY) => false,
        (CF_RGB, YUV_420 | YUV_422 | YUV_444) => true,
        _ => {
            return Err(format!(
                "unsupported JPEG XR color format {}/{}",
                h.cf_ext, p.cf
            ))
        }
    };
    let (mbw, mbh) = (h.full_w.div_ceil(16), h.full_h.div_ceil(16));
    let nv = h.tile_x.len() - 1;
    let nh = h.tile_y.len() - 1;
    let csb = match p.sb {
        SB_DC_ONLY => 1,
        SB_NO_HIGHPASS => 2,
        SB_NO_FLEXBITS => 3,
        _ => 4,
    };
    let nbio = if !h.index_table {
        0
    } else if !h.freq {
        nv + 1
    } else {
        (nv + 1) * csb
    };
    let lay = Layout {
        nbio,
        freq: h.freq,
        csb,
    };
    let mut table = Vec::new();
    if nbio > 0 {
        if hb.get(16) != 1 {
            return Err("bad JPEG XR index table".into());
        }
        let n = nbio * (nh + 1);
        if n > cs.len() {
            return Err("bad JPEG XR index table".into());
        }
        table.reserve(n);
        for _ in 0..n {
            table.push(hb.vlw());
            if hb.failed() {
                return Err("truncated JPEG XR index table".into());
            }
        }
    }
    let hsize = hb.vlw();
    hb.align();
    if hb.failed() {
        return Err("truncated JPEG XR header".into());
    }
    let base = usize::try_from(hsize)
        .ok()
        .and_then(|s| s.checked_add(hb.pos / 8))
        .filter(|&b| b <= cs.len())
        .ok_or("bad JPEG XR header size")?;
    let sub = pa.unwrap_or(p).sb;
    let dp = Dp {
        lp: sub != SB_DC_ONLY,
        hp: sub == SB_ALL || sub == SB_NO_FLEXBITS,
        skip_flex: sub == SB_NO_FLEXBITS,
        spatial: !h.freq,
    };
    let mut sc = Sc::new(p, mbw, nv + 1)?;
    let mut sa = match pa {
        Some(a) => Some(Sc::new(a, mbw, nv + 1)?),
        None => None,
    };
    let mut st = vec![Bits::new(cs, base); nbio.max(1)];

    let (ow, oh) = (h.width, h.height);
    let och: usize = if rgb { 3 } else { 1 };
    let mut px = vec![0u8; ow * oh * och];
    let mut apx = if sa.is_some() { vec![0u8; ow * oh] } else { Vec::new() };
    let mut out = OutRow::new(mbw * 16);

    for mby in 0..=mbh {
        for buf in sc.a1.iter_mut() {
            buf.fill(0);
        }
        if let Some(a) = sa.as_mut() {
            for buf in a.a1.iter_mut() {
                buf.fill(0);
            }
        }
        for mbx in 0..=mbw {
            let inside = mbx < mbw && mby < mbh;
            if inside {
                sc.tile_pos(mbx, mby, &h, mbw);
                read_packets(&mut sc, sa.as_mut(), &mut st, cs, base, &table, &lay, &h, mbx, mby)?;
                decode_mb(&mut sc, &mut st, &lay, dp, mbx)?;
            }
            transform(&mut sc, &h, mbx, mby, mbw, mbh);
            if let Some(a) = sa.as_mut() {
                if inside {
                    a.tile_pos(mbx, mby, &h, mbw);
                    if mbx == 0 && mby == h.tile_y[a.trow] {
                        let n = if nbio > 0 { nv + 1 } else { 1 };
                        for c in a.ctx.iter_mut().take(n) {
                            c.reset();
                        }
                    }
                    decode_mb(a, &mut st, &lay, dp, mbx)?;
                }
                transform(a, &h, mbx, mby, mbw, mbh);
            }
            if inside && st.iter().any(|b| b.failed()) {
                return Err("truncated or corrupt JPEG XR data".into());
            }
        }
        if mby > 0 {
            out.emit(&sc, &h, mby - 1, mby == mbh, rgb, &mut px);
            if let Some(a) = sa.as_ref() {
                out.emit_alpha(a, sc.p.scaled, sc.p.nlen, &h, mby - 1, &mut apx);
            }
        }
        std::mem::swap(&mut sc.a0, &mut sc.a1);
        std::mem::swap(&mut sc.pred, &mut sc.pred_prev);
        if let Some(a) = sa.as_mut() {
            std::mem::swap(&mut a.a0, &mut a.a1);
            std::mem::swap(&mut a.pred, &mut a.pred_prev);
        }
    }
    let alpha = if sa.is_some() { Some(apx) } else { None };
    let (w, hh, px, alpha) = orient(h.orientation, ow, oh, och, px, alpha);
    Ok(Plane {
        w: w as u32,
        h: hh as u32,
        ch: och as u8,
        px,
        alpha,
    })
}

// Output of one macroblock row (outputMBRow, interpolateUV).
struct OutRow {
    w: usize,
    y: Vec<i64>,
    u: Vec<i64>,
    v: Vec<i64>,
}

impl OutRow {
    fn new(w: usize) -> OutRow {
        OutRow {
            w,
            y: vec![0; 16 * w],
            u: vec![0; 16 * w],
            v: vec![0; 16 * w],
        }
    }

    fn gather(&mut self, sc: &Sc, last: bool, rgb: bool) {
        let w = self.w;
        let a = &sc.a0;
        for r in 0..16 {
            for x in 0..w {
                self.y[r * w + x] = a[0][PAD + ((x >> 4) << 8) + idx_cc(r, x & 15)] as i64;
            }
        }
        if !rgb {
            return;
        }
        for (ci, dst) in [&mut self.u, &mut self.v].into_iter().enumerate() {
            let src = &a[1 + ci];
            match sc.cf {
                YUV_444 => {
                    for r in 0..16 {
                        for x in 0..w {
                            dst[r * w + x] = src[PAD + ((x >> 4) << 8) + idx_cc(r, x & 15)] as i64;
                        }
                    }
                }
                YUV_422 => {
                    for r in 0..16 {
                        let row = &mut dst[r * w..(r + 1) * w];
                        let mut x = 0;
                        while x < w {
                            row[x] = src[PAD + ((x >> 4) << 7) + idx_cc(r, (x >> 1) & 7)] as i64;
                            if x > 0 {
                                row[x - 1] = (row[x - 2] + row[x] + 1) >> 1;
                            }
                            x += 2;
                        }
                        row[w - 1] = row[w - 2];
                    }
                }
                _ => {
                    // 420: vertical, then horizontal
                    let next = &sc.a1[1 + ci];
                    let mut x = 0;
                    while x < w {
                        let mut r = 0;
                        while r < 16 {
                            dst[r * w + x] = src[PAD + ((x >> 4) << 6) + idx_420(r >> 1, (x >> 1) & 7)] as i64;
                            if r > 0 {
                                dst[(r - 1) * w + x] = (dst[(r - 2) * w + x] + dst[r * w + x] + 1) >> 1;
                            }
                            r += 2;
                        }
                        dst[15 * w + x] = if last {
                            dst[14 * w + x]
                        } else {
                            let b = next[PAD + ((x >> 4) << 6) + idx_420(0, (x >> 1) & 7)] as i64;
                            (b + dst[14 * w + x] + 1) >> 1
                        };
                        x += 2;
                    }
                    for r in 0..16 {
                        let row = &mut dst[r * w..(r + 1) * w];
                        let mut x = 1;
                        while x + 2 < w {
                            row[x] = (row[x + 1] + row[x - 1] + 1) >> 1;
                            x += 2;
                        }
                        row[w - 1] = row[w - 2];
                    }
                }
            }
        }
    }

    fn emit(&mut self, sc: &Sc, h: &ImgHdr, my: usize, last: bool, rgb: bool, px: &mut [u8]) {
        self.gather(sc, last, rgb);
        let w = self.w;
        let shift: u32 = if sc.p.scaled { 3 } else { 0 };
        let och = if rgb { 3 } else { 1 };
        let (bias, nlen) = match h.bd {
            BD_16 => (
                (((1i64 << 15) >> sc.p.nlen) << shift) + if shift > 0 { 1 << (shift - 1) } else { 0 },
                sc.p.nlen,
            ),
            _ => ((128i64 << shift) + if shift > 0 { 3 } else { 0 }, 0),
        };
        let conv = |v: i64| -> u8 {
            match h.bd {
                BD_16 => {
                    let s = ((v >> shift) << nlen).clamp(0, 65535);
                    ((s * 255 + 32767) / 65535) as u8
                }
                _ => (v >> shift).clamp(0, 255) as u8,
            }
        };
        let th: i64 = if shift > 0 { 1 << (shift - 1) } else { 1 };
        for r in 0..16 {
            let gy = my * 16 + r;
            if gy < h.extra_top || gy >= h.extra_top + h.height {
                continue;
            }
            let oy = gy - h.extra_top;
            for ox in 0..h.width {
                let x = ox + h.extra_left;
                if x >= w {
                    break;
                }
                let i = r * w + x;
                let o = (oy * h.width + ox) * och;
                if h.bd == BD_1 {
                    let bit = (h.black_white as i64 + (self.y[i] >= th) as i64) & 1;
                    px[o] = if bit == 1 { 255 } else { 0 };
                } else if rgb {
                    let mut g = self.y[i] + bias;
                    let mut rr = -self.u[i];
                    let mut b = self.v[i];
                    g -= rr >> 1;
                    rr -= ((b + 1) >> 1) - g;
                    b += rr;
                    px[o] = conv(rr);
                    px[o + 1] = conv(g);
                    px[o + 2] = conv(b);
                } else {
                    px[o] = conv(self.y[i] + bias);
                }
            }
        }
    }

    fn emit_alpha(&self, a: &Sc, scaled: bool, nlen: u32, h: &ImgHdr, my: usize, out: &mut [u8]) {
        // The shift of the primary plane is used (outputMBRowAlpha).
        let shift: u32 = if scaled { 3 } else { 0 };
        let src = &a.a0[0];
        for r in 0..16 {
            let gy = my * 16 + r;
            if gy < h.extra_top || gy >= h.extra_top + h.height {
                continue;
            }
            let oy = gy - h.extra_top;
            for ox in 0..h.width {
                let x = ox + h.extra_left;
                let v = src.get(PAD + ((x >> 4) << 8) + idx_cc(r, x & 15)).copied().unwrap_or(0) as i64;
                out[oy * h.width + ox] = if h.bd == BD_16 {
                    let bias = (1i64 << (shift + 15)) + if shift > 0 { 1 << (shift - 1) } else { 0 };
                    let s = (((v + bias) >> shift) << nlen).clamp(0, 65535);
                    ((s * 255 + 32767) / 65535) as u8
                } else {
                    // outputMBRowAlpha rounds with 1 << (shift - 1), unlike
                    // the color channels.
                    let bias = (128i64 << shift) + if shift > 0 { 1 << (shift - 1) } else { 0 };
                    ((v + bias) >> shift).clamp(0, 255) as u8
                };
            }
        }
    }
}

// Apply the codestream orientation: rotate 90 degrees clockwise first (O_RCW*),
// then flip vertically (bit 0) and horizontally (bit 1).
fn orient(
    o: u32,
    w: usize,
    h: usize,
    ch: usize,
    px: Vec<u8>,
    alpha: Option<Vec<u8>>,
) -> (usize, usize, Vec<u8>, Option<Vec<u8>>) {
    if o == 0 {
        return (w, h, px, alpha);
    }
    let rot = o & 4 != 0;
    let (fv, fh) = (o & 1 != 0, o & 2 != 0);
    let (nw, nh) = if rot { (h, w) } else { (w, h) };
    let map = |src: &[u8], c: usize| -> Vec<u8> {
        let mut d = vec![0u8; src.len()];
        for y in 0..nh {
            for x in 0..nw {
                let (mut sx, mut sy) = (x, y);
                if fv {
                    sy = nh - 1 - sy;
                }
                if fh {
                    sx = nw - 1 - sx;
                }
                // (sx, sy) in the rotated image; rotating clockwise maps
                // source (x0, y0) to (h - 1 - y0, x0).
                let (x0, y0) = if rot { (sy, h - 1 - sx) } else { (sx, sy) };
                let s = (y0 * w + x0) * c;
                let t = (y * nw + x) * c;
                d[t..t + c].copy_from_slice(&src[s..s + c]);
            }
        }
        d
    };
    let px2 = map(&px, ch);
    let a2 = alpha.map(|a| map(&a, 1));
    (nw, nh, px2, a2)
}

// ---------------------------------------------------------------------------
// Baseline JPEG encoder (gray, or YCbCr 4:2:0) with the standard tables of
// ITU-T T.81 Annex K.

const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27,
    20, 13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58,
    59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

#[rustfmt::skip]
const Q_LUMA: [u8; 64] = [
    16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55,
    14, 13, 16, 24, 40, 57, 69, 56, 14, 17, 22, 29, 51, 87, 80, 62,
    18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113, 92,
    49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99,
];
#[rustfmt::skip]
const Q_CHROMA: [u8; 64] = [
    17, 18, 24, 47, 99, 99, 99, 99, 18, 21, 26, 66, 99, 99, 99, 99,
    24, 26, 56, 99, 99, 99, 99, 99, 47, 66, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
];
const DC_LUMA_BITS: [u8; 16] = [0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0];
const DC_CHROMA_BITS: [u8; 16] = [0, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0];
const DC_VALS: [u8; 12] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
const AC_LUMA_BITS: [u8; 16] = [0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 0x7d];
#[rustfmt::skip]
const AC_LUMA_VALS: [u8; 162] = [
    0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21, 0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07,
    0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1, 0x08, 0x23, 0x42, 0xb1, 0xc1, 0x15, 0x52, 0xd1, 0xf0,
    0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x25, 0x26, 0x27, 0x28,
    0x29, 0x2a, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49,
    0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69,
    0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89,
    0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7,
    0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5,
    0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2,
    0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8,
    0xf9, 0xfa,
];
const AC_CHROMA_BITS: [u8; 16] = [0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 0x77];
#[rustfmt::skip]
const AC_CHROMA_VALS: [u8; 162] = [
    0x00, 0x01, 0x02, 0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61, 0x71,
    0x13, 0x22, 0x32, 0x81, 0x08, 0x14, 0x42, 0x91, 0xa1, 0xb1, 0xc1, 0x09, 0x23, 0x33, 0x52, 0xf0,
    0x15, 0x62, 0x72, 0xd1, 0x0a, 0x16, 0x24, 0x34, 0xe1, 0x25, 0xf1, 0x17, 0x18, 0x19, 0x1a, 0x26,
    0x27, 0x28, 0x29, 0x2a, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48,
    0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68,
    0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87,
    0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5,
    0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3,
    0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda,
    0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8,
    0xf9, 0xfa,
];

// (code, length) by symbol.
fn huff_codes(bits: &[u8; 16], vals: &[u8]) -> [(u16, u8); 256] {
    let mut t = [(0u16, 0u8); 256];
    let mut code = 0u16;
    let mut k = 0;
    for len in 1..=16u8 {
        for _ in 0..bits[len as usize - 1] {
            t[vals[k] as usize] = (code, len);
            code = code.wrapping_add(1);
            k += 1;
        }
        code <<= 1;
    }
    t
}

struct BitW {
    out: Vec<u8>,
    acc: u32,
    n: u32,
}

impl BitW {
    fn put(&mut self, code: u32, len: u32) {
        self.acc = (self.acc << len) | (code & ((1u32 << len) - 1));
        self.n += len;
        while self.n >= 8 {
            let b = (self.acc >> (self.n - 8)) as u8;
            self.out.push(b);
            if b == 0xff {
                self.out.push(0);
            }
            self.n -= 8;
        }
        self.acc &= (1u32 << self.n).wrapping_sub(1);
    }
    fn flush(&mut self) {
        if self.n > 0 {
            let pad = 8 - self.n;
            self.put((1 << pad) - 1, pad);
        }
    }
}

struct JTables {
    dc: [(u16, u8); 256],
    ac: [(u16, u8); 256],
    q: [f32; 64], // natural order, includes the DCT scale
}

fn fdct_quant(blk: &[f32; 64], cos: &[[f32; 8]; 8], q: &[f32; 64], out: &mut [i32; 64]) {
    let mut tmp = [0f32; 64];
    for y in 0..8 {
        for u in 0..8 {
            let mut s = 0.0;
            for x in 0..8 {
                s += blk[y * 8 + x] * cos[u][x];
            }
            tmp[y * 8 + u] = s;
        }
    }
    for u in 0..8 {
        for v in 0..8 {
            let mut s = 0.0;
            for y in 0..8 {
                s += tmp[y * 8 + u] * cos[v][y];
            }
            out[v * 8 + u] = (s * q[v * 8 + u]).round() as i32;
        }
    }
}

fn encode_block(w: &mut BitW, c: &[i32; 64], prev_dc: &mut i32, t: &JTables) {
    let diff = c[0] - *prev_dc;
    *prev_dc = c[0];
    let size = 32 - diff.unsigned_abs().leading_zeros();
    let (code, len) = t.dc[size as usize];
    w.put(code as u32, len as u32);
    if size > 0 {
        let bits = if diff < 0 { (diff - 1) as u32 } else { diff as u32 };
        w.put(bits, size);
    }
    let mut run = 0u32;
    for k in 1..64 {
        let v = c[ZIGZAG[k]].clamp(-1023, 1023);
        if v == 0 {
            run += 1;
            continue;
        }
        while run > 15 {
            let (code, len) = t.ac[0xf0];
            w.put(code as u32, len as u32);
            run -= 16;
        }
        let size = 32 - v.unsigned_abs().leading_zeros();
        let (code, len) = t.ac[((run << 4) | size) as usize];
        w.put(code as u32, len as u32);
        let bits = if v < 0 { (v - 1) as u32 } else { v as u32 };
        w.put(bits, size);
        run = 0;
    }
    if run > 0 {
        let (code, len) = t.ac[0];
        w.put(code as u32, len as u32);
    }
}

fn encode_jpeg(w: u32, h: u32, ch: u8, px: &[u8], quality: u32) -> R<Vec<u8>> {
    let (w, h, ch) = (w as usize, h as usize, ch as usize);
    if w == 0 || h == 0 || w > 65535 || h > 65535 || (ch != 1 && ch != 3) {
        return Err("image size or format not supported by the JPEG encoder".into());
    }
    if px.len() < w * h * ch {
        return Err("short pixel buffer".into());
    }
    let q = quality.clamp(1, 100);
    let scale = if q < 50 { 5000 / q } else { 200 - 2 * q };
    let qt = |base: &[u8; 64]| -> [u8; 64] {
        let mut t = [0u8; 64];
        for i in 0..64 {
            t[i] = ((base[i] as u32 * scale + 50) / 100).clamp(1, 255) as u8;
        }
        t
    };
    let ql = qt(&Q_LUMA);
    let qc = qt(&Q_CHROMA);
    let mut cos = [[0f32; 8]; 8];
    for u in 0..8 {
        let cu = if u == 0 { std::f32::consts::FRAC_1_SQRT_2 } else { 1.0 };
        for x in 0..8 {
            cos[u][x] = 0.5 * cu * (((2 * x + 1) as f32) * (u as f32) * std::f32::consts::PI / 16.0).cos();
        }
    }
    let recip = |t: &[u8; 64]| -> [f32; 64] {
        let mut r = [0f32; 64];
        for i in 0..64 {
            r[i] = 1.0 / t[i] as f32;
        }
        r
    };
    let tl = JTables {
        dc: huff_codes(&DC_LUMA_BITS, &DC_VALS),
        ac: huff_codes(&AC_LUMA_BITS, &AC_LUMA_VALS),
        q: recip(&ql),
    };
    let tc = JTables {
        dc: huff_codes(&DC_CHROMA_BITS, &DC_VALS),
        ac: huff_codes(&AC_CHROMA_BITS, &AC_CHROMA_VALS),
        q: recip(&qc),
    };

    let mut o = vec![0xff, 0xd8];
    // JFIF APP0
    o.extend_from_slice(&[0xff, 0xe0, 0, 16, b'J', b'F', b'I', b'F', 0, 1, 1, 0, 0, 1, 0, 1, 0, 0]);
    let dqt = |o: &mut Vec<u8>, id: u8, t: &[u8; 64]| {
        o.extend_from_slice(&[0xff, 0xdb, 0, 67, id]);
        for k in 0..64 {
            o.push(t[ZIGZAG[k]]);
        }
    };
    dqt(&mut o, 0, &ql);
    if ch == 3 {
        dqt(&mut o, 1, &qc);
    }
    let ncomp = if ch == 3 { 3 } else { 1 };
    o.extend_from_slice(&[0xff, 0xc0]);
    o.extend_from_slice(&((8 + 3 * ncomp) as u16).to_be_bytes());
    o.push(8);
    o.extend_from_slice(&(h as u16).to_be_bytes());
    o.extend_from_slice(&(w as u16).to_be_bytes());
    o.push(ncomp as u8);
    if ch == 3 {
        o.extend_from_slice(&[1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
    } else {
        o.extend_from_slice(&[1, 0x11, 0]);
    }
    let dht = |o: &mut Vec<u8>, class_id: u8, bits: &[u8; 16], vals: &[u8]| {
        o.extend_from_slice(&[0xff, 0xc4]);
        o.extend_from_slice(&((19 + vals.len()) as u16).to_be_bytes());
        o.push(class_id);
        o.extend_from_slice(bits);
        o.extend_from_slice(vals);
    };
    dht(&mut o, 0x00, &DC_LUMA_BITS, &DC_VALS);
    dht(&mut o, 0x10, &AC_LUMA_BITS, &AC_LUMA_VALS);
    if ch == 3 {
        dht(&mut o, 0x01, &DC_CHROMA_BITS, &DC_VALS);
        dht(&mut o, 0x11, &AC_CHROMA_BITS, &AC_CHROMA_VALS);
    }
    o.extend_from_slice(&[0xff, 0xda]);
    o.extend_from_slice(&((6 + 2 * ncomp) as u16).to_be_bytes());
    o.push(ncomp as u8);
    if ch == 3 {
        o.extend_from_slice(&[1, 0x00, 2, 0x11, 3, 0x11]);
    } else {
        o.extend_from_slice(&[1, 0x00]);
    }
    o.extend_from_slice(&[0, 63, 0]);

    let mut bw = BitW {
        out: o,
        acc: 0,
        n: 0,
    };
    let mut blk = [0f32; 64];
    let mut coef = [0i32; 64];
    if ch == 1 {
        let mut dc = 0;
        for by in (0..h).step_by(8) {
            for bx in (0..w).step_by(8) {
                for y in 0..8 {
                    let sy = (by + y).min(h - 1);
                    for x in 0..8 {
                        let sx = (bx + x).min(w - 1);
                        blk[y * 8 + x] = px[sy * w + sx] as f32 - 128.0;
                    }
                }
                fdct_quant(&blk, &cos, &tl.q, &mut coef);
                encode_block(&mut bw, &coef, &mut dc, &tl);
            }
        }
    } else {
        let mut dcs = [0i32; 3];
        let mut ycc = [[0f32; 256]; 3];
        for my in (0..h).step_by(16) {
            for mx in (0..w).step_by(16) {
                for y in 0..16 {
                    let sy = (my + y).min(h - 1);
                    for x in 0..16 {
                        let sx = (mx + x).min(w - 1);
                        let p = &px[(sy * w + sx) * 3..];
                        let (r, g, b) = (p[0] as f32, p[1] as f32, p[2] as f32);
                        ycc[0][y * 16 + x] = 0.299 * r + 0.587 * g + 0.114 * b - 128.0;
                        ycc[1][y * 16 + x] = -0.168_736 * r - 0.331_264 * g + 0.5 * b;
                        ycc[2][y * 16 + x] = 0.5 * r - 0.418_688 * g - 0.081_312 * b;
                    }
                }
                for k in 0..4 {
                    let (ox, oy) = ((k & 1) * 8, (k >> 1) * 8);
                    for y in 0..8 {
                        for x in 0..8 {
                            blk[y * 8 + x] = ycc[0][(oy + y) * 16 + ox + x];
                        }
                    }
                    fdct_quant(&blk, &cos, &tl.q, &mut coef);
                    encode_block(&mut bw, &coef, &mut dcs[0], &tl);
                }
                for c in 1..3 {
                    for y in 0..8 {
                        for x in 0..8 {
                            let i = 2 * y * 16 + 2 * x;
                            let s = &ycc[c];
                            blk[y * 8 + x] = (s[i] + s[i + 1] + s[i + 16] + s[i + 17]) * 0.25;
                        }
                    }
                    fdct_quant(&blk, &cos, &tc.q, &mut coef);
                    encode_block(&mut bw, &coef, &mut dcs[c], &tc);
                }
            }
        }
    }
    bw.flush();
    let mut o = bw.out;
    o.extend_from_slice(&[0xff, 0xd9]);
    Ok(o)
}

// ---------------------------------------------------------------------------
// PNG encoder (zlib around crate::epub::deflate).

fn adler32(d: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for c in d.chunks(5552) {
        for &x in c {
            a += x as u32;
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

fn png_chunk(o: &mut Vec<u8>, ty: &[u8; 4], data: &[u8]) {
    o.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = o.len();
    o.extend_from_slice(ty);
    o.extend_from_slice(data);
    let crc = crate::epub::crc32(&o[start..]);
    o.extend_from_slice(&crc.to_be_bytes());
}

fn encode_png(w: u32, h: u32, ch: u8, px: &[u8]) -> R<Vec<u8>> {
    let color = match ch {
        1 => 0,
        2 => 4,
        3 => 2,
        4 => 6,
        _ => return Err("bad channel count".into()),
    };
    let (wu, hu, c) = (w as usize, h as usize, ch as usize);
    let stride = wu * c;
    if w == 0 || h == 0 || px.len() < stride * hu {
        return Err("bad PNG image size".into());
    }
    let mut raw = Vec::with_capacity((stride + 1) * hu);
    let mut cand = vec![0u8; stride];
    let mut best = vec![0u8; stride];
    for y in 0..hu {
        let row = &px[y * stride..(y + 1) * stride];
        let zero = vec![0u8; stride];
        let up: &[u8] = if y > 0 { &px[(y - 1) * stride..y * stride] } else { &zero };
        let mut best_f = 0u8;
        let mut best_s = u64::MAX;
        for f in 0..5u8 {
            for i in 0..stride {
                let a = if i >= c { row[i - c] } else { 0 };
                let b = up[i];
                let cc = if i >= c { up[i - c] } else { 0 };
                let pred = match f {
                    0 => 0,
                    1 => a,
                    2 => b,
                    3 => ((a as u16 + b as u16) / 2) as u8,
                    _ => {
                        let p = a as i16 + b as i16 - cc as i16;
                        let (pa, pb, pc) = ((p - a as i16).abs(), (p - b as i16).abs(), (p - cc as i16).abs());
                        if pa <= pb && pa <= pc {
                            a
                        } else if pb <= pc {
                            b
                        } else {
                            cc
                        }
                    }
                };
                cand[i] = row[i].wrapping_sub(pred);
            }
            let s: u64 = cand.iter().map(|&v| (v as i8).unsigned_abs() as u64).sum();
            if s < best_s {
                best_s = s;
                best_f = f;
                best.copy_from_slice(&cand);
            }
        }
        raw.push(best_f);
        raw.extend_from_slice(&best);
    }
    let mut z = vec![0x78, 0x01];
    z.extend_from_slice(&crate::epub::deflate(&raw));
    z.extend_from_slice(&adler32(&raw).to_be_bytes());
    let mut o = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, color, 0, 0, 0]);
    png_chunk(&mut o, b"IHDR", &ihdr);
    png_chunk(&mut o, b"IDAT", &z);
    png_chunk(&mut o, b"IEND", &[]);
    Ok(o)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pattern(w: usize, h: usize, ch: usize) -> Vec<u8> {
        let mut v = Vec::with_capacity(w * h * ch);
        for y in 0..h {
            for x in 0..w {
                for c in 0..ch {
                    v.push(((x * (c + 1) * 3 + y * 2 + c * 40) % 256) as u8);
                }
            }
        }
        v
    }

    #[test]
    fn jxr_detects_container() {
        assert!(is_jxr(b"II\xbc\x01\x08\x00\x00\x00"));
        assert!(is_jxr(b"II\xbc\x00"));
        assert!(!is_jxr(b"II*\x00"));
        assert!(!is_jxr(b"II"));
    }

    #[test]
    fn jxr_garbage_is_an_error() {
        assert!(decode(&[]).is_err());
        assert!(decode(b"II\xbc\x01").is_err());
        assert!(decode(b"II\xbc\x01\x08\x00\x00\x00\x01\x00\x01\xbc").is_err());
        assert!(decode(b"WMPHOTO\0\x11\x00\x00\x00").is_err());
        let mut s = 0x1234_5678u32;
        for n in [16usize, 64, 300, 4096] {
            let mut d: Vec<u8> = (0..n)
                .map(|_| {
                    s ^= s << 13;
                    s ^= s >> 17;
                    s ^= s << 5;
                    s as u8
                })
                .collect();
            assert!(decode(&d).is_err());
            d[..8].copy_from_slice(b"WMPHOTO\0");
            let _ = decode(&d);
            assert!(to_web(&d).is_err() || decode(&d).is_ok());
        }
    }

    #[test]
    fn jxr_jpeg_encoder_round_trip() {
        for (w, h, ch) in [(37usize, 21usize, 1u8), (40, 33, 3), (1, 1, 3), (8, 8, 1)] {
            let px = pattern(w, h, ch as usize);
            let jpg = encode_jpeg(w as u32, h as u32, ch, &px, 90).unwrap();
            let img = image::load_from_memory_with_format(&jpg, image::ImageFormat::Jpeg).unwrap();
            assert_eq!((img.width(), img.height()), (w as u32, h as u32));
            let back = if ch == 1 { img.to_luma8().into_raw() } else { img.to_rgb8().into_raw() };
            let err: f64 = px.iter().zip(&back).map(|(a, b)| (*a as f64 - *b as f64).abs()).sum::<f64>()
                / px.len() as f64;
            assert!(err < 12.0, "{w}x{h}x{ch}: mean error {err}");
        }
        // A smooth image must come back nearly unchanged.
        let (w, h) = (64usize, 48usize);
        let mut px = Vec::new();
        for y in 0..h {
            for x in 0..w {
                px.extend_from_slice(&[(x * 3) as u8, (y * 4) as u8, 128]);
            }
        }
        let jpg = encode_jpeg(w as u32, h as u32, 3, &px, 90).unwrap();
        let back = image::load_from_memory(&jpg).unwrap().to_rgb8().into_raw();
        let max = px.iter().zip(&back).map(|(a, b)| (*a as i32 - *b as i32).abs()).max().unwrap();
        assert!(max <= 8, "max error {max}");
    }

    #[test]
    fn jxr_png_encoder_round_trip() {
        for ch in 1..=4u8 {
            let (w, h) = (23usize, 17usize);
            let px = pattern(w, h, ch as usize);
            let png = encode_png(w as u32, h as u32, ch, &px).unwrap();
            let img = image::load_from_memory_with_format(&png, image::ImageFormat::Png).unwrap();
            let back = match ch {
                1 => img.to_luma8().into_raw(),
                2 => img.to_luma_alpha8().into_raw(),
                3 => img.to_rgb8().into_raw(),
                _ => img.to_rgba8().into_raw(),
            };
            assert_eq!(back, px, "channels {ch}");
        }
    }

    fn env_dir(k: &str) -> Option<std::path::PathBuf> {
        std::env::var_os(k).map(std::path::PathBuf::from)
    }

    fn jxr_files(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
        let mut v: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "jxr"))
            .collect();
        v.sort();
        v
    }

    // BOOKSPLICE_JXR_DIR=.../samples BOOKSPLICE_JXR_REF=.../ref
    //   cargo test --release -- --ignored jxr_samples --nocapture
    #[test]
    #[ignore]
    fn jxr_samples() {
        let dir = env_dir("BOOKSPLICE_JXR_DIR").expect("BOOKSPLICE_JXR_DIR");
        let refd = env_dir("BOOKSPLICE_JXR_REF").expect("BOOKSPLICE_JXR_REF");
        let mut worst = 0;
        let mut n = 0;
        let mut hist = [0usize; 4];
        for p in jxr_files(&dir) {
            let d = std::fs::read(&p).unwrap();
            let t = std::time::Instant::now();
            let (w, h, ch, px) = decode(&d).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            let stem = p.file_stem().unwrap().to_string_lossy().to_string();
            let rp = refd.join(format!("{stem}.png"));
            let img = image::open(&rp).unwrap_or_else(|e| panic!("{}: {e}", rp.display()));
            assert_eq!((img.width(), img.height()), (w, h), "{stem}");
            let r = match ch {
                1 => img.to_luma8().into_raw(),
                3 => img.to_rgb8().into_raw(),
                _ => img.to_rgba8().into_raw(),
            };
            let max = px.iter().zip(&r).map(|(a, b)| (*a as i32 - *b as i32).abs()).max().unwrap_or(0);
            let ndiff = px.iter().zip(&r).filter(|(a, b)| a != b).count();
            println!("{stem}: {w}x{h}x{ch} max diff {max} ({ndiff} samples differ) {ms:.1} ms");
            hist[(max as usize).min(3)] += 1;
            worst = worst.max(max);
            n += 1;
            // the web conversion must work too
            let (web, mime) = to_web(&d).unwrap();
            assert!(!web.is_empty() && mime.starts_with("image/"));
        }
        println!("{n} samples, max diff {worst}; by max diff 0/1/2/3+: {hist:?}");
        assert!(n > 0);
        assert!(worst <= 2);
    }

    // Images made by jxrlib's encoder and decoded by jxrlib (NAME.jxr,
    // NAME.raw = decoded pixels, NAME.meta = "w h bytes bitsPerUnit guid").
    #[test]
    #[ignore]
    fn jxr_corpus() {
        let dir = env_dir("BOOKSPLICE_JXR_CORPUS").expect("BOOKSPLICE_JXR_CORPUS");
        let mut bad = Vec::new();
        let mut n = 0;
        for p in jxr_files(&dir) {
            let stem = p.file_stem().unwrap().to_string_lossy().to_string();
            let d = std::fs::read(&p).unwrap();
            let meta = std::fs::read_to_string(dir.join(format!("{stem}.meta"))).unwrap();
            let m: Vec<u32> = meta
                .split_whitespace()
                .enumerate()
                .map(|(i, s)| if i == 4 { u32::from_str_radix(s, 16).unwrap() } else { s.parse().unwrap() })
                .collect();
            let raw = std::fs::read(dir.join(format!("{stem}.raw"))).unwrap();
            let (w, h, bits, guid) = (m[0] as usize, m[1] as usize, m[3] as usize, m[4]);
            let t = std::time::Instant::now();
            let got = decode(&d);
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            let (gw, gh, ch, px) = match got {
                Ok(v) => v,
                Err(e) => {
                    println!("{stem}: ERROR {e}");
                    bad.push(stem);
                    continue;
                }
            };
            n += 1;
            assert_eq!((gw as usize, gh as usize), (w, h), "{stem}");
            let ch = ch as usize;
            let s16 = matches!(guid, 0x0b | 0x15 | 0x16);
            let bgr = matches!(guid, 0x0c | 0x0e | 0x0f | 0x10);
            let premul = guid == 0x10;
            let mut max = 0i32;
            let mut ndiff = 0usize;
            for y in 0..h {
                for x in 0..w {
                    for c in 0..ch {
                        let mine = px[(y * w + x) * ch + c] as i32;
                        let want: i32 = if bits == 1 {
                            let row = w.div_ceil(8);
                            if raw[y * row + x / 8] & (0x80 >> (x & 7)) != 0 { 255 } else { 0 }
                        } else {
                            let rch = if s16 { bits / 16 } else { bits / 8 };
                            let mut rc = c;
                            if bgr && c < 3 {
                                rc = 2 - c;
                            }
                            let i = (y * w + x) * rch + rc;
                            if s16 {
                                let v = u16::from_le_bytes([raw[2 * i], raw[2 * i + 1]]) as i32;
                                (v * 255 + 32767) / 65535
                            } else {
                                raw[i] as i32
                            }
                        };
                        let mine = if premul && c < 3 {
                            // Synthetic data may have color > alpha, which
                            // un-premultiplying cannot keep.
                            let a = px[(y * w + x) * ch + 3] as i32;
                            if want > a {
                                continue;
                            }
                            (mine * a + 127) / 255
                        } else {
                            mine
                        };
                        let diff = (mine - want).abs();
                        if diff > 0 {
                            ndiff += 1;
                            if ndiff <= 3 {
                                println!("  {stem} ({x},{y}) ch {c}: got {mine} want {want}");
                            }
                        }
                        max = max.max(diff);
                    }
                }
            }
            println!("{stem}: {w}x{h}x{ch} max diff {max} ({ndiff} differ) {ms:.1} ms");
            if w * h > 1_000_000 {
                let t = std::time::Instant::now();
                let (web, mime) = to_web(&d).unwrap();
                println!("  to_web: {mime} {} bytes, {:.1} ms", web.len(), t.elapsed().as_secs_f64() * 1000.0);
            }
            if max > if premul { 2 } else { 0 } {
                bad.push(stem);
            }
        }
        println!("{n} decoded; failures: {bad:?}");
        assert!(bad.is_empty());
    }

    // Truncated and corrupted samples must give Ok or Err, never panic or hang.
    #[test]
    #[ignore]
    fn jxr_fuzz() {
        let mut files = Vec::new();
        for k in ["BOOKSPLICE_JXR_DIR", "BOOKSPLICE_JXR_CORPUS"] {
            if let Some(d) = env_dir(k) {
                files.extend(jxr_files(&d));
            }
        }
        assert!(!files.is_empty());
        let mut s = 0x9e37_79b9u32;
        let mut rnd = move || {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            s
        };
        let iters: usize = std::env::var("BOOKSPLICE_JXR_FUZZ_N").ok().and_then(|v| v.parse().ok()).unwrap_or(12);
        let mut runs = 0;
        let mut oks = 0;
        let t = std::time::Instant::now();
        for p in &files {
            let d = std::fs::read(p).unwrap();
            let mut cases: Vec<Vec<u8>> = Vec::new();
            for f in [0.05, 0.2, 0.5, 0.8, 0.95, 0.999] {
                cases.push(d[..(d.len() as f64 * f) as usize].to_vec());
            }
            for k in 0..iters {
                let mut e = d.clone();
                let flips = 1 + rnd() as usize % 8;
                // Every other case hits the headers.
                let span = if k % 2 == 0 { e.len().min(400) } else { e.len() };
                for _ in 0..flips {
                    let i = rnd() as usize % span;
                    e[i] ^= 1 << (rnd() % 8);
                }
                cases.push(e);
            }
            for c in cases {
                let one = std::time::Instant::now();
                if decode(&c).is_ok() {
                    oks += 1;
                }
                assert!(one.elapsed().as_secs() < 5, "{} too slow", p.display());
                runs += 1;
            }
        }
        println!("{runs} fuzz runs, {oks} decoded, {:.1} s", t.elapsed().as_secs_f64());
    }
}
