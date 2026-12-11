// use apples::*;
use apple_dust::*;
use git_pack_delta::DeltaIndex;

#[global_allocator]
static ALLOCATOR: AllocTracker<std::alloc::System> = AllocTracker::system();

fn main() -> Result<(), std::io::Error> {
    let mut data = delta_examples::load_data();
    data.reverse();

    fn make_index(data: &[Vec<u8>]) -> Vec<DeltaIndex> {
        data.iter()
            .map(|d| git_pack_delta::create_delta_index(d).unwrap())
            .collect()
    }

    fn make_delta(data: &[Vec<u8>], indices: &[DeltaIndex]) -> Vec<Option<Vec<u8>>> {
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

    fn make_len(data: &[Vec<u8>], indices: &[DeltaIndex]) -> Vec<Option<usize>> {
        assert_eq!(data.len(), indices.len());
        (0..data.len())
            .map(|i| {
                let base = &data[i];
                let index = &indices[i];
                let target = &data[(i + 1) % data.len()];
                git_pack_delta::get_delta_len(base, index, target, usize::MAX)
            })
            .collect()
    }

    let indices = make_index(&data);

    BenchmarkBuilder::default()
        .add_function(&data, |base| make_index(base), "create_delta_index")
        .add_function(
            (&data, &indices),
            |(data, indices)| make_delta(data, indices),
            "write_delta_to_vec",
        )
        .add_function(
            (&data, &indices),
            |(data, indices)| make_len(data, indices),
            "get_delta_len",
        )
        .run()
}
