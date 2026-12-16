//! Creates a delta encoding that can be used to create `target` from `base`.
//! ```
//! let base = "This is a pure rust implementation of Git's delta compression algorithm.";
//! let target = base.replace("Git", "git");
//! let delta = git_pack_delta::create_delta(base.as_bytes(), target.as_bytes()).unwrap();
//! assert_eq!(delta.len(), 9);
//! let target2 = git_pack_delta::patch_delta(base.as_bytes(), &delta).unwrap();
//! assert_eq!(target.as_bytes(), target2);
//! ```
//! See: <https://github.com/git/git/blob/master/diff-delta.c>
//! and <https://github.com/git/git/blob/master/patch-delta.c>

// TODO: make std optional when Cursor becomes stable in core.
// #![cfg_attr(not(feature = "std"), no_std)]

// #[macro_use]
// extern crate static_assertions_next;
extern crate alloc;

mod decode;
mod encode;
#[doc(hidden)]
pub mod hash;
mod hint;
mod index;
#[doc(hidden)]
pub mod match_bytes;
#[cfg(test)]
mod meta;
mod varint;

const COPY_CMD_FLAG: u8 = 0x80;
const ZERO_COPY_LEN: u32 = 0x10000;

pub use decode::DiffDecodeError;
pub use encode::get_delta_len;
use encode::write_delta_to;
pub use index::DeltaIndex;
use index::create_delta_index_custom;

mod cpu;
use cpu::CpuFlags;

pub fn write_delta_into(
    base: &[u8],
    index: &DeltaIndex,
    target: &[u8],
    max_output_len: usize,
    vec: &mut Vec<u8>,
) -> Option<usize> {
    if target.len() < hash::HASH_WINDOW_SIZE {
        return None;
    }
    const MAX_INITIAL_CAP: usize = 8192; // same as git
    let mut initial_cap = MAX_INITIAL_CAP.min(target.len() / 2);
    let max_op_size = 5 + 5 + 1 + hash::HASH_WINDOW_SIZE + 7;
    if initial_cap >= max_output_len {
        initial_cap = max_output_len + max_op_size + 1;
    }

    vec.reserve(max_output_len.min(initial_cap));
    let before = vec.len();
    write_delta_to(base, index, target, max_output_len, vec)?;
    let written = vec.len() - before;
    debug_assert!(written <= max_output_len);
    #[cfg(debug_assertions)]
    {
        let len = get_delta_len(base, index, target, max_output_len).unwrap();
        assert_eq!(written, len);
    }
    Some(written)
}

/// Writes delta encoding that can re-create `target` from `base` into a [`Vec<u8>`].
///
/// Requires a reusable `index` over the `base`.
/// Returns [`None`] if the output would be larger than `max_output_len`.
pub fn write_delta_to_vec(
    base: &[u8],
    index: &DeltaIndex,
    target: &[u8],
    max_output_len: usize,
) -> Option<Vec<u8>> {
    let mut output = Vec::new();
    let l = write_delta_into(base, index, target, max_output_len, &mut output)?;
    debug_assert_eq!(l, output.len());
    Some(output)
}

/// Creates a reusable hash index from a base buffer.
///
/// ```
/// let base = "This is a pure rust implementation of Git's delta compression algorithm.";
/// let index = git_pack_delta::create_delta_index(base.as_bytes()).unwrap(); // can be reused for different targets.
/// let target = base.replace("Git", "git");
/// let delta = git_pack_delta::write_delta_to_vec(base.as_bytes(), &index, target.as_bytes(), target.len()).unwrap();
/// assert_eq!(delta.len(), 9);
/// ```
pub fn create_delta_index(base: &[u8]) -> Option<DeltaIndex> {
    create_delta_index_custom(base)
}

