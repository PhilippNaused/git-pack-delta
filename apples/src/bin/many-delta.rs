use apple_dust::*;
use apples::*;
use git_pack_delta::{DeltaIndex, RollingHash, hash};

#[global_allocator]
static ALLOCATOR: AllocTracker<std::alloc::System> = AllocTracker::system();

fn main() -> Result<(), std::io::Error> {
    let data = delta_examples::load_data();

    let indices = make_idx::<hash::CyclicPoly32>(&data);
    let indices2 = make_idx::<hash::GitRabin>(&data);
    let indices3 = make_idx::<hash::FNV>(&data);

    fn make_delta<H: RollingHash>(
        data: &[Vec<u8>],
        indices: &[DeltaIndex<H>],
    ) -> Vec<Option<Vec<u8>>> {
        assert_eq!(data.len(), indices.len());
        (0..data.len())
            .map(|i| {
                let base = &data[i];
                let index = &indices[i];
                let target = &data[(i + 1) % data.len()];
                git_pack_delta::write_delta_to_vec(base, index, target, usize::MAX)
            })
            .collect()
    }

    BenchmarkBuilder::default()
        .add_function(
            (&data, &indices),
            |(data, indices)| make_delta::<hash::CyclicPoly32>(data, indices),
            "CyclicPoly32",
        )
        .add_function(
            (&data, &indices2),
            |(data, indices)| make_delta::<hash::GitRabin>(data, indices),
            "GitRabin",
        )
        .add_function(
            (&data, &indices3),
            |(data, indices)| make_delta::<hash::FNV>(data, indices),
            "FNV",
        )
        .run()
}
