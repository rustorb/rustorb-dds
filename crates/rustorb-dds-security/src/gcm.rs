//! AES-GCM and AES-GMAC (NIST SP 800-38D) for the builtin cryptographic
//! plugin, with a GHASH that multiplies eight blocks at a time on x86-64
//! (rustorb-dds#119).
//!
//! RustCrypto's GHASH (polyval 0.6) multiplies and reduces one block at a
//! time, about 1.5 GB/s, and GHASH is most of what signing or encrypting
//! a large sample costs. Here, with PCLMULQDQ, the products of eight
//! blocks by H^8 .. H^1 are summed unreduced and reduced once (the
//! reduction is linear), which is several times faster. Elsewhere (no
//! PCLMULQDQ, other architectures) GHASH is RustCrypto's. AES itself is
//! RustCrypto's `aes` (AES-NI where there is one) in counter mode.
//!
//! GHASH is computed as POLYVAL (RFC 8452, appendix A): GHASH(H, X) is
//! the byte reversal of POLYVAL(mulX_POLYVAL(rev(H)), rev(X1), ...), so
//! that a block loaded into a register needs no bit reflection.
//!
//! Counter mode with VAES (AVX-512, sixteen blocks at a time) where the
//! processor has it, about three times as fast as RustCrypto's AES-NI on
//! a 64 KiB payload; the round keys are expanded with AES-NI as in
//! FIPS 197, 5.2.
//!
//! Tested against RustCrypto's `aes-gcm` on random keys, nonces and
//! lengths, and against the test vectors of the GCM specification.

use aes::cipher::{BlockEncrypt, KeyInit};
use aes::{Aes128, Aes256, Block};

/// An AES-GCM key: AES-128 or AES-256, with its GHASH key.
#[derive(Clone)]
pub(crate) struct Gcm {
    aes: AesKey,
    ghash: GhashKey,
    /// The round keys for counter mode with VAES, where there is VAES.
    #[cfg(target_arch = "x86_64")]
    vaes: Option<Box<vaes::Keys>>,
}

impl std::fmt::Debug for Gcm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Gcm")
    }
}

// Gcm itself is boxed by its users.
#[allow(clippy::large_enum_variant)]
#[derive(Clone)]
enum AesKey {
    A128(Aes128),
    A256(Aes256),
}

impl AesKey {
    fn encrypt_blocks(&self, blocks: &mut [Block]) {
        match self {
            AesKey::A128(k) => k.encrypt_blocks(blocks),
            AesKey::A256(k) => k.encrypt_blocks(blocks),
        }
    }
}

/// A GCM tag.
pub(crate) type Tag = [u8; 16];

/// The tag does not verify.
#[derive(Debug)]
pub(crate) struct BadTag;

impl Gcm {
    /// From a 16-octet (AES-128) or 32-octet (AES-256) key.
    pub(crate) fn new(key: &[u8]) -> Gcm {
        let aes = if key.len() == 16 {
            AesKey::A128(Aes128::new_from_slice(key).expect("16 octets"))
        } else {
            AesKey::A256(Aes256::new_from_slice(key).expect("32 octets"))
        };
        let mut h = [Block::default()];
        aes.encrypt_blocks(&mut h);
        let h: [u8; 16] = h[0].into();
        Gcm {
            aes,
            ghash: GhashKey::new(&h),
            #[cfg(target_arch = "x86_64")]
            vaes: vaes::available().then(|| Box::new(vaes::Keys::new(key))),
        }
    }

    /// Encrypts `buf` in place, authenticating `aad` too: the tag.
    pub(crate) fn seal(&self, iv: &[u8; 12], aad: &[u8], buf: &mut [u8]) -> Tag {
        self.ctr(iv, buf);
        self.tag(iv, aad, buf)
    }

    /// Checks `tag` over `aad` and `buf` (the ciphertext), then decrypts
    /// `buf` in place. `buf` is left as it is if the tag does not verify.
    #[cfg(test)]
    pub(crate) fn open(
        &self,
        iv: &[u8; 12],
        aad: &[u8],
        buf: &mut [u8],
        tag: &Tag,
    ) -> Result<(), BadTag> {
        let t = self.tag(iv, aad, buf);
        // In constant time.
        if t.iter().zip(tag).fold(0u8, |d, (a, b)| d | (a ^ b)) != 0 {
            return Err(BadTag);
        }
        self.ctr(iv, buf);
        Ok(())
    }

