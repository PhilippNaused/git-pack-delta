//! SIMD accelerated utilities for counting the number of matching bytes from the start of two slices.

#[allow(unused_imports)]
#[cfg(target_arch = "x86")]
use core::arch::x86::*;
#[allow(unused_imports)]
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64::*;

use crate::CpuFlags;

// TODO: try returning u32 on all paths

/// Counts the number of matching bytes from the start of two slices.
/// ```
/// let i = git_pack_delta::match_bytes::count_matches(b"Hello, World!", b"Hello, world!");
/// assert_eq!(i, 7);
/// ```
#[inline]
pub fn count_matches(a: &[u8], b: &[u8]) -> usize {
    count_matches_cpu(a, b, CpuFlags::default())
}

#[inline(always)]
#[allow(unused_variables)]
pub(crate) fn count_matches_cpu(a: &[u8], b: &[u8], cpu: CpuFlags) -> usize {
    cfg_select! {
        // target_feature = "neon" => unsafe { count_matches_neon(a, b) },
        target_feature = "avx512bw" => unsafe { count_matches_avx512bw(a, b) },
        any(target_arch = "x86", target_arch = "x86_64") => count_matches_x86(a, b, cpu),
        target_arch = "aarch64" => count_matches_aarch64(a, b, cpu),
        _ => count_matches_u128(a, b),
    }
}

#[inline]
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
fn count_matches_x86(a: &[u8], b: &[u8], cpu: CpuFlags) -> usize {
    if cpu.has_avx512bw() {
        unsafe { count_matches_avx512bw(a, b) }
    } else if cpu.has_avx2() {
        unsafe { count_matches_avx2(a, b) }
    } else if cpu.has_sse2() {
        unsafe { count_matches_sse2(a, b) }
    } else {
        count_matches_u128(a, b)
    }
}

#[inline]
#[cfg(target_arch = "aarch64")]
// #[cfg(not(target_feature = "neon"))]
fn count_matches_aarch64(a: &[u8], b: &[u8], cpu: CpuFlags) -> usize {
    if cpu.has_neon() {
        unsafe { count_matches_neon(a, b) }
    } else {
        count_matches_u128(a, b)
    }
}

/// Fallback implementation for when the remaining bytes do not fit into a full word.
fn count_matches_u8(a: &[u8], b: &[u8]) -> usize {
    a.iter().zip(b).take_while(|(x, y)| **x == **y).count()
}

#[inline]
pub fn count_matches_rev(a: &[u8], b: &[u8]) -> usize {
    cfg_select! {
        target_pointer_width = "64" => count_matches_rev_u128(a, b),
        _ => count_matches_rev_usize(a, b),
    }
}

fn count_matches_rev_scalar(a: &[u8], b: &[u8]) -> usize {
    a.iter()
        .rev()
        .zip(b.iter().rev())
        .take_while(|(x, y)| **x == **y)
        .count()
}

#[allow(unused)]
fn count_matches_rev_usize(a: &[u8], b: &[u8]) -> usize {
    let len = a.len().min(b.len());
    let a = &a[a.len() - len..];
    let b = &b[b.len() - len..];
    debug_assert_eq!(a.len(), b.len());
    debug_assert_eq!(a.len(), len);
    let mut i = 0;
    const SIZE: usize = core::mem::size_of::<usize>();
    while i + SIZE <= len {
        let offset = len - i - SIZE;
        unsafe {
            let a = usize::from_ne_bytes(a[offset..offset + SIZE].try_into().unwrap_unchecked());
            let b = usize::from_ne_bytes(b[offset..offset + SIZE].try_into().unwrap_unchecked());
            let c = a ^ b;
            if c != 0 {
                let z = cfg_select! {
                    target_endian = "little" => c.leading_zeros(),
                    _ => c.trailing_zeros(),
                };
                return i + ({ z / 8 } as usize);
            }
        }
        i += SIZE;
    }
    i + count_matches_rev_scalar(&a[..len - i], &b[..len - i])
}