/// Creates a delta encoding that can be used to create `target` from `base`.
///
/// ```
/// let base = "This is a pure rust implementation of Git's delta compression algorithm.";
/// let target = base.replace("Git", "git");
/// let delta = git_pack_delta::create_delta(base.as_bytes(), target.as_bytes()).unwrap();
/// assert_eq!(delta.len(), 9);
/// ```
pub fn create_delta(base: &[u8], target: &[u8]) -> Option<Vec<u8>> {
    if target.len() < hash::HASH_WINDOW_SIZE {
        return None;
    }
    let index = create_delta_index(base)?;
    let max_size = target.len() - 1;
    write_delta_to_vec(base, &index, target, max_size)
}

/// Recreates the target from the `base` and encoded `delta`.
///
/// # Errors
///
/// Fails if `delta` is invalid, doesn't match `base`, or the target is too large to fit into memory.
/// ```
/// let base = "This is a pure rust implementation of Git's delta compression algorithm.";
/// let target = base.replace("Git", "git");
/// let delta = git_pack_delta::create_delta(base.as_bytes(), target.as_bytes()).unwrap();
/// let target2 = git_pack_delta::patch_delta(base.as_bytes(), &delta).unwrap();
/// assert_eq!(target.as_bytes(), target2);
/// ```
pub fn patch_delta(base: &[u8], delta: &[u8]) -> Result<Vec<u8>, DiffDecodeError> {
    let mut data = vec![];
    decode::decode(base, delta, &mut data)?;
    Ok(data)
}

#[cfg(test)]
fn create_modified(base: &[u8], difference: f64) -> Vec<u8> {
    assert!(
        (0.0..=1.0).contains(&difference),
        "difference must be between 0 and 1"
    );
    use rand::{RngExt, SeedableRng};
    let mut r = rand::rngs::Xoshiro256PlusPlus::seed_from_u64(42);
    let mut target = Vec::with_capacity(base.len());
    let mut i = 0;
    while i < base.len() {
        let upper = (i + r.random_range(20..50)).min(base.len());
        let chunk = &base[i..upper];
        i = upper;
        if !r.random_bool(difference) {
            target.extend_from_slice(chunk);
            continue;
        }

        match r.random_range(0..3) {
            0 => {}
            edit => {
                let source = r.random_range(0..=base.len() - chunk.len());
                let replacement = &base[source..source + chunk.len()];
                target.extend_from_slice(replacement);
                if edit == 1 {
                    target.extend_from_slice(chunk);
                } else if replacement == chunk {
                    *target.last_mut().unwrap() ^= 1;
                }
            }
        }
    }
    target
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_DATA: &[u8] = include_bytes!("../tests/data/diff-delta.c");

    #[test]
    fn example1() {
        let base = "This is a pure rust implementation of Git's delta compression algorithm.";
        let target = base.replace("Git", "git");
        let delta = create_delta(base.as_bytes(), target.as_bytes()).unwrap();
        assert_eq!(delta.len(), 9);
        let target2 = patch_delta(base.as_bytes(), &delta).unwrap();
        assert_eq!(target.as_bytes(), target2);
    }

    #[test]
    fn test_round_trip_000() {
        test_round_trip(0.00, 7);
    }

    #[test]
    fn test_round_trip_001() {
        test_round_trip(0.01, 61);
    }

    #[test]
    fn test_round_trip_005() {
        test_round_trip(0.05, 177);
    }

    #[test]
    fn test_round_trip_100() {
        test_round_trip(1.0, 3729);
    }

    fn test_round_trip(diff: f64, exp: usize) {
        let base = SAMPLE_DATA;
        let target = create_modified(base, diff);
        // use std::io::Write;
        // let mut file = std::fs::File::create("tests\\data\\diff-delta_mod.c").unwrap();
        // write!(file, "{}", String::from_utf8_lossy(&target)).unwrap();

        let index = create_delta_index_custom(base).unwrap();

        let mut meta = crate::meta::MetaWriter::new();
        encode::write_delta_to(base, &index, &target, usize::MAX, &mut meta).unwrap();

        let delta = write_delta_to_vec(base, &index, &target, usize::MAX).unwrap();
        let decoded = patch_delta(base, &delta).unwrap();
        assert_eq!(delta.len(), exp);
        assert_eq!(decoded, target);
    }
}