    /// Like [`Self::open`], from `src` (the ciphertext) into a new
    /// buffer, without a copy first where counter mode uses VAES.
    pub(crate) fn open_to(
        &self,
        iv: &[u8; 12],
        aad: &[u8],
        src: &[u8],
        tag: &Tag,
    ) -> Result<Vec<u8>, BadTag> {
        let t = self.tag(iv, aad, src);
        // In constant time.
        if t.iter().zip(tag).fold(0u8, |d, (a, b)| d | (a ^ b)) != 0 {
            return Err(BadTag);
        }
        let mut out = Vec::with_capacity(src.len());
        #[cfg(target_arch = "x86_64")]
        if let Some(k) = &self.vaes {
            k.ctr_to(iv, 2, src, out.spare_capacity_mut());
            // SAFETY: `ctr_to` initialized the first `src.len()` octets.
            unsafe { out.set_len(src.len()) };
            return Ok(out);
        }
        out.extend_from_slice(src);
        self.ctr(iv, &mut out);
        Ok(out)
    }

    /// AES-GMAC: the tag of `data`, authenticated only.
    pub(crate) fn mac(&self, iv: &[u8; 12], data: &[u8]) -> Tag {
        self.tag(iv, data, &[])
    }

    /// E(K, J0) xor GHASH(H, A, C, len(A) || len(C)), J0 = IV || 1.
    fn tag(&self, iv: &[u8; 12], aad: &[u8], ciphertext: &[u8]) -> Tag {
        let mut lens = [0u8; 16];
        lens[..8].copy_from_slice(&((aad.len() as u64) * 8).to_be_bytes());
        lens[8..].copy_from_slice(&((ciphertext.len() as u64) * 8).to_be_bytes());
        let s = self.ghash.hash(&[aad, ciphertext], &lens);
        let mut j0 = [counter_block(iv, 1)];
        self.aes.encrypt_blocks(&mut j0);
        let mut t = [0u8; 16];
        for (i, o) in t.iter_mut().enumerate() {
            *o = j0[0][i] ^ s[i];
        }
        t
    }

    /// Counter mode from inc32(J0): what GCM encrypts and decrypts with
    /// (RustCrypto's `ctr`, as `aes-gcm` uses it).
    fn ctr(&self, iv: &[u8; 12], buf: &mut [u8]) {
        use aes::cipher::{InnerIvInit, StreamCipherCore};
        type Ctr32Be<C> = ctr::CtrCore<C, ctr::flavors::Ctr32BE>;
        #[cfg(target_arch = "x86_64")]
        if let Some(k) = &self.vaes {
            k.ctr(iv, 2, buf);
            return;
        }
        let iv = counter_block(iv, 2);
        match &self.aes {
            AesKey::A128(k) => Ctr32Be::inner_iv_init(k, &iv).apply_keystream_partial(buf.into()),
            AesKey::A256(k) => Ctr32Be::inner_iv_init(k, &iv).apply_keystream_partial(buf.into()),
        }
    }
}

fn counter_block(iv: &[u8; 12], counter: u32) -> Block {
    let mut b = Block::default();
    b[..12].copy_from_slice(iv);
    b[12..].copy_from_slice(&counter.to_be_bytes());
    b
}

/// The GHASH key H, with what the fast path precomputed.
#[derive(Clone)]
enum GhashKey {
    #[cfg(target_arch = "x86_64")]
    Clmul(Box<clmul::Powers>),
    Soft([u8; 16]),
}

impl GhashKey {
    fn new(h: &[u8; 16]) -> GhashKey {
        #[cfg(target_arch = "x86_64")]
        if clmul::available() {
            return GhashKey::Clmul(Box::new(clmul::Powers::new(h)));
        }
        GhashKey::Soft(*h)
    }

    /// GHASH of each of `parts` padded with zeros to whole blocks, then
    /// of `last` (the lengths block).
    fn hash(&self, parts: &[&[u8]], last: &[u8; 16]) -> [u8; 16] {
        match self {
            #[cfg(target_arch = "x86_64")]
            GhashKey::Clmul(p) => p.hash(parts, last),
            GhashKey::Soft(h) => soft_hash(h, parts, last),
        }
    }
}

/// RustCrypto's GHASH.
fn soft_hash(h: &[u8; 16], parts: &[&[u8]], last: &[u8; 16]) -> [u8; 16] {
    use ghash::universal_hash::UniversalHash;
    let mut g = <ghash::GHash as ghash::universal_hash::KeyInit>::new(h.into());
    for p in parts {
        g.update_padded(p);
    }
    g.update(&[(*last).into()]);
    g.finalize().into()
}

/// mulX_POLYVAL (RFC 8452, appendix A) of a block read little-endian.
#[cfg(target_arch = "x86_64")]
fn mulx(b: &[u8; 16]) -> [u8; 16] {
    let v = u128::from_le_bytes(*b);
    let hi = v >> 127;
    let v = (v << 1) ^ hi ^ (hi << 127) ^ (hi << 126) ^ (hi << 121);
    v.to_le_bytes()
}

#[cfg(target_arch = "x86_64")]
mod vaes {
    //! AES in GCM's counter mode (32-bit big-endian counter in the last
    //! four octets of the block) with VAES: four 512-bit registers of
    //! four blocks each, sixteen blocks per round of the loop.

