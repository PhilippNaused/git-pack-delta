use apple_dust::*;
use apples::*;

#[global_allocator]
static ALLOCATOR: AllocTracker<std::alloc::System> = AllocTracker::system();

fn main() -> Result<(), std::io::Error> {
    let data = delta_examples::load_data();

    BenchmarkBuilder::default()
        .add_function(&data, |base| make_idx(base), "make_idx")
        .run()
}
