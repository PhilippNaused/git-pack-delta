//! <https://github.com/git/git/blob/master/diff-delta.c>

use crate::CpuFlags;
use crate::hash::HASH_WINDOW_SIZE;
use crate::hash::INVALID_HASH;
use crate::hash::seed_hash_cpu;
use crate::hint::*;

/// maximum hash entry list for the same hash bucket
const HASH_LIMIT: usize = 32;

/// Entry in the rabin hash table
#[derive(Debug)]
pub(crate) struct IndexEntry {
    /// offset into the buffer
    pub(crate) offset: u32,
    /// rabin fingerprint of the values starting at `offset`
    pub(crate) hash: u32,
}

impl Copy for IndexEntry {}

impl Clone for IndexEntry {
    fn clone(&self) -> Self {
        *self
    }
}

#[derive(Debug)]
pub struct DeltaIndex {
    entries: Vec<IndexEntry>,
    fan_out: Vec<u32>,
    hash_mask: u32,
}

impl DeltaIndex {
    /// Iterates over all offsets in the index that matches a given hash value.
    pub(crate) fn iter_offsets(&self, hash: u32) -> impl Iterator<Item = u32> {
        let h_idx = (hash & self.hash_mask) as usize;
        debug_assert!(h_idx + 1 < self.fan_out.len());
        let lo = self.fan_out[h_idx] as usize;
        let hi = self.fan_out[h_idx + 1] as usize;
        debug_assert!(lo <= hi);
        debug_assert!(hi <= self.entries.len());
        debug_assert!(
            self.entries[lo..hi]
                .iter()
                .all(|e| (e.hash & self.hash_mask) == h_idx as u32)
        );
        self.entries[lo..hi]
            .iter()
            .filter(move |i| unlikely(i.hash == hash))
            .map(|i| i.offset)
    }

    /// Returns the memory size of the index in bytes.
    /// Only counts heap allocations, not the size of the struct itself.
    pub const fn mem_size(&self) -> usize {
        size_of::<IndexEntry>() * self.entries.capacity()
            + size_of::<u32>() * self.fan_out.capacity()
    }
}

#[derive(Debug)]
struct IndexBuilder {
    n_buckets: usize,
    total: usize,
    /// lists of hashes
    list: Vec<u32>,
    /// count for each hash bucket
    counts: Vec<u32>,
}

impl IndexBuilder {
    fn new(size: usize, n_buckets: usize) -> Self {
        debug_assert!(n_buckets.is_power_of_two());
        Self {
            n_buckets,
            total: 0,
            list: Vec::with_capacity(size),
            counts: vec![0; n_buckets + 1],
        }
    }

    fn push(&mut self, hash: u32) {
        let bucket = (hash & (self.n_buckets - 1) as u32) as usize;
        debug_assert!(!self.list.spare_capacity_mut().is_empty());
        self.list.push(hash);
        if likely(hash != INVALID_HASH) {
            self.total += 1;
            self.counts[bucket + 1] += 1;
        }
    }

    /// Limit the number of entries in the same hash bucket to [`HASH_LIMIT`].
    /// This guards us against pathological data sets causing really bad hash distribution with most entries in the same hash
    /// bucket that would bring us to `O(m*n)` computing costs (`m` and `n` corresponding to reference and target buffer sizes).
    /// Make sure none of the hash buckets has more entries than we're willing to test.
    /// Otherwise we cull the entry list uniformly to still preserve a good repartition across the reference buffer.
    fn cull(&mut self) {
        for b in 0..self.n_buckets {
            if self.counts[b + 1] > HASH_LIMIT as u32 {
                cold_path();
                self.cull_bucket(b);
            }
        }
    }