    use core::arch::x86_64::*;

    pub(super) fn available() -> bool {
        std::is_x86_feature_detected!("vaes")
            && std::is_x86_feature_detected!("avx512f")
            && std::is_x86_feature_detected!("avx512bw")
            && std::is_x86_feature_detected!("aes")
    }

    /// The round keys of AES-128 (11) or AES-256 (15).
    #[derive(Clone)]
    pub(super) struct Keys {
        rk: [[u8; 16]; 15],
        rounds: usize,
    }

    impl Keys {
        /// From a 16- or 32-octet key. Only where [`available`] holds.
        pub(super) fn new(key: &[u8]) -> Keys {
            let mut k = Keys {
                rk: [[0; 16]; 15],
                rounds: if key.len() == 16 { 10 } else { 14 },
            };
            // SAFETY: `available` was checked by the caller; the key has
            // 16 or 32 octets.
            unsafe {
                if key.len() == 16 {
                    expand128(key, &mut k.rk)
                } else {
                    expand256(key, &mut k.rk)
                }
            }
            k
        }

        /// Xors `buf` with the key stream from the counter block
        /// `iv || counter`.
        pub(super) fn ctr(&self, iv: &[u8; 12], counter: u32, buf: &mut [u8]) {
            let p = buf.as_mut_ptr();
            // SAFETY: Keys exist only where `available` held; `p` holds
            // `buf.len()` octets to read and write.
            unsafe { self.ctr_vaes(iv, counter, p, p, buf.len()) }
        }

        /// Like [`Self::ctr`], from `src` into the first `src.len()`
        /// octets of `dst`, which are then initialized.
        pub(super) fn ctr_to(
            &self,
            iv: &[u8; 12],
            counter: u32,
            src: &[u8],
            dst: &mut [std::mem::MaybeUninit<u8>],
        ) {
            assert!(dst.len() >= src.len());
            // SAFETY: as for `ctr`; `dst` has room for `src.len()` octets
            // and does not overlap `src` (a shared and a unique borrow).
            unsafe {
                self.ctr_vaes(
                    iv,
                    counter,
                    src.as_ptr(),
                    dst.as_mut_ptr().cast(),
                    src.len(),
                )
            }
        }

        /// Writes `len` octets to `dst`: those at `src` xored with the key
        /// stream. `src` and `dst` are the same or do not overlap.
        #[target_feature(enable = "avx512f,avx512bw,vaes,aes")]
        unsafe fn ctr_vaes(
            &self,
            iv: &[u8; 12],
            counter: u32,
            src: *const u8,
            dst: *mut u8,
            len: usize,
        ) {
            let n = self.rounds;
            // SAFETY: unaligned loads and stores of whole registers within
            // the `len` octets at `src` and `dst` (the caller's promise),
            // the local arrays and the round keys.
            unsafe {
                let mut k = [_mm512_setzero_si512(); 15];
                for (r, key) in k.iter_mut().enumerate().take(n + 1) {
                    *key = _mm512_broadcast_i32x4(_mm_loadu_si128(self.rk[r].as_ptr().cast()));
                }
                // The IV in octets 0-11 of each block, zeros in 12-15.
                let mut ivs = [0u8; 64];
                for b in ivs.as_chunks_mut::<16>().0 {
                    b[..12].copy_from_slice(iv);
                }
                let ivs = _mm512_loadu_si512(ivs.as_ptr().cast());
                // Moves the counter, a little-endian dword at octet 12 of
                // each block, to octets 12-15 big-endian, and zeros the
                // rest.
                let mut swap = [0x80u8; 64];
                for b in swap.as_chunks_mut::<16>().0 {
                    b[12..].copy_from_slice(&[15, 14, 13, 12]);
                }
                let swap = _mm512_loadu_si512(swap.as_ptr().cast());
                let c = counter as i32;
                // Block j of a register holds counter + j in dword 3.
                let mut ctr = _mm512_set_epi32(
                    c.wrapping_add(3),
                    0,
                    0,
                    0,
                    c.wrapping_add(2),
                    0,
                    0,
                    0,
                    c.wrapping_add(1),
                    0,
                    0,
                    0,
                    c,
                    0,
                    0,
                    0,
                );
                let four = _mm512_set_epi32(4, 0, 0, 0, 4, 0, 0, 0, 4, 0, 0, 0, 4, 0, 0, 0);
                let block = |ctr: __m512i| _mm512_or_si512(_mm512_shuffle_epi8(ctr, swap), ivs);
                let mut at = 0;
                while at < len {
                    let n_here = (len - at).min(256);
                    let mut v = [_mm512_setzero_si512(); 4];
                    for x in v.iter_mut() {
                        *x = _mm512_xor_si512(block(ctr), k[0]);
                        ctr = _mm512_add_epi32(ctr, four);
                    }
                    for key in &k[1..n] {
                        for x in v.iter_mut() {
                            *x = _mm512_aesenc_epi128(*x, *key);
                        }
                    }
                    for x in v.iter_mut() {
                        *x = _mm512_aesenclast_epi128(*x, k[n]);
                    }
                    if n_here == 256 {
                        for (i, x) in v.iter().enumerate() {
                            let d = _mm512_loadu_si512(src.add(at + 64 * i).cast());
                            _mm512_storeu_si512(
                                dst.add(at + 64 * i).cast(),
                                _mm512_xor_si512(d, *x),
                            );
                        }
                    } else {
                        let mut stream = [0u8; 256];
                        for (i, x) in v.iter().enumerate() {
                            _mm512_storeu_si512(stream.as_mut_ptr().add(64 * i).cast(), *x);
                        }
                        for (i, s) in stream.iter().enumerate().take(n_here) {
                            *dst.add(at + i) = *src.add(at + i) ^ s;
                        }
                    }
                    at += n_here;
                }
            }
        }
    }

