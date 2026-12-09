use apple_dust::*;
use apples::*;
use git_pack_delta::hash;

#[global_allocator]
static ALLOCATOR: AllocTracker<std::alloc::System> = AllocTracker::system();

fn main() -> Result<(), std::io::Error> {
    let data = delta_examples::load_data();

    BenchmarkBuilder::default()
        .add_function(
            &data,
            |base| make_idx::<hash::CyclicPoly32>(base),
            "CyclicPoly32",
        )
        .add_function(&data, |base| make_idx::<hash::GitRabin>(base), "GitRabin")
        .add_function(&data, |base| make_idx::<hash::FNV>(base), "FNV")
        .run()
}