#[cfg(target_pointer_width = "64")]
fn count_matches_rev_u128(a: &[u8], b: &[u8]) -> usize {
    let len = a.len().min(b.len());
    let a = &a[a.len() - len..];
    let b = &b[b.len() - len..];
    debug_assert_eq!(a.len(), b.len());
    debug_assert_eq!(a.len(), len);
    let mut i = 0;
    const SIZE: usize = core::mem::size_of::<u128>();
    while i + SIZE <= len {
        let offset = len - i - SIZE;
        unsafe {
            let a = u128::from_ne_bytes(a[offset..offset + SIZE].try_into().unwrap_unchecked());
            let b = u128::from_ne_bytes(b[offset..offset + SIZE].try_into().unwrap_unchecked());
            let c = a ^ b;
            if c != 0 {
                let z = cfg_select! {
                    target_endian = "little" => c.leading_zeros(),
                    _ => c.trailing_zeros(),
                };
                return i + ({ z / 8 } as usize);
            }
        }
        i += SIZE;
    }
    i + count_matches_rev_scalar(&a[..len - i], &b[..len - i])
}

trait NumWord: Sized {
    const SIZE: usize = core::mem::size_of::<Self>();
    // both methods must be "unsafe" to use #[target_feature]
    unsafe fn from_ne_slice(bytes: &[u8]) -> Self;
    unsafe fn count_matches(a: Self, b: Self) -> Option<usize>;
}

