//! A minimal PNG writer (uncompressed), enough for screenshots without another dependency.

const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
/// Largest payload of one stored deflate block.
const STORED_BLOCK_MAX: usize = 65_535;
const COLOR_TYPE_RGBA: u8 = 6;
const BIT_DEPTH: u8 = 8;

fn crc32(chunks: &[&[u8]]) -> u32 {
    let mut crc = u32::MAX;
    for byte in chunks.iter().flat_map(|c| c.iter()) {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65_521;
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in data {
        a = (a + u32::from(byte)) % MOD;
        b = (b + a) % MOD;
    }
    (b << 16) | a
}

fn push_chunk(out: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    out.extend(kind);
    out.extend(data);
    out.extend(crc32(&[&kind, data]).to_be_bytes());
}

/// A zlib stream that stores `data` without compressing it.
fn zlib_stored(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    let blocks = data.chunks(STORED_BLOCK_MAX);
    let count = blocks.len();
    for (index, block) in blocks.enumerate() {
        out.push(u8::from(index + 1 == count));
        out.extend((block.len() as u16).to_le_bytes());
        out.extend((!(block.len() as u16)).to_le_bytes());
        out.extend(block);
    }
    out.extend(adler32(data).to_be_bytes());
    out
}

/// Encodes tightly packed RGBA rows (top row first) as a PNG file.
///
/// # Panics
/// If `rgba` is not `width * height * 4` bytes.
#[must_use]
pub fn encode_rgba(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let row = width as usize * 4;
    assert_eq!(
        rgba.len(),
        row * height as usize,
        "pixel data does not match the size"
    );
    // Every scanline starts with its filter type; 0 is "none".
    let mut raw = Vec::with_capacity((row + 1) * height as usize);
    for line in rgba.chunks(row) {
        raw.push(0);
        raw.extend_from_slice(line);
    }

    let mut header = Vec::new();
    header.extend(width.to_be_bytes());
    header.extend(height.to_be_bytes());
    header.extend([BIT_DEPTH, COLOR_TYPE_RGBA, 0, 0, 0]);

    let mut out = SIGNATURE.to_vec();
    push_chunk(&mut out, *b"IHDR", &header);
    push_chunk(&mut out, *b"IDAT", &zlib_stored(&raw));
    push_chunk(&mut out, *b"IEND", &[]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_and_adler_match_their_reference_values() {
        assert_eq!(crc32(&[b"123456789"]), 0xCBF4_3926);
        assert_eq!(crc32(&[b"1234", b"56789"]), 0xCBF4_3926);
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
    }

    #[test]
    fn a_tiny_picture_has_the_expected_structure() {
        let png = encode_rgba(2, 1, &[255, 0, 0, 255, 0, 255, 0, 255]);
        assert_eq!(&png[..8], &SIGNATURE);
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(&png[16..24], &[0, 0, 0, 2, 0, 0, 0, 1]);
        assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");
        // zlib header, one final stored block of 1 + 8 bytes
        let idat = png.windows(4).position(|w| w == b"IDAT").unwrap() + 4;
        assert_eq!(&png[idat..idat + 2], &[0x78, 0x01]);
        assert_eq!(png[idat + 2], 1, "final block");
        assert_eq!(&png[idat + 3..idat + 7], &[9, 0, !9, 0xFF]);
    }

    #[test]
    fn large_pictures_are_split_into_stored_blocks() {
        let stream = zlib_stored(&vec![7; STORED_BLOCK_MAX * 2 + 1]);
        assert_eq!(stream[2], 0, "first block is not final");
        let blocks = 3;
        assert_eq!(stream.len(), 2 + blocks * 5 + STORED_BLOCK_MAX * 2 + 1 + 4);
    }

    #[test]
    #[should_panic(expected = "does not match")]
    fn wrong_pixel_data_is_rejected() {
        let _ = encode_rgba(2, 2, &[0; 4]);
    }
}
