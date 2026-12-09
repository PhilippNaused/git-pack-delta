use apple_dust::*;
use apples::*;
use git_pack_delta::hash::{self, RollingHash};

fn main() -> Result<(), std::io::Error> {
    let data = &SAMPLE_DATA[..16];

    BenchmarkBuilder::default()
        .add_function(data, |s| hash::FNV::value_from_slice(s), "FNV")
        .run()
}