    /// The AES-128 key expansion (FIPS 197, 5.2) with AESKEYGENASSIST.
    #[target_feature(enable = "aes,sse2")]
    unsafe fn expand128(key: &[u8], rk: &mut [[u8; 16]; 15]) {
        // SAFETY: unaligned loads and stores of 16 octets.
        unsafe {
            let mut t = _mm_loadu_si128(key.as_ptr().cast());
            _mm_storeu_si128(rk[0].as_mut_ptr().cast(), t);
            macro_rules! round {
                ($i:expr, $rcon:expr) => {
                    let a = _mm_aeskeygenassist_si128(t, $rcon);
                    t = spread(t, _mm_shuffle_epi32(a, 0xff));
                    _mm_storeu_si128(rk[$i].as_mut_ptr().cast(), t);
                };
            }
            round!(1, 0x01);
            round!(2, 0x02);
            round!(3, 0x04);
            round!(4, 0x08);
            round!(5, 0x10);
            round!(6, 0x20);
            round!(7, 0x40);
            round!(8, 0x80);
            round!(9, 0x1b);
            round!(10, 0x36);
        }
    }

    /// The AES-256 key expansion (FIPS 197, 5.2) with AESKEYGENASSIST.
    #[target_feature(enable = "aes,sse2")]
    unsafe fn expand256(key: &[u8], rk: &mut [[u8; 16]; 15]) {
        // SAFETY: unaligned loads and stores of 16 octets.
        unsafe {
            let mut a = _mm_loadu_si128(key.as_ptr().cast());
            let mut b = _mm_loadu_si128(key.as_ptr().add(16).cast());
            _mm_storeu_si128(rk[0].as_mut_ptr().cast(), a);
            _mm_storeu_si128(rk[1].as_mut_ptr().cast(), b);
            macro_rules! first {
                ($i:expr, $rcon:expr) => {
                    // RotWord, SubWord and Rcon of the last word of `b`.
                    let g = _mm_aeskeygenassist_si128(b, $rcon);
                    a = spread(a, _mm_shuffle_epi32(g, 0xff));
                    _mm_storeu_si128(rk[$i].as_mut_ptr().cast(), a);
                };
            }
            macro_rules! second {
                ($i:expr) => {
                    // SubWord (no rotation, no Rcon) of the last word of `a`.
                    let g = _mm_aeskeygenassist_si128(a, 0);
                    b = spread(b, _mm_shuffle_epi32(g, 0xaa));
                    _mm_storeu_si128(rk[$i].as_mut_ptr().cast(), b);
                };
            }
            first!(2, 0x01);
            second!(3);
            first!(4, 0x02);
            second!(5);
            first!(6, 0x04);
            second!(7);
            first!(8, 0x08);
            second!(9);
            first!(10, 0x10);
            second!(11);
            first!(12, 0x20);
            second!(13);
            first!(14, 0x40);
        }
    }

    /// w[i] = w[i-1] xor w[i-Nk] for the four words of `prev`, the first
    /// one also xored with `g` (each word of `g` the same).
    #[inline(always)]
    unsafe fn spread(prev: __m128i, g: __m128i) -> __m128i {
        // SAFETY: SSE2 register operations.
        unsafe {
            let mut t = prev;
            let mut s = _mm_slli_si128(t, 4);
            t = _mm_xor_si128(t, s);
            s = _mm_slli_si128(s, 4);
            t = _mm_xor_si128(t, s);
            s = _mm_slli_si128(s, 4);
            t = _mm_xor_si128(t, s);
            _mm_xor_si128(t, g)
        }
    }
}

