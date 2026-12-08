mod cyclic_poly;
mod git_rabin;

pub use cyclic_poly::CyclicPoly32;
pub use cyclic_poly::CyclicPoly64;
pub use git_rabin::GitRabin;

pub trait RollingHash {
    const WINDOW: usize;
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

#[cfg(test)]
mod tests {
    use super::*;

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

    fn verify_rolling<H: RollingHash>() {
        let size = H::WINDOW;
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
