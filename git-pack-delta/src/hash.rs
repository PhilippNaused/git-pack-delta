//! Rabin–Karp style rolling hash using the FNV prime as base mod 2^32.

use crate::CpuFlags;

pub const INVALID_HASH: u32 = !0;
pub const HASH_WINDOW_SIZE: usize = 16;

use HASH_WINDOW_SIZE as SIZE;

/// 2^24 + 2^8 + 0x93
/// <https://en.wikipedia.org/wiki/Fowler–Noll–Vo_hash_function>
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
pub fn seed_hash(data: &[u8]) -> u32 {
    seed_hash_cpu(data, CpuFlags::default())
}

#[inline(always)]
#[allow(unused_variables)]
pub(crate) fn seed_hash_cpu(data: &[u8], cpu: CpuFlags) -> u32 {
    let array: &[u8; SIZE] = data.try_into().expect("slice with incorrect length");
    cfg_select! {
        all(target_feature = "avx512f", target_feature = "avx512dq") => unsafe { seed_avx512(array) },
        any(target_arch = "x86", target_arch = "x86_64") => seed_hash_x86(array, cpu),
        // TODO: add aarch64 optimized version
        _ => seed_scalar(array),
    }
}

#[inline]
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
fn seed_hash_x86(data: &[u8], cpu: CpuFlags) -> u32 {
    let array: &[u8; SIZE] = data.try_into().expect("slice with incorrect length");
    if cpu.has_avx512bw() && cpu.has_avx512dq() {
        unsafe { seed_avx512(array) }
    } else if cpu.has_avx2() {
        unsafe { seed_avx2(array) }
    } else {
        seed_scalar(array)
    }
}

#[allow(unused)]
#[inline]
fn seed_scalar(array: &[u8; SIZE]) -> u32 {
    let mut hash: u32 = 0;
    for &b in array {
        hash = hash.wrapping_mul(FNV_PRIME).wrapping_add(u32::from(b));
    }
    hash
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[target_feature(enable = "avx512f,avx512dq")]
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

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[target_feature(enable = "avx2")]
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
pub fn roll_hash(h: u32, old: u8, new: u8) -> u32 {
    h.wrapping_mul(FNV_PRIME)
        .wrapping_sub(u32::from(old).wrapping_mul(FNV_PRIME_INV))
        .wrapping_add(u32::from(new))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    const SAMPLE_DATA: &[u8] = include_bytes!("../tests/data/diff-delta.c");

    #[test]
    fn seed_regression() {
        let data = b"hello world     ";
        let hash = seed_hash(data);
        assert_eq!(hash, 1028894444);
    }

    #[test]
    fn roll0() {
        let hash = roll_hash(0, 0, 0);
        assert_eq!(hash, 0);
    }

    // TODO: write kani-proof that hash cannot be `INVALID_HASH`.

    #[test]
    fn seed0() {
        let hash = seed_hash(&[0; SIZE]);
        assert_eq!(hash, 0);
    }

    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    #[test]
    fn seed_avx512_matches_scalar() {
        let cpu = CpuFlags::default();
        if !(cpu.has_avx512bw() && cpu.has_avx512dq()) {
            return;
        }

        const SAMPLE_DATA: &[u8] = include_bytes!("../tests/data/diff-delta.c");
        let windows = SAMPLE_DATA.array_windows::<SIZE>();
        for window in windows {
            unsafe {
                assert_eq!(seed_avx512(window), seed_scalar(window));
            }
        }
    }

    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    #[test]
    fn seed_avx2_matches_scalar() {
        if !CpuFlags::default().has_avx2() {
            return;
        }

        const SAMPLE_DATA: &[u8] = include_bytes!("../tests/data/diff-delta.c");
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
        seed_hash(&[0; SIZE - 1]);
    }

    #[test]
    #[should_panic(expected = "slice with incorrect length")]
    fn seed_rejects_long_slice() {
        seed_hash(&[0; SIZE + 1]);
    }

    #[test]
    fn verify_hash_collisions() {
        let data = SAMPLE_DATA;
        let size = HASH_WINDOW_SIZE;
        let mut collisions = 0;
        let mut hashes: HashMap<u32, Vec<usize>> = HashMap::new();
        let mut buckets: HashMap<u32, u32> = HashMap::new();
        let mask = crate::index::get_bucket_count((data.len() / size) as u32) - 1;
        for i in 0..data.len() - size + 1 {
            let window = &data[i..i + size];
            let hash = seed_hash(window);
            let hash2 = hash & mask;
            if let Some(v) = hashes.get_mut(&hash) {
                for &prev_index in v.iter() {
                    let prev_window = &data[prev_index..prev_index + size];
                    if prev_window != window {
                        // same hash but different content -> hash collision
                        collisions += 1;
                        break;
                    }
                }
                v.push(i);
            } else {
                hashes.insert(hash, vec![i]);
            }
            if let Some(v) = buckets.get_mut(&hash2) {
                *v += 1;
            } else {
                buckets.insert(hash2, 1);
            }
        }

        let max_bucket_size = *buckets.values().max().unwrap_or(&0);

        assert_eq!(collisions, 0);
        assert_eq!(max_bucket_size, 95);
    }

    #[test]
    fn verify_rolling() {
        let size = HASH_WINDOW_SIZE;
        let data = SAMPLE_DATA;
        let mut rolling = seed_hash(&data[..size]);
        let mut i = size;
        while i < data.len() - 1 {
            let old = data[i - size];
            let new = data[i];
            let window = &data[i - size + 1..i + 1];
            rolling = roll_hash(rolling, old, new);
            let compare = seed_hash(window);

            assert_eq!(rolling, compare);
            assert_ne!(rolling, INVALID_HASH);
            i += 1;
        }
    }
}