#[cfg(target_arch = "x86_64")]
mod clmul {
    //! POLYVAL with PCLMULQDQ: dot(a, b) = a * b * x^-128 in
    //! GF(2)[x] / (x^128 + x^127 + x^126 + x^121 + 1). Eight blocks:
    //! dot(y ^ x1, H^8) ^ dot(x2, H^7) ^ ... ^ dot(x8, H^1), with H^k the
    //! k-th dot power, the Karatsuba products summed before the one
    //! reduction.

    use core::arch::x86_64::*;

    pub(super) fn available() -> bool {
        std::is_x86_feature_detected!("pclmulqdq") && std::is_x86_feature_detected!("ssse3")
    }

    /// H^1 .. H^16 (POLYVAL key powers), and for each the xor of its two
    /// halves (for Karatsuba), as octets.
    #[derive(Clone)]
    pub(super) struct Powers {
        h: [[u8; 16]; 16],
        k: [[u8; 16]; 16],
        /// Whether VPCLMULQDQ (AVX-512) takes sixteen blocks at a time.
        wide: bool,
    }

    impl Powers {
        pub(super) fn new(ghash_h: &[u8; 16]) -> Powers {
            let mut rev = *ghash_h;
            rev.reverse();
            let h1 = super::mulx(&rev);
            // SAFETY: `available` was checked by the caller.
            unsafe { Self::compute(&h1) }
        }

        #[target_feature(enable = "pclmulqdq,ssse3,sse2")]
        unsafe fn compute(h1: &[u8; 16]) -> Powers {
            let mut h = [[0u8; 16]; 16];
            let mut k = [[0u8; 16]; 16];
            // SAFETY: unaligned loads and stores of 16 octets.
            unsafe {
                let base = _mm_loadu_si128(h1.as_ptr().cast());
                let mut p = base;
                for i in 0..16 {
                    _mm_storeu_si128(h[i].as_mut_ptr().cast(), p);
                    _mm_storeu_si128(k[i].as_mut_ptr().cast(), halves(p));
                    let (a, b, c) = product(p, base, halves(base));
                    p = reduce(a, b, c);
                }
            }
            Powers {
                h,
                k,
                wide: std::is_x86_feature_detected!("vpclmulqdq")
                    && std::is_x86_feature_detected!("avx512f")
                    && std::is_x86_feature_detected!("avx512bw"),
            }
        }

        pub(super) fn hash(&self, parts: &[&[u8]], last: &[u8; 16]) -> [u8; 16] {
            // SAFETY: Powers exist only where `available` held.
            unsafe { self.hash_clmul(parts, last) }
        }

        #[target_feature(enable = "pclmulqdq,ssse3,sse2")]
        unsafe fn hash_clmul(&self, parts: &[&[u8]], last: &[u8; 16]) -> [u8; 16] {
            // SAFETY: unaligned loads of 16 octets within the slices,
            // and of the local arrays.
            unsafe {
                let rev = _mm_set_epi8(0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15);
                let load = |p: *const u8| _mm_shuffle_epi8(_mm_loadu_si128(p.cast()), rev);
                let mut hs = [_mm_setzero_si128(); 8];
                let mut ks = [_mm_setzero_si128(); 8];
                for i in 0..8 {
                    hs[i] = _mm_loadu_si128(self.h[i].as_ptr().cast());
                    ks[i] = _mm_loadu_si128(self.k[i].as_ptr().cast());
                }
                let mut y = _mm_setzero_si128();
                let one = |y: __m128i, x: __m128i| {
                    let (a, b, c) = product(_mm_xor_si128(y, x), hs[0], ks[0]);
                    reduce(a, b, c)
                };
                for part in parts {
                    let mut part: &[u8] = part;
                    if self.wide && part.len() >= 256 {
                        let n = part.len() / 256 * 256;
                        y = self.hash_wide(y, &part[..n]);
                        part = &part[n..];
                    }
                    let (chunks, rest) = part.as_chunks::<128>();
                    for c in chunks {
                        let p = c.as_ptr();
                        let x0 = _mm_xor_si128(y, load(p));
                        let (mut a, mut b, mut m) = product(x0, hs[7], ks[7]);
                        for j in 1..8 {
                            let (a2, b2, m2) = product(load(p.add(16 * j)), hs[7 - j], ks[7 - j]);
                            a = _mm_xor_si128(a, a2);
                            b = _mm_xor_si128(b, b2);
                            m = _mm_xor_si128(m, m2);
                        }
                        y = reduce(a, b, m);
                    }
                    let (blocks, tail) = rest.as_chunks::<16>();
                    for c in blocks {
                        y = one(y, load(c.as_ptr()));
                    }
                    if !tail.is_empty() {
                        let mut b = [0u8; 16];
                        b[..tail.len()].copy_from_slice(tail);
                        y = one(y, load(b.as_ptr()));
                    }
                }
                y = one(y, load(last.as_ptr()));
                let mut out = [0u8; 16];
                _mm_storeu_si128(out.as_mut_ptr().cast(), _mm_shuffle_epi8(y, rev));
                out
            }
        }
    }

