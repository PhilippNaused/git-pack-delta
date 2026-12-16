//! <https://github.com/git/git/blob/master/diff-delta.c>

use crate::cpu::CpuFlags;
use crate::hash::HASH_WINDOW_SIZE;
use crate::hash::roll_hash;
use crate::hash::seed_hash_cpu;
use crate::hint::*;
use crate::index::DeltaIndex;
use crate::match_bytes;
use crate::varint;
use crate::{COPY_CMD_FLAG, ZERO_COPY_LEN};

/// Maximum length of an insert instruction
pub const MAX_INSERT_LEN: usize = 127;
/// Maximum length of a copy instruction
pub const MAX_COPY_LEN: u32 = (1 << (3 * 8)) - 1; // 16 MiB -1
const GOOD_MATCH_LENGTH: u32 = 4096; // good enough

/// A writer for delta instructions
pub trait DeltaWriter {
    /// Emits a length prefixes for the base and target.
    fn emit_header(&mut self, base_len: usize, target_len: usize);
    /// Emits a single insert instruction with the given data.
    fn emit_literal(&mut self, data: &[u8]);
    /// Emits a copy instruction with the given offset and length.
    fn emit_copy(&mut self, offset: u32, length: u32);
    /// Returns the total length of the emitted delta instructions.
    fn len(&self) -> usize;
    /// Emits insert instructions with the given data.
    /// This will automatically split the data into chunks of at most [`MAX_INSERT_LEN`].
    fn emit_literals(&mut self, data: &[u8]) {
        for chunk in data.chunks(MAX_INSERT_LEN) {
            self.emit_literal(chunk);
        }
    }
}

/// Returns the length of the delta encoding for the given base and target using the specified index.
///
/// If the length of the delta would exceed `max_output_len`, returns [`None`] instead.
/// This is ~10-20% faster than actually writing the delta and requires no memory allocations.
pub fn get_delta_len(
    base: &[u8],
    index: &DeltaIndex,
    target: &[u8],
    max_output_len: usize,
) -> Option<usize> {
    let mut writer = LengthWriter::default();
    write_delta_to(base, index, target, max_output_len, &mut writer)?;
    Some(writer.0)
}

/// Writes delta encoding that can re-create `target` from `base` into a [`DeltaWriter`] (e.g., [`Vec<u8>`]).
///
/// Requires a reusable `index` over the `base`.
/// Returns [`None`] if the output would be larger than `max_output_len`.
/// Assumes that `writer` is empty.
pub fn write_delta_to(
    base: &[u8],
    index: &DeltaIndex,
    target: &[u8],
    max_output_len: usize,
    writer: &mut impl DeltaWriter,
) -> Option<()> {
    let base_len = base.len();
    let target_len = target.len();
    if target_len < HASH_WINDOW_SIZE {
        cold_path();
        return None;
    }
    debug_assert_eq!(writer.len(), 0);

    writer.emit_header(base_len, target_len);

    let initial_data = &target[..HASH_WINDOW_SIZE];
    let cpu = CpuFlags::default();
    // initialize the rolling hash:
    let mut hash = seed_hash_cpu(initial_data.try_into().unwrap(), cpu);
    let mut pending_insert_len = HASH_WINDOW_SIZE; // size of pending insert command
    let mut target_pos = HASH_WINDOW_SIZE; // ptr in target

    while target_pos < target_len && writer.len() <= max_output_len {
        let mut current_match_offset: u32 = 0;
        let mut current_match_len: u32 = 0;
        debug_assert!(target_pos >= HASH_WINDOW_SIZE);
        // update rolling hash
        hash = roll_hash(
            hash,
            target[target_pos - HASH_WINDOW_SIZE],
            target[target_pos],
        );
        // find matches
        for new_offset in index.iter_offsets(hash) {
            // check if the new match could extend the current match
            let new_end = new_offset as usize + current_match_len as usize;
            let target_end = target_pos + current_match_len as usize;
            if new_end >= base_len || target_end >= target_len {
                cold_path();
                // match would go out of bounds
                continue;
            }
            if base[new_end] != target[target_end] {
                // mismatch at the next byte => not better match
                continue;
            }
            cold_path();
            // count the length of the match (SIMD accelerated)
            let new_match_len = match_bytes::count_matches_cpu(
                &base[new_offset as usize..],
                &target[target_pos..],
                cpu,
            );
            if likely(new_match_len > current_match_len) {
                // found a better match
                current_match_offset = new_offset;
                current_match_len = new_match_len;
                if current_match_len >= GOOD_MATCH_LENGTH {
                    cold_path();
                    break; // good enough, stop searching for matches
                }
            }
        }

        if likely(current_match_len < 4) {
            // bad match => use insert command instead
            pending_insert_len += 1;
            target_pos += 1;
        } else {
            // good match
            // try to back-extend the match to include the pending insert bytes
            let extend = match_bytes::count_matches_rev(
                &base[..current_match_offset as usize],
                &target[target_pos - pending_insert_len..target_pos],
            ) as usize;
            debug_assert!(extend <= pending_insert_len);
            // dbg!(extend);

            if likely(extend > 0) {
                current_match_offset -= extend as u32;
                current_match_len += extend as u32;
                pending_insert_len -= extend;
                target_pos -= extend;
            }
            if unlikely(pending_insert_len > 0) {
                // flush remaining insert commands
                writer.emit_literals(&target[target_pos - pending_insert_len..target_pos]);
                pending_insert_len = 0;
            }

            current_match_len = current_match_len.min(MAX_COPY_LEN);
            writer.emit_copy(current_match_offset, current_match_len);
            target_pos += current_match_len as usize;

            // re-seed hash
            debug_assert!(target_pos >= HASH_WINDOW_SIZE);
            let window = &target[target_pos - HASH_WINDOW_SIZE..target_pos];
            hash = seed_hash_cpu(window.try_into().unwrap(), cpu);
        }
    }
    if pending_insert_len > 0 {
        // flush remaining insert commands
        writer.emit_literals(&target[target_len - pending_insert_len..target_len]);
    }
    if writer.len() > max_output_len {
        cold_path();
        return None;
    }
    Some(())
}

