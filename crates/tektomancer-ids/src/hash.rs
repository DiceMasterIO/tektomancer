//! The stable hash and subseed functions (`logic/09` §hash, I21).
//!
//! Two families, both frozen by golden tests; changing any output is a
//! format change for every crate that depends on it.
//!
//! # Integer hash: [`hash`]
//!
//! For rules two crates or two blocks must agree on at high volume (edge
//! offsets, scatter tiles, noise lattices, variant picks). It is a
//! SplitMix64-finaliser chain over any number of arguments:
//!
//! ```text
//! h0     = mix(seed ^ mix(tag))
//! h(i+1) = mix(h(i) ^ rotl(arg_i as u64, ROT[i mod 8]))
//! ROT    = [0, 29, 43, 11, 53, 17, 37, 5]
//! ```
//!
//! [`hash2`] and [`hash3`] are its two- and three-argument forms. `tag` is a
//! fixed per-rule constant; [`tag`] derives one from a rule name at compile
//! time (64-bit FNV-1a of the UTF-8 bytes). [`SplitMix64`] draws a short
//! sequence from one such hash.
//!
//! # Byte hash: [`digest`] and [`subseed`]
//!
//! For keyed random streams that need more than 64 bits of state.
//! [`digest`] is BLAKE3 over the plain concatenation of its parts; framing is
//! the caller's job (fixed-width integers, at most one variable-length part,
//! placed last). This is exactly the scheme of `tektomancer-npc`'s streams
//! (`logic/13` §npc-seed). [`subseed`] derives a 64-bit seed for a named
//! sub-generator:
//!
//! ```text
//! subseed(seed, domain, args) = u64_le(first 8 bytes of
//!     BLAKE3-derive-key("arda-ids subseed v1",
//!         le64(seed) || le64(len(domain)) || domain || le64(arg_0) || …))
//! ```

/// Rotation applied to argument `i` of [`hash`], indexed `i mod 8`.
const ROT: [u32; 8] = [0, 29, 43, 11, 53, 17, 37, 5];

/// BLAKE3 key-derivation context of [`subseed`]. Never change it.
const SUBSEED_CONTEXT: &str = "arda-ids subseed v1";

/// The SplitMix64 increment.
const GAMMA: u64 = 0x9E37_79B9_7F4A_7C15;

/// The SplitMix64 avalanche on its own; [`mix`] adds the increment first.
#[must_use]
#[inline]
pub const fn finalise(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// The SplitMix64 finaliser: a bijective avalanche mix of one word.
#[must_use]
#[inline]
pub const fn mix(z: u64) -> u64 {
    finalise(z.wrapping_add(GAMMA))
}

/// The canonical integer hash of a seed, a rule tag and signed arguments.
#[must_use]
#[inline]
pub const fn hash(seed: u64, tag: u64, args: &[i64]) -> u64 {
    let mut h = mix(seed ^ mix(tag));
    let mut i = 0;
    while i < args.len() {
        h = mix(h ^ args[i].cast_unsigned().rotate_left(ROT[i % ROT.len()]));
        i += 1;
    }
    h
}

/// [`hash`] of two coordinates.
#[must_use]
#[inline]
pub const fn hash2(seed: u64, tag: u64, x: i64, y: i64) -> u64 {
    hash(seed, tag, &[x, y])
}

/// [`hash`] of three coordinates.
#[must_use]
#[inline]
pub const fn hash3(seed: u64, tag: u64, x: i64, y: i64, z: i64) -> u64 {
    hash(seed, tag, &[x, y, z])
}

/// Maps a hash to `[0, 1)` using its top 53 bits.
#[must_use]
#[inline]
pub fn unit(h: u64) -> f64 {
    #[allow(clippy::cast_precision_loss)] // 53 bits fit the mantissa exactly
    let v = (h >> 11) as f64;
    v * (1.0 / 9_007_199_254_740_992.0)
}

/// Maps a hash to `[-1, 1)`.
#[must_use]
#[inline]
pub fn signed(h: u64) -> f64 {
    unit(h) * 2.0 - 1.0
}

/// A rule tag from its name: 64-bit FNV-1a of the UTF-8 bytes.
#[must_use]
pub const fn tag(name: &str) -> u64 {
    let bytes = name.as_bytes();
    let mut h: u64 = 0xCBF2_9CE4_8422_2325;
    let mut i = 0;
    while i < bytes.len() {
        h ^= bytes[i] as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
        i += 1;
    }
    h
}

/// BLAKE3 of the concatenation of `parts`.
#[must_use]
pub fn digest(parts: &[&[u8]]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    for part in parts {
        hasher.update(part);
    }
    *hasher.finalize().as_bytes()
}

/// [`digest`] as four little-endian 64-bit words, for seeding a PRNG state.
#[must_use]
pub fn digest_words(parts: &[&[u8]]) -> [u64; 4] {
    words(&digest(parts))
}

/// A 64-bit seed for the sub-generator `domain` of `seed`, keyed by `args`.
#[must_use]
pub fn subseed(seed: u64, domain: &str, args: &[u64]) -> u64 {
    let mut hasher = blake3::Hasher::new_derive_key(SUBSEED_CONTEXT);
    hasher.update(&seed.to_le_bytes());
    hasher.update(&(domain.len() as u64).to_le_bytes());
    hasher.update(domain.as_bytes());
    for arg in args {
        hasher.update(&arg.to_le_bytes());
    }
    words(hasher.finalize().as_bytes())[0]
}

fn words(bytes: &[u8; 32]) -> [u64; 4] {
    let (chunks, _) = bytes.as_chunks::<8>();
    let mut out = [0u64; 4];
    for (word, chunk) in out.iter_mut().zip(chunks) {
        *word = u64::from_le_bytes(*chunk);
    }
    out
}

/// A SplitMix64 stream, for a short run of draws inside one keyed problem.
///
/// Seed it with a hash that names the problem, so no draw depends on how
/// many values another problem took.
#[derive(Debug, Clone)]
pub struct SplitMix64(u64);

impl SplitMix64 {
    /// The stream from `state`.
    #[must_use]
    pub const fn new(state: u64) -> Self {
        Self(state)
    }

    /// The stream from `state` without its first word: the form the settle,
    /// town, dungeon and tactical WFC streams are frozen in.
    #[must_use]
    pub const fn after_first(state: u64) -> Self {
        Self(state.wrapping_add(GAMMA))
    }

    /// The next word.
    #[inline]
    pub const fn next_u64(&mut self) -> u64 {
        let word = mix(self.0);
        self.0 = self.0.wrapping_add(GAMMA);
        word
    }

    /// Uniform in `0..n` by multiply-shift; 0, without a draw, when `n` is 0.
    pub fn below(&mut self, n: u64) -> u64 {
        if n == 0 {
            return 0;
        }
        // The high half of the product: the bias is below 2^-64 per draw.
        let wide = u128::from(self.next_u64()) * u128::from(n);
        u64::try_from(wide >> 64).unwrap_or(0)
    }

    /// Uniform in `0..n` by remainder; 0, without a draw, when `n` is 0. The
    /// society and WFC outputs are frozen in this form; new code uses
    /// [`Self::below`].
    pub const fn below_rem(&mut self, n: u64) -> u64 {
        if n == 0 {
            0
        } else {
            self.next_u64() % n
        }
    }
}