    impl Powers {
        /// POLYVAL from `y` over `data` (a multiple of 256 octets), sixteen
        /// blocks at a time: four registers of four blocks, multiplied by
        /// H^16 .. H^1 lane by lane, summed, the four lanes folded and
        /// reduced once.
        #[target_feature(enable = "avx512f,avx512bw,vpclmulqdq,pclmulqdq,ssse3,sse2")]
        unsafe fn hash_wide(&self, y: __m128i, data: &[u8]) -> __m128i {
            // SAFETY: unaligned loads of whole registers within `data` and
            // the local arrays.
            unsafe {
                let mut rev = [0u8; 64];
                for (i, r) in rev.iter_mut().enumerate() {
                    *r = 15 - (i % 16) as u8;
                }
                let rev = _mm512_loadu_si512(rev.as_ptr().cast());
                // Register j, lane i: the power for block 4j + i of 16.
                let mut ps = [_mm512_setzero_si512(); 4];
                let mut ks = [_mm512_setzero_si512(); 4];
                for j in 0..4 {
                    let mut hb = [0u8; 64];
                    let mut kb = [0u8; 64];
                    for i in 0..4 {
                        hb[16 * i..16 * i + 16].copy_from_slice(&self.h[15 - 4 * j - i]);
                        kb[16 * i..16 * i + 16].copy_from_slice(&self.k[15 - 4 * j - i]);
                    }
                    ps[j] = _mm512_loadu_si512(hb.as_ptr().cast());
                    ks[j] = _mm512_loadu_si512(kb.as_ptr().cast());
                }
                let mut y = y;
                for c in data.as_chunks::<256>().0 {
                    let p = c.as_ptr();
                    let mut a = _mm512_setzero_si512();
                    let mut b = _mm512_setzero_si512();
                    let mut m = _mm512_setzero_si512();
                    for j in 0..4 {
                        let mut x =
                            _mm512_shuffle_epi8(_mm512_loadu_si512(p.add(64 * j).cast()), rev);
                        if j == 0 {
                            x = _mm512_xor_si512(x, _mm512_zextsi128_si512(y));
                        }
                        let xk = _mm512_xor_si512(x, _mm512_shuffle_epi32::<0x0E>(x));
                        a = _mm512_xor_si512(a, _mm512_clmulepi64_epi128(x, ps[j], 0x00));
                        b = _mm512_xor_si512(b, _mm512_clmulepi64_epi128(x, ps[j], 0x11));
                        m = _mm512_xor_si512(m, _mm512_clmulepi64_epi128(xk, ks[j], 0x00));
                    }
                    y = reduce(fold(a), fold(b), fold(m));
                }
                y
            }
        }
    }

    /// The xor of the four lanes of `v`.
    #[inline(always)]
    unsafe fn fold(v: __m512i) -> __m128i {
        // SAFETY: AVX-512F register operations, enabled by the caller.
        unsafe {
            let lo = _mm_xor_si128(
                _mm512_extracti32x4_epi32::<0>(v),
                _mm512_extracti32x4_epi32::<1>(v),
            );
            let hi = _mm_xor_si128(
                _mm512_extracti32x4_epi32::<2>(v),
                _mm512_extracti32x4_epi32::<3>(v),
            );
            _mm_xor_si128(lo, hi)
        }
    }

    /// The low half of `v` xor its high half, in the low lane.
    #[inline(always)]
    unsafe fn halves(v: __m128i) -> __m128i {
        // SAFETY: register operations of SSE2.
        unsafe { _mm_xor_si128(v, _mm_shuffle_epi32(v, 0x0E)) }
    }

    /// The three Karatsuba products of `a` by `h` (`hk`: the halves of
    /// `h` xored): lo*lo, hi*hi, (lo^hi)*(lo^hi). Sums of these are
    /// reduced by [`reduce`].
    #[inline(always)]
    unsafe fn product(a: __m128i, h: __m128i, hk: __m128i) -> (__m128i, __m128i, __m128i) {
        // SAFETY: PCLMULQDQ and SSE2 register operations, enabled by the
        // callers' target features.
        unsafe {
            (
                _mm_clmulepi64_si128(a, h, 0x00),
                _mm_clmulepi64_si128(a, h, 0x11),
                _mm_clmulepi64_si128(halves(a), hk, 0x00),
            )
        }
    }