impl DeltaWriter for Vec<u8> {
    #[inline]
    fn emit_literal(&mut self, data: &[u8]) {
        let len = data.len();
        debug_assert!(len > 0);
        debug_assert!(len <= MAX_INSERT_LEN);
        self.push(len as u8);
        self.extend_from_slice(data);
    }
    fn emit_copy(&mut self, offset: u32, length: u32) {
        debug_assert!(length > 0);
        debug_assert!(length <= MAX_COPY_LEN);
        let mut value = [0u8; 8];
        value[0] = COPY_CMD_FLAG; // copy flag
        let mut i = 1;

        // the compiler will unroll these loops and skip the bounds checks :)
        for o in 0..4 {
            if offset & (0xff << (o * 8)) != 0 {
                value[i] = (offset >> (o * 8)) as u8;
                i += 1;
                value[0] |= 1 << o;
            }
        }

        // using 3 bits for the length is only supported in v3 of git's delta format.
        // but git has only been using v2 since 2006. (it can read the newer format, though)
        if length != ZERO_COPY_LEN {
            for l in 0..3 {
                if length & (0xff << (l * 8)) != 0 {
                    value[i] = (length >> (l * 8)) as u8;
                    i += 1;
                    value[0] |= 0x10 << l;
                }
            }
        }

        debug_assert!(i <= 1 + 4 + 3);
        debug_assert!(i > 0);

        self.extend_from_slice(&value[..i]);
    }
    #[inline]
    fn len(&self) -> usize {
        self.len()
    }
    fn emit_header(&mut self, base_len: usize, target_len: usize) {
        varint::encode_varint(base_len as u64, self);
        varint::encode_varint(target_len as u64, self);
    }
}

#[derive(Debug, Default)]
pub(crate) struct LengthWriter(usize);

impl DeltaWriter for LengthWriter {
    fn emit_header(&mut self, base_len: usize, target_len: usize) {
        self.0 += varint::get_varint_len(base_len as u64) as usize;
        self.0 += varint::get_varint_len(target_len as u64) as usize;
    }
    #[inline]
    fn emit_literal(&mut self, data: &[u8]) {
        self.0 += data.len() + 1;
    }
    fn emit_copy(&mut self, offset: u32, length: u32) {
        debug_assert!(length > 0);
        debug_assert!(length <= MAX_COPY_LEN);
        let mut i = 1;

        // the compiler will unroll these loops and skip the bounds checks :)
        for o in 0..4 {
            if offset & (0xff << (o * 8)) != 0 {
                i += 1;
            }
        }

        // using 3 bits for the length is only supported in v3 of git's delta format.
        // but git has only been using v2 since 2006. (it can read the newer format, though)
        if length != ZERO_COPY_LEN {
            for l in 0..3 {
                if length & (0xff << (l * 8)) != 0 {
                    i += 1;
                }
            }
        }
        debug_assert!(i <= 1 + 4 + 3);
        debug_assert!(i > 0);
        self.0 += i;
    }
    #[inline]
    fn len(&self) -> usize {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_emit_copy_instruction() {
        let data: Vec<(u32, u32, &[u8])> = vec![
            (0, ZERO_COPY_LEN, &[0b1000_0000]),
            (
                0x78563412,
                ZERO_COPY_LEN,
                &[0b1000_1111, 0x12, 0x34, 0x56, 0x78],
            ),
            (0x78003400, ZERO_COPY_LEN, &[0b1000_1010, 0x34, 0x78]),
            (0, 0xAB, &[0b1001_0000, 0xAB]),
            (0, 0xabcdef, &[0b1111_0000, 0xef, 0xcd, 0xab]),
            (
                0x78563412,
                0xabcdef,
                &[0b1111_1111, 0x12, 0x34, 0x56, 0x78, 0xef, 0xcd, 0xab],
            ),
            (0, MAX_COPY_LEN, &[0b1111_0000, 0xff, 0xff, 0xff]),
        ];
        for (offset, length, expected) in data {
            let mut out = Vec::new();
            out.emit_copy(offset, length);
            assert_eq!(out, expected);
        }
    }
}