impl NumWord for u128 {
    // The compiler should translate this into SIMD instructions (if available)
    #[inline]
    unsafe fn from_ne_slice(bytes: &[u8]) -> Self {
        debug_assert!(bytes.len() >= Self::SIZE);
        let array = unsafe { bytes[..Self::SIZE].try_into().unwrap_unchecked() };
        Self::from_ne_bytes(array)
    }
    #[inline]
    unsafe fn count_matches(a: Self, b: Self) -> Option<usize> {
        let c = a ^ b;
        if c != 0 {
            let z = cfg_select! {
                target_endian = "little" => c.trailing_zeros(),
                _ => c.leading_zeros(),
            };
            Some({ z / 8 } as usize)
        } else {
            None
        }
    }
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
impl NumWord for __m128i {
    #[inline]
    #[target_feature(enable = "sse2")]
    unsafe fn from_ne_slice(bytes: &[u8]) -> Self {
        debug_assert!(bytes.len() >= Self::SIZE);
        #[cfg(target_feature = "sse3")]
        unsafe {
            _mm_lddqu_si128(bytes.as_ptr().cast())
        }
        #[cfg(not(target_feature = "sse3"))]
        unsafe {
            _mm_loadu_si128(bytes.as_ptr().cast())
        }
    }
    #[inline]
    #[target_feature(enable = "sse2")]
    unsafe fn count_matches(a: Self, b: Self) -> Option<usize> {
        let c = _mm_cmpeq_epi8(a, b);
        let c = _mm_movemask_epi8(c);
        if c != 0xffff {
            return Some(c.trailing_ones() as usize);
        }
        None
    }
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
impl NumWord for __m256i {
    #[inline]
    #[target_feature(enable = "avx2")]
    unsafe fn from_ne_slice(bytes: &[u8]) -> Self {
        debug_assert!(bytes.len() >= Self::SIZE);
        unsafe { _mm256_lddqu_si256(bytes.as_ptr().cast()) }
    }
    #[inline]
    #[target_feature(enable = "avx2")]
    unsafe fn count_matches(a: Self, b: Self) -> Option<usize> {
        #[cfg(all(target_feature = "avx512bw", target_feature = "avx512vl"))]
        unsafe {
            let c = _mm256_cmpneq_epu8_mask(a, b);
            if c != 0 {
                return Some(c.trailing_zeros() as usize);
            }
        }
        #[cfg(not(all(target_feature = "avx512bw", target_feature = "avx512vl")))]
        {
            let c = _mm256_cmpeq_epi8(a, b);
            let c = _mm256_movemask_epi8(c);
            if c != -1 {
                return Some(c.trailing_ones() as usize);
            }
        }
        None
    }
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
impl NumWord for __m512i {
    #[inline]
    #[target_feature(enable = "avx512bw")]
    unsafe fn from_ne_slice(bytes: &[u8]) -> Self {
        debug_assert!(bytes.len() >= Self::SIZE);
        #[cfg(target_feature = "avx512f")]
        unsafe {
            _mm512_loadu_si512(bytes.as_ptr().cast())
        }
        #[cfg(not(target_feature = "avx512f"))]
        unsafe {
            _mm512_loadu_epi8(bytes.as_ptr().cast())
        }
    }
    #[inline]
    #[target_feature(enable = "avx512bw")]
    unsafe fn count_matches(a: Self, b: Self) -> Option<usize> {
        let c = _mm512_cmpneq_epu8_mask(a, b);
        if c != 0 {
            return Some(c.trailing_zeros() as usize);
        }
        None
    }
}

#[allow(unused_imports)]
#[cfg(target_arch = "aarch64")]
use core::arch::aarch64;

#[cfg(target_arch = "aarch64")]
impl NumWord for aarch64::uint8x16_t {
    #[inline]
    #[target_feature(enable = "neon")]
    unsafe fn from_ne_slice(bytes: &[u8]) -> Self {
        debug_assert!(bytes.len() >= Self::SIZE);
        unsafe { aarch64::vld1q_u8(bytes.as_ptr().cast()) }
    }
    #[target_feature(enable = "neon")]
    unsafe fn count_matches(a: Self, b: Self) -> Option<usize> {
        let c = aarch64::vceqq_u8(a, b);
        let indices = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];
        let indices = unsafe { aarch64::vld1q_u8(indices.as_ptr()) };
        let mismatches = aarch64::vbslq_u8(c, aarch64::vdupq_n_u8(u8::MAX), indices);
        let first = aarch64::vminvq_u8(mismatches);
        if first != u8::MAX {
            return Some(first as usize);
        }
        None
    }
}

#[allow(unused)]
fn count_matches_u128(a: &[u8], b: &[u8]) -> usize {
    count_matches_word::<u128>(a, b)
}

/// # Safety
/// UB if the CPU does not support NEON.
#[allow(unused)]
#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "neon")]
fn count_matches_neon(a: &[u8], b: &[u8]) -> usize {
    count_matches_word::<aarch64::uint8x16_t>(a, b)
}

/// # Safety
/// UB if the CPU does not support SSE2.
#[allow(unused)]
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[target_feature(enable = "sse2")]
unsafe fn count_matches_sse2(a: &[u8], b: &[u8]) -> usize {
    count_matches_word::<__m128i>(a, b)
}

/// # Safety
/// UB if the CPU does not support AVX2.
#[allow(unused)]
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[target_feature(enable = "avx2")]
unsafe fn count_matches_avx2(a: &[u8], b: &[u8]) -> usize {
    count_matches_word::<__m256i>(a, b)
}

/// # Safety
/// UB if the CPU does not support AVX512BW.
#[allow(unused)]
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[target_feature(enable = "avx512bw")]
unsafe fn count_matches_avx512bw(a: &[u8], b: &[u8]) -> usize {
    count_matches_word::<__m512i>(a, b)
}

fn count_matches_word<T: NumWord>(a: &[u8], b: &[u8]) -> usize {
    let max = a.len().min(b.len());
    let mut a = &a[..max];
    let mut b = &b[..max];
    let mut i = 0;
    while a.len() >= T::SIZE {
        unsafe {
            let a = T::from_ne_slice(&a[..T::SIZE]);
            let b = T::from_ne_slice(&b[..T::SIZE]);
            if let Some(m) = T::count_matches(a, b) {
                return i + m;
            }
        }
        a = &a[T::SIZE..];
        b = &b[T::SIZE..];
        i += T::SIZE;
    }
    i + count_matches_u8(a, b)
}

#[cfg(test)]
mod tests {
    use super::*;
    // use yare::parameterized; // can't use yare here since some of the functions are conditionally compiled