    /// The 256-bit product from the Karatsuba terms, times x^-128,
    /// reduced (as RustCrypto's polyval does for one block).
    #[inline(always)]
    unsafe fn reduce(t0: __m128i, t1: __m128i, t2: __m128i) -> __m128i {
        // SAFETY: SSE2 register operations.
        unsafe {
            let t2 = _mm_xor_si128(t2, _mm_xor_si128(t0, t1));
            let v0 = t0;
            let v1 = _mm_xor_si128(_mm_shuffle_epi32(t0, 0x0E), t2);
            let v2 = _mm_xor_si128(t1, _mm_shuffle_epi32(t2, 0x0E));
            let v3 = _mm_shuffle_epi32(t1, 0x0E);
            let v2 = x5(
                v2,
                v0,
                _mm_srli_epi64(v0, 1),
                _mm_srli_epi64(v0, 2),
                _mm_srli_epi64(v0, 7),
            );
            let v1 = x4(
                v1,
                _mm_slli_epi64(v0, 63),
                _mm_slli_epi64(v0, 62),
                _mm_slli_epi64(v0, 57),
            );
            let v3 = x5(
                v3,
                v1,
                _mm_srli_epi64(v1, 1),
                _mm_srli_epi64(v1, 2),
                _mm_srli_epi64(v1, 7),
            );
            let v2 = x4(
                v2,
                _mm_slli_epi64(v1, 63),
                _mm_slli_epi64(v1, 62),
                _mm_slli_epi64(v1, 57),
            );
            _mm_unpacklo_epi64(v2, v3)
        }
    }

    #[inline(always)]
    unsafe fn x4(a: __m128i, b: __m128i, c: __m128i, d: __m128i) -> __m128i {
        // SAFETY: SSE2 register operations.
        unsafe { _mm_xor_si128(_mm_xor_si128(a, b), _mm_xor_si128(c, d)) }
    }

    #[inline(always)]
    unsafe fn x5(a: __m128i, b: __m128i, c: __m128i, d: __m128i, e: __m128i) -> __m128i {
        // SAFETY: SSE2 register operations.
        unsafe { _mm_xor_si128(a, x4(b, c, d, e)) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aes_gcm::aead::AeadInPlace;

    /// xorshift64, for test inputs.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn bytes(&mut self, n: usize) -> Vec<u8> {
            (0..n).map(|_| self.next() as u8).collect()
        }
    }

    fn reference(key: &[u8], iv: &[u8; 12], aad: &[u8], data: &[u8]) -> (Vec<u8>, [u8; 16]) {
        let mut buf = data.to_vec();
        let n = aes_gcm::Nonce::from(*iv);
        let t = if key.len() == 16 {
            aes_gcm::Aes128Gcm::new_from_slice(key)
                .unwrap()
                .encrypt_in_place_detached(&n, aad, &mut buf)
        } else {
            aes_gcm::Aes256Gcm::new_from_slice(key)
                .unwrap()
                .encrypt_in_place_detached(&n, aad, &mut buf)
        }
        .unwrap();
        (buf, t.into())
    }

    #[test]
    fn as_rustcrypto_on_random_inputs() {
        let mut r = Rng(0x9e37_79b9_7f4a_7c15);
        let mut lens: Vec<usize> = (0..300).collect();
        lens.extend([511, 512, 513, 1023, 1024, 1025, 4096, 4111, 65536, 65537]);
        for (i, &n) in lens.iter().enumerate() {
            for key_len in [16, 32] {
                let key = r.bytes(key_len);
                let iv: [u8; 12] = r.bytes(12).try_into().unwrap();
                let data = r.bytes(n);
                let aad = r.bytes((i * 7) % 300);
                let g = Gcm::new(&key);
                let (want, want_tag) = reference(&key, &iv, &aad, &data);
                let mut buf = data.clone();
                let tag = g.seal(&iv, &aad, &mut buf);
                assert_eq!(buf, want, "ciphertext, {n} octets");
                assert_eq!(tag, want_tag, "tag, {n} octets");
                assert_eq!(g.open_to(&iv, &aad, &buf, &tag).unwrap(), data);
                g.open(&iv, &aad, &mut buf, &tag).unwrap();
                assert_eq!(buf, data);
                // GMAC: everything as additional data.
                let (_, want_mac) = reference(&key, &iv, &data, &[]);
                assert_eq!(g.mac(&iv, &data), want_mac, "GMAC, {n} octets");
            }
        }
    }

    #[test]
    fn the_fast_ghash_equals_rustcrypto() {
        let mut r = Rng(42);
        for n in [0, 1, 15, 16, 17, 127, 128, 129, 1000, 4096, 70000] {
            let h: [u8; 16] = r.bytes(16).try_into().unwrap();
            let a = r.bytes(n / 3);
            let b = r.bytes(n);
            let last: [u8; 16] = r.bytes(16).try_into().unwrap();
            let k = GhashKey::new(&h);
            assert_eq!(
                k.hash(&[&a, &b], &last),
                soft_hash(&h, &[&a, &b], &last),
                "{n} octets"
            );
        }
    }

