//! Rabin–Karp style rolling hash using the FNV prime as base mod 2^32.

use super::HASH_WINDOW_SIZE as SIZE;
use super::RollingHash;

/// Rolling hash with an AVX-512 seed when compiled for AVX-512F and AVX-512DQ.
/// Other targets use the scalar implementation.
#[derive(Debug)]
#[repr(transparent)]
pub struct FNV(u32);

/// 2^24 + 2^8 + 0x93
/// https://en.wikipedia.org/wiki/Fowler–Noll–Vo_hash_function
const FNV_PRIME: u32 = 0x01000193;
const FNV_PRIME_INV: u32 = FNV_PRIME.wrapping_pow(SIZE as u32);

#[allow(unused)]
const POWERS: [u32; SIZE] = {
    let mut powers = [0; SIZE];
    let mut i = 0;
    while i < SIZE {
        powers[i] = FNV_PRIME.wrapping_pow((SIZE - 1 - i) as u32);
        i += 1;
    }
    powers
};

#[inline(always)]
fn seed(data: &[u8]) -> u32 {
    let array: &[u8; SIZE] = data.try_into().expect("slice with incorrect length");
    #[cfg(all(
        any(target_arch = "x86", target_arch = "x86_64"),
        target_feature = "avx512f",
        target_feature = "avx512dq"
    ))]
    unsafe {
        seed_avx512(array)
    }
    #[cfg(all(
        any(target_arch = "x86", target_arch = "x86_64"),
        target_feature = "avx2",
        not(all(target_feature = "avx512f", target_feature = "avx512dq"))
    ))]
    unsafe {
        seed_avx2(array)
    }
    #[cfg(not(all(
        any(target_arch = "x86", target_arch = "x86_64"),
        any(
            all(target_feature = "avx512f", target_feature = "avx512dq"),
            target_feature = "avx2"
        )
    )))]
    {
        seed_scalar(array)
    }
}

#[allow(unused)]
#[inline(always)]
fn seed_scalar(array: &[u8; SIZE]) -> u32 {
    let mut hash: u32 = 0;
    for &b in array {
        hash = hash.wrapping_mul(FNV_PRIME).wrapping_add(u32::from(b));
    }
    hash
}

#[cfg(all(
    any(target_arch = "x86", target_arch = "x86_64"),
    target_feature = "avx512f",
    target_feature = "avx512dq"
))]
#[inline]
unsafe fn seed_avx512(array: &[u8; SIZE]) -> u32 {
    #[cfg(target_arch = "x86")]
    use core::arch::x86::*;
    #[cfg(target_arch = "x86_64")]
    use core::arch::x86_64::*;

    // Horner's rule expanded into independent terms, modulo 2^32.
    unsafe {
        let val = _mm512_cvtepu8_epi32(_mm_loadu_epi8(array.as_ptr().cast()));
        let val_pow = _mm512_loadu_si512(POWERS.as_ptr().cast());
        let prod = _mm512_mullo_epi32(val, val_pow);
        _mm512_reduce_add_epi32(prod) as u32
    }
}

#[cfg(all(
    any(target_arch = "x86", target_arch = "x86_64"),
    target_feature = "avx2"
))]
#[inline]
unsafe fn seed_avx2(array: &[u8; SIZE]) -> u32 {
    #[cfg(target_arch = "x86")]
    use core::arch::x86::*;
    #[cfg(target_arch = "x86_64")]
    use core::arch::x86_64::*;

    // Horner's rule expanded into independent terms, modulo 2^32.
    unsafe {
        let lo = _mm256_cvtepu8_epi32(_mm_loadu_epi8(array.as_ptr().cast()));
        let hi = _mm256_cvtepu8_epi32(_mm_loadu_epi8(array.as_ptr().add(8).cast()));
        let lo_pow = _mm256_loadu_si256(POWERS.as_ptr().cast());
        let hi_pow = _mm256_loadu_si256(POWERS.as_ptr().add(8).cast());
        let prod_lo = _mm256_mullo_epi32(lo, lo_pow);
        let prod_hi = _mm256_mullo_epi32(hi, hi_pow);
        let sum = _mm256_add_epi32(prod_lo, prod_hi);
        // `_mm256_reduce_add_epi32` doesn't exist, so we have to do it manually.
        let mut lanes = [0u32; 8];
        _mm256_storeu_si256(lanes.as_mut_ptr().cast(), sum);
        lanes
            .iter()
            .fold(0u32, |total, &lane| total.wrapping_add(lane))
    }
}

#[inline(always)]
fn roll(h: u32, old: u8, new: u8) -> u32 {
    h.wrapping_mul(FNV_PRIME)
        .wrapping_sub(u32::from(old).wrapping_mul(FNV_PRIME_INV))
        .wrapping_add(u32::from(new))
}

impl RollingHash for FNV {
    #[inline]
    fn value(&self) -> u32 {
        self.0
    }

    #[inline]
    fn from_slice(data: &[u8]) -> Self {
        Self(seed(data))
    }

    #[inline]
    fn reset_with(&mut self, data: &[u8]) {
        self.0 = seed(data);
    }

    #[inline]
    fn roll_once(&mut self, new: u8, old: u8) {
        self.0 = roll(self.0, old, new);
    }

    #[inline]
    fn value_from_slice(data: &[u8]) -> u32 {
        seed(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seed_regression() {
        let data = b"hello world     ";
        let hash = seed(data);
        assert_eq!(hash, 1028894444);
    }

    #[cfg(all(
        any(target_arch = "x86", target_arch = "x86_64"),
        target_feature = "avx512f",
        target_feature = "avx512dq"
    ))]
    #[test]
    fn seed_avx512_matches_scalar() {
        const SAMPLE_DATA: &[u8] = include_bytes!("../../tests/data/diff-delta.c");
        let windows = SAMPLE_DATA.array_windows::<SIZE>();
        for window in windows {
            unsafe {
                assert_eq!(seed_avx512(window), seed_scalar(window));
            }
        }
    }

    #[cfg(all(
        any(target_arch = "x86", target_arch = "x86_64"),
        target_feature = "avx2"
    ))]
    #[test]
    fn seed_avx2_matches_scalar() {
        const SAMPLE_DATA: &[u8] = include_bytes!("../../tests/data/diff-delta.c");
        let windows = SAMPLE_DATA.array_windows::<SIZE>();
        for window in windows {
            unsafe {
                assert_eq!(seed_avx2(window), seed_scalar(window));
            }
        }
    }

    #[test]
    #[should_panic(expected = "slice with incorrect length")]
    fn seed_rejects_short_slice() {
        seed(&[0; SIZE - 1]);
    }

    #[test]
    #[should_panic(expected = "slice with incorrect length")]
    fn seed_rejects_long_slice() {
        seed(&[0; SIZE + 1]);
    }
}
