//! https://github.com/git/git/blob/master/builtin/pack-objects.c#L2987

pub fn load_data() -> Vec<Vec<u8>> {
    use std::io::{Cursor, Read};
    use tar::Archive;
    const SAMPLE_DATA: &[u8] = include_bytes!("diff.tar.zst");
    let cursor = Cursor::new(SAMPLE_DATA);
    let decompressed = zstd::decode_all(cursor).unwrap();
    let mut a = Archive::new(Cursor::new(&decompressed));
    let mut files = vec![];
    for entry in a.entries().unwrap() {
        let mut entry = entry.unwrap();
        let mut buf = Vec::with_capacity(entry.header().size().unwrap() as usize);
        entry.read_to_end(&mut buf).unwrap();
        files.push(buf);
    }
    files
}