    #[test]
    fn without_clmul_as_with_it() {
        let mut r = Rng(7);
        for n in [0, 33, 4096, 65536] {
            let key = r.bytes(32);
            let iv: [u8; 12] = r.bytes(12).try_into().unwrap();
            let data = r.bytes(n);
            let fast = Gcm::new(&key);
            let mut soft = fast.clone();
            let mut h = [Block::default()];
            soft.aes.encrypt_blocks(&mut h);
            soft.ghash = GhashKey::Soft(h[0].into());
            let (mut a, mut b) = (data.clone(), data.clone());
            assert_eq!(fast.seal(&iv, b"x", &mut a), soft.seal(&iv, b"x", &mut b));
            assert_eq!(a, b);
            assert_eq!(fast.mac(&iv, &data), soft.mac(&iv, &data));
        }
    }

    /// Counter mode with VAES gives RustCrypto's key stream, for both
    /// key sizes, lengths around the 256-octet step and a counter that
    /// wraps.
    #[cfg(target_arch = "x86_64")]
    #[test]
    fn vaes_counter_mode_as_rustcrypto() {
        use aes::cipher::{InnerIvInit, StreamCipherCore};
        type Ctr32Be<C> = ctr::CtrCore<C, ctr::flavors::Ctr32BE>;
        if !vaes::available() {
            eprintln!("no VAES here: not tested");
            return;
        }
        let mut r = Rng(11);
        for n in [0, 1, 15, 16, 17, 255, 256, 257, 1000, 4096, 65536, 65537] {
            for key_len in [16, 32] {
                for counter in [2u32, u32::MAX - 5] {
                    let key = r.bytes(key_len);
                    let iv: [u8; 12] = r.bytes(12).try_into().unwrap();
                    let data = r.bytes(n);
                    let mut want = data.clone();
                    let block = counter_block(&iv, counter);
                    if key_len == 16 {
                        let k = Aes128::new_from_slice(&key).unwrap();
                        Ctr32Be::inner_iv_init(&k, &block)
                            .apply_keystream_partial((&mut want[..]).into());
                    } else {
                        let k = Aes256::new_from_slice(&key).unwrap();
                        Ctr32Be::inner_iv_init(&k, &block)
                            .apply_keystream_partial((&mut want[..]).into());
                    }
                    let mut got = data.clone();
                    vaes::Keys::new(&key).ctr(&iv, counter, &mut got);
                    assert_eq!(
                        got, want,
                        "{key_len}-octet key, {n} octets, counter {counter}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_wrong_tag_is_refused_and_leaves_the_data() {
        let g = Gcm::new(&[1; 16]);
        let iv = [2; 12];
        let mut buf = vec![3u8; 100];
        let mut tag = g.seal(&iv, b"aad", &mut buf);
        let sealed = buf.clone();
        tag[0] ^= 1;
        assert!(g.open(&iv, b"aad", &mut buf, &tag).is_err());
        assert_eq!(buf, sealed);
        tag[0] ^= 1;
        assert!(g.open(&iv, b"aad!", &mut buf, &tag).is_err());
    }

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn the_test_vectors_of_the_gcm_specification() {
        // McGrew and Viega, "The Galois/Counter Mode of Operation", test
        // cases 2, 4 (AES-128) and 16 (AES-256), 96-bit IVs.
        let cases = [
            (
                "00000000000000000000000000000000",
                "000000000000000000000000",
                "",
                "00000000000000000000000000000000",
                "0388dace60b6a392f328c2b971b2fe78",
                "ab6e47d42cec13bdf53a67b21257bddf",
            ),
            (
                "feffe9928665731c6d6a8f9467308308",
                "cafebabefacedbaddecaf888",
                "feedfacedeadbeeffeedfacedeadbeefabaddad2",
                "d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a721c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b39",
                "42831ec2217774244b7221b784d0d49ce3aa212f2c02a4e035c17e2329aca12e21d514b25466931c7d8f6a5aac84aa051ba30b396a0aac973d58e091",
                "5bc94fbc3221a5db94fae95ae7121a47",
            ),
            (
                "feffe9928665731c6d6a8f9467308308feffe9928665731c6d6a8f9467308308",
                "cafebabefacedbaddecaf888",
                "feedfacedeadbeeffeedfacedeadbeefabaddad2",
                "d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a721c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b39",
                "522dc1f099567d07f47f37a32a84427d643a8cdcbfe5c0c97598a2bd2555d1aa8cb08e48590dbb3da7b08b1056828838c5f61e6393ba7a0abcc9f662",
                "76fc6ece0f4e1768cddf8853bb2d551b",
            ),
        ];
        for (key, iv, aad, plain, cipher, tag) in cases {
            let g = Gcm::new(&hex(key));
            let iv: [u8; 12] = hex(iv).try_into().unwrap();
            let mut buf = hex(plain);
            let t = g.seal(&iv, &hex(aad), &mut buf);
            assert_eq!(buf, hex(cipher));
            assert_eq!(t.to_vec(), hex(tag));
        }
    }
}
