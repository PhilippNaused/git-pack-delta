mod cyclic_poly;
mod git_rabin;

pub use cyclic_poly::CyclicPoly32;
pub use cyclic_poly::CyclicPoly64;
pub use git_rabin::GitRabin;

pub trait RollingHash {
    fn value(&self) -> u32;
    fn from_slice(data: &[u8]) -> Self;
    fn reset_with(&mut self, data: &[u8]);
    fn roll_once(&mut self, new: u8, old: u8);
    fn value_from_slice(data: &[u8]) -> u32;
}

#[inline]
const fn reduce(h: u64) -> u32 {
    const GOLDEN_RATIO: u64 = 0x9e3779b97f4a7c15;
    (h.wrapping_mul(GOLDEN_RATIO) >> 32) as u32
}

pub const INVALID_HASH: u32 = !0;
pub const HASH_WINDOW_SIZE: usize = 16;

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    const SAMPLE_DATA: &[u8] = include_bytes!("../../tests/data/diff-delta.c");

    #[test]
    fn verify_rolling_git_rabin() {
        verify_rolling::<GitRabin>();
    }

    #[test]
    fn verify_rolling_cyclic_poly_32() {
        verify_rolling::<CyclicPoly32>();
    }

    #[test]
    fn verify_rolling_cyclic_poly_64() {
        verify_rolling::<CyclicPoly64>();
    }

    #[test]
    fn count_collisions_git_rabin() {
        verify_hash_collisions::<GitRabin>(0, 101);
    }

    #[test]
    fn count_collisions_cyclic_poly_32() {
        verify_hash_collisions::<CyclicPoly32>(0, 85);
    }

    #[test]
    fn count_collisions_cyclic_poly_64() {
        verify_hash_collisions::<CyclicPoly64>(0, 96);
    }

    fn verify_hash_collisions<H: RollingHash>(exp: u32, exp2: u32) {
        let data = SAMPLE_DATA;
        let size = HASH_WINDOW_SIZE;
        let mut collisions = 0;
        let mut hashes: HashMap<u32, Vec<usize>> = HashMap::new();
        let mut buckets: HashMap<u32, u32> = HashMap::new();
        let mask = crate::index::get_h_size((data.len() / size) as u32) - 1;
        for i in 0..data.len() - size + 1 {
            let window = &data[i..i + size];
            let hash = H::value_from_slice(window);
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

        assert_eq!(collisions, exp);
        assert_eq!(max_bucket_size, exp2);
    }

    fn verify_rolling<H: RollingHash>() {
        let size = HASH_WINDOW_SIZE;
        let data = SAMPLE_DATA;
        let mut rolling = H::from_slice(&data[..size]);
        let mut i = size;
        while i < data.len() - 1 {
            let old = data[i - size];
            let new = data[i];
            let window = &data[i - size + 1..i + 1];
            rolling.roll_once(new, old);
            let new_value = rolling.value();
            let compare = H::from_slice(window).value();
            let compare2 = H::value_from_slice(window);

            assert_eq!(compare, compare2);
            assert_eq!(new_value, compare2);
            assert_eq!(new_value, compare2);
            assert_ne!(new_value, INVALID_HASH);
            i += 1;
        }
    }
}