    #[inline(never)]
    fn cull_bucket(&mut self, b: usize) {
        let count = self.counts[b + 1];
        debug_assert!(count > HASH_LIMIT as u32);
        let mask = (self.n_buckets - 1) as u32;
        let mut acc: i32 = 0;
        let mut removed = 0; // only used for assertions
        for i in 0..self.list.len() {
            let entry = &mut self.list[i];
            if *entry == INVALID_HASH {
                continue;
            }
            let entry_bucket = (*entry & mask) as usize;
            if entry_bucket != b {
                continue;
            }
            acc += count as i32 - HASH_LIMIT as i32;
            if acc > HASH_LIMIT as i32 {
                *entry = INVALID_HASH;
                removed += 1;
                self.total -= 1;
                acc -= count as i32;
            }
        }
        debug_assert_eq!(acc, 0);
        debug_assert_eq!(count - removed, HASH_LIMIT as u32);
        self.counts[b + 1] = HASH_LIMIT as u32;
    }

    fn build(mut self) -> DeltaIndex {
        let _m = *self.counts.iter().max().unwrap();
        // dbg!(_m);
        self.cull();

        let n_buckets = self.n_buckets;
        debug_assert_eq!(self.n_buckets + 1, self.counts.len());

        // convert counts to fan-out table
        let mut fan_out = self.counts;
        for i in 0..n_buckets {
            fan_out[i + 1] += fan_out[i];
        }

        let mut entries = vec![IndexEntry { hash: 0, offset: 0 }; self.total];
        let mut counters = fan_out.clone();
        for (p, entry) in self.list.into_iter().enumerate() {
            if entry == INVALID_HASH {
                cold_path();
                continue;
            }
            let bucket = (entry & (n_buckets as u32 - 1)) as usize;
            let pos = counters[bucket];
            debug_assert_eq!(entries[pos as usize].hash, 0);
            debug_assert!((pos as usize) < entries.len());
            entries[pos as usize] = IndexEntry {
                offset: ((HASH_WINDOW_SIZE * (p + 1)) as u32),
                hash: entry,
            };
            counters[bucket] += 1;
        }

        DeltaIndex {
            entries,
            fan_out,
            hash_mask: (n_buckets - 1) as u32,
        }
    }
}

/// Creates a delta hash index from a base buffer.
///
/// Returns [`None`] if `base` is too small (`base.len()` < [`HASH_WINDOW_SIZE`]).
pub fn create_delta_index_custom(base: &[u8]) -> Option<DeltaIndex> {
    let base_len = base.len();
    if base_len == 0 {
        cold_path();
        return None;
    }
    // The delta format can't encode offsets into base buffer with more than 32 bits.
    const MAX_SIZE: usize = u32::MAX as usize;
    #[allow(clippy::unnecessary_min_or_max)] // for 32-bit builds
    let upper_bound = base_len.min(MAX_SIZE);
    let entries_count = ((upper_bound - 1) / HASH_WINDOW_SIZE) as u32;
    if entries_count == 0 {
        cold_path();
        return None;
    }
    let n_buckets = get_bucket_count(entries_count) as usize;
    debug_assert!(n_buckets.is_power_of_two());

    // linked lists of entries
    let mut builder = IndexBuilder::new(entries_count as usize, n_buckets);

    let mut prev_hash = INVALID_HASH;

    let cpu = CpuFlags::default();

    // iterate over the source buffer and fill the hash table with fingerprints
    for chunk in base[1..upper_bound].as_chunks::<HASH_WINDOW_SIZE>().0 {
        let hash = seed_hash_cpu(chunk, cpu);
        debug_assert_ne!(hash, INVALID_HASH);
        if hash != prev_hash {
            prev_hash = hash;
            builder.push(hash);
        } else {
            cold_path();
            builder.push(INVALID_HASH);
        }
    }

    Some(builder.build())
}

/// Returns the smallest power of two that is `>= max(entries_count / 4, 16)`
pub(crate) fn get_bucket_count(entries_count: u32) -> u32 {
    // git uses a for loop for this.
    (entries_count / 4).max(16).next_power_of_two()
}

