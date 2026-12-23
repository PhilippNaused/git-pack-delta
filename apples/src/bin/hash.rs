use apple_dust::*;
use apples::*;
use git_pack_delta::hash;

fn main() -> Result<(), std::io::Error> {
    let data = SAMPLE_DATA;

    BenchmarkBuilder::default()
        .add_function(
            data,
            |s| hash::seed_hash(&s[..16].try_into().unwrap()),
            "seed_hash",
        )
        .add_function(
            (hash::seed_hash(&data[0..16].try_into().unwrap()), data),
            |(h, s)| hash::roll_hash(*h, s[0], s[16]),
            "roll_hash",
        )
        .run()
}
