// use apples::*;
use apple_dust::*;
use git_pack_delta::DeltaIndex;

#[global_allocator]
static ALLOCATOR: AllocTracker<std::alloc::System> = AllocTracker::system();

fn make_index(data: &[Vec<u8>]) -> Vec<DeltaIndex> {
    data.iter()
        .map(|d| git_pack_delta::create_delta_index(d).unwrap())
        .collect()
}

fn make_delta(data: &[Vec<u8>], indices: &[DeltaIndex]) -> Vec<Option<Vec<u8>>> {
    assert_eq!(data.len(), indices.len());
    (0..data.len())
        .flat_map(|i| {
            let base = &data[i];
            let index = &indices[i];
            (1..=10)
                .map(|o| {
                    if i + o >= data.len() {
                        return None;
                    }
                    let target = &data[i + o];
                    git_pack_delta::write_delta_to_vec(base, index, target, target.len() - 1)
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

fn make_len(data: &[Vec<u8>], indices: &[DeltaIndex]) -> Vec<Option<usize>> {
    assert_eq!(data.len(), indices.len());
    (0..data.len())
        .flat_map(|i| {
            let base = &data[i];
            let index = &indices[i];
            (1..=10)
                .map(|o| {
                    if i + o >= data.len() {
                        return None;
                    }
                    let target = &data[i + o];
                    git_pack_delta::get_delta_len(base, index, target, target.len() - 1)
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

fn main() -> Result<(), std::io::Error> {
    let mut data = delta_examples::load_data();
    data.reverse();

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "too slow"]
    fn test_make_index_and_delta() {
        let data = delta_examples::load_data();
        let indices = make_index(&data);
        let deltas = make_delta(&data, &indices);
        let lens = make_len(&data, &indices);
        assert_eq!(deltas.len(), lens.len());
    }
}