#[cfg(test)]
mod tests {
    use super::*;
    const SAMPLE_DATA: &[u8] = include_bytes!("../tests/data/diff-delta.c");

    #[test]
    fn index_builder_packs_entries_by_bucket() {
        let mut builder = IndexBuilder::new(4, 4);
        builder.push(1);
        builder.push(3);
        builder.push(2);
        builder.push(0);

        let index = builder.build();

        assert_eq!(index.fan_out, [0, 1, 2, 3, 4]);
        assert_eq!(
            index
                .entries
                .iter()
                .map(|entry| (entry.offset, entry.hash))
                .collect::<Vec<_>>(),
            [(64, 0), (16, 1), (48, 2), (32, 3)]
        );
    }

    #[test]
    fn index_builder_culls_overfull_bucket_evenly() {
        let mut builder = IndexBuilder::new(HASH_LIMIT * 2, 16);
        for _ in 0..(HASH_LIMIT * 2) {
            builder.push(1);
        }

        let index = builder.build();

        let expected = (0..HASH_LIMIT)
            .map(|i| (((2 * i) + 1) * HASH_WINDOW_SIZE) as u32)
            .collect::<Vec<_>>();
        assert_eq!(index.iter_offsets(1).collect::<Vec<_>>(), expected);
    }

    #[test]
    fn index_builder_culls_bucket_one_entry_over_limit() {
        let mut builder = IndexBuilder::new(HASH_LIMIT + 1, 16);
        for _ in 0..=HASH_LIMIT as u32 {
            builder.push(1);
        }

        let index = builder.build();

        assert_eq!(index.iter_offsets(1).count(), HASH_LIMIT);
    }

    #[test]
    fn cull_invalid_hashes() {
        let mut builder = IndexBuilder::new(HASH_LIMIT + 2, 16);
        for _ in 0..HASH_LIMIT + 1 {
            builder.push(15); // same low bits as INVALID_HASH => same bucket
        }
        builder.push(INVALID_HASH);

        let index = builder.build();

        assert_eq!(index.iter_offsets(15).count(), HASH_LIMIT);
    }

    #[test]
    fn delta_index_iter_offsets_filters_hashes_in_same_bucket() {
        let mut builder = IndexBuilder::new(3, 4);
        builder.push(1);
        builder.push(5);
        builder.push(1);

        let index = builder.build();

        assert_eq!(index.iter_offsets(1).collect::<Vec<_>>(), [16, 48]);
        assert_eq!(index.iter_offsets(5).collect::<Vec<_>>(), [32]);
        assert_eq!(index.iter_offsets(9).collect::<Vec<_>>(), []);
    }

    #[test]
    fn new_delta_index() {
        let base = SAMPLE_DATA;
        let index = create_delta_index_custom(base).unwrap();
        assert!((index.hash_mask + 1).is_power_of_two());
        assert_eq!(index.fan_out.len() - 1, (index.hash_mask + 1) as usize);

        // check that entries are sorted by offset
        for h_idx in 0..(index.fan_out.len() - 1) {
            let lo = index.fan_out[h_idx] as usize;
            let hi = index.fan_out[h_idx + 1] as usize;
            let entries = &index.entries[lo..hi];
            assert!(entries.is_sorted_by_key(|i| i.offset))
        }

        // check that entires are sorted by masked hash
        assert!(index.entries.is_sorted_by_key(|i| i.hash & index.hash_mask));
    }

    #[test]
    fn index_for_bad_data() {
        let text = b"0123456789abcdef_123456789abcdef";
        assert!(text.len().is_multiple_of(HASH_WINDOW_SIZE));
        let hash = seed_hash_cpu(
            &text[1..=HASH_WINDOW_SIZE].try_into().unwrap(),
            CpuFlags::default(),
        );
        let data = text.repeat(100);
        let index = create_delta_index_custom(&data).unwrap();
        let c = index.iter_offsets(hash).count();
        assert_eq!(c, HASH_LIMIT);
    }
}