    #[test]
    fn test_count_matches_u8() {
        test_count_matches(count_matches_u8);
    }

    #[test]
    fn test_count_matches_u128() {
        test_count_matches(count_matches_u128);
    }

    #[test]
    #[cfg(target_arch = "aarch64")]
    fn test_count_matches_neon() {
        if !CpuFlags::default().has_neon() {
            return;
        }
        test_count_matches(count_matches_neon);
    }

    #[test]
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    fn test_count_matches_sse2() {
        if !CpuFlags::default().has_sse2() {
            return;
        }
        test_count_matches(count_matches_sse2);
    }

    #[test]
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    fn test_count_matches_avx2() {
        if !CpuFlags::default().has_avx2() {
            return;
        }
        test_count_matches(count_matches_avx2);
    }

    #[test]
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    fn test_count_matches_avx512bw() {
        if !CpuFlags::default().has_avx512bw() {
            return;
        }
        test_count_matches(count_matches_avx512bw);
    }

    fn test_count_matches(count: unsafe fn(&[u8], &[u8]) -> usize) {
        unsafe {
            assert_eq!(count(b"hello", b"hello"), 5);
            assert_eq!(count(b"hello", b"world"), 0);
            assert_eq!(count(b"hello", b"help"), 3);
            assert_eq!(count(b"", b"hello"), 0);
            assert_eq!(count(b"hello", b""), 0);
        }

        for size in 0..=48 {
            let buf = [0u8; 50];
            let mut buf2 = buf;
            let a = &buf[1..size + 1];
            assert_eq!(unsafe { count(a, &buf2[1..size + 1]) }, size);
            assert_eq!(unsafe { count(a, &buf2[1..size + 2]) }, size);
            assert_eq!(unsafe { count(&buf2[1..size + 2], a) }, size);
            for i in 0..size {
                buf2[i + 1] = 1;
                assert_eq!(unsafe { count(a, &buf2[1..size + 1]) }, i);
                if i + 1 < size {
                    buf2[size] = 1;
                    assert_eq!(unsafe { count(a, &buf2[1..size + 1]) }, i);
                    buf2[size] = 0;
                }
                buf2[i + 1] = 0;
            }
        }

        for _ in 0..1000 {
            let size = rand::random_range(1..=1024);
            let mut buf = vec![0u8; size];
            rand::fill(&mut buf);
            let mut buf2 = buf.clone();
            let ixd = rand::random_range(0..buf2.len());
            buf2[ixd] ^= 0xFF; // modify one byte
            let match_len = unsafe { count(&buf, &buf2) };
            assert_eq!(match_len, ixd);
        }
    }

    #[test]
    fn test_count_matches_rev_scalar() {
        test_count_matches_rev(count_matches_rev_scalar);
    }

    #[test]
    fn test_count_matches_rev_usize() {
        test_count_matches_rev(count_matches_rev_usize);
    }

    #[test]
    #[cfg(target_pointer_width = "64")]
    fn test_count_matches_rev_u128() {
        test_count_matches_rev(count_matches_rev_u128);
    }

    fn test_count_matches_rev(counter: fn(&[u8], &[u8]) -> usize) {
        assert_eq!(counter(b"hello", b"hello"), 5);
        assert_eq!(counter(b"hello", b"world"), 0);
        assert_eq!(counter(b"hello", b"jello"), 4);
        assert_eq!(counter(b"world!", b"hello, world!"), 6);
        assert_eq!(counter(b"hello, world!", b"world!"), 6);
        assert_eq!(counter(b"", b"hello"), 0);
        assert_eq!(counter(b"hello", b""), 0);

        for _ in 0..1000 {
            let size = rand::random_range(1..=1024);
            let mut buf = vec![0u8; size];
            rand::fill(&mut buf);
            let mut buf2 = buf.clone();
            let ixd = rand::random_range(0..buf2.len());
            buf2[ixd] ^= 0xFF; // modify one byte
            let match_len = counter(&buf, &buf2);
            assert_eq!(match_len, size - ixd - 1);
        }
    }
}
