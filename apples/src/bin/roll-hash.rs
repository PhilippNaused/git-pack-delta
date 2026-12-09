use apple_dust::*;
use apples::*;
use git_pack_delta::hash::{self, RollingHash};

fn main() -> Result<(), std::io::Error> {
    let data = SAMPLE_DATA;
    let data1 = &data[..16];

    let fnv = hash::FNV::from_slice(data1);

    #[inline]
    fn roll_hash<R: RollingHash>(h: &mut R, data: &[u8]) {
        h.roll_once(data[16], data[0]);
    }

    BenchmarkBuilder::default()
        .add_function((fnv, data), |(h, data)| roll_hash(h, data), "FNV")
        .run()
}
