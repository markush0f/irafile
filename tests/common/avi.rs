fn chunk(tag: &[u8; 4], data: &[u8]) -> Vec<u8> {
    [tag.as_slice(), &(data.len() as u32).to_le_bytes(), data].concat()
}
fn words(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

// Tiny uncompressed 24-bit AVI with 30 independently decodable frames.
pub fn clip() -> Vec<u8> {
    let bytes = 64 * 64 * 3;
    let header = chunk(
        b"avih",
        &words(&[
            100000,
            bytes * 10,
            0,
            16,
            30,
            0,
            1,
            bytes,
            64,
            64,
            0,
            0,
            0,
            0,
        ]),
    );
    let stream = chunk(
        b"strh",
        &[
            b"vidsDIB ".as_slice(),
            &words(&[
                0,
                0,
                0,
                1,
                10,
                0,
                30,
                bytes,
                u32::MAX,
                0,
                0,
                64 | (64 << 16),
            ]),
        ]
        .concat(),
    );
    let format = chunk(
        b"strf",
        &words(&[40, 64, 64, 1 | (24 << 16), 0, bytes, 0, 0, 0, 0]),
    );
    let streams = chunk(b"LIST", &[b"strl".as_slice(), &stream, &format].concat());
    let headers = chunk(b"LIST", &[b"hdrl".as_slice(), &header, &streams].concat());
    let mut frames = b"movi".to_vec();
    let mut index = Vec::new();
    for i in 0..30 {
        index.extend_from_slice(b"00db");
        index.extend(words(&[16, frames.len() as u32, bytes]));
        frames.extend(chunk(b"00db", &[20, 180, i * 6].repeat(64 * 64)));
    }
    chunk(
        b"RIFF",
        &[
            b"AVI ".as_slice(),
            &headers,
            &chunk(b"LIST", &frames),
            &chunk(b"idx1", &index),
        ]
        .concat(),
    )
}
