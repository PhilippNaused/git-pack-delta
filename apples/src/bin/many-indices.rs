use apple_dust::*;
use git_pack_delta::{DeltaIndex, RollingHash, hash};

#[global_allocator]
static ALLOCATOR: AllocTracker<std::alloc::System> = AllocTracker::system();

fn main() -> Result<(), std::io::Error> {
    let data = delta_examples::load_data();

    fn do_it<H: RollingHash>(data: &[Vec<u8>]) -> Vec<DeltaIndex<H>> {
        data.iter()
            .map(|d| git_pack_delta::create_delta_index_custom::<H>(d).unwrap())
            .collect()
    }

    BenchmarkBuilder::default()
        .add_function(
            &data,
            |base| do_it::<hash::CyclicPoly32>(base),
            "CyclicPoly32",
        )
        .add_function(&data, |base| do_it::<hash::GitRabin>(base), "GitRabin")
        .run()
}
