//! Varint / zigzag helpers and a bounds-checked byte reader.

use crate::error::CodecError;

type Result<T> = std::result::Result<T, CodecError>;

/// Map signed to unsigned so small magnitudes stay small.
pub fn zigzag_encode(value: i64) -> u64 {
    // Bit reinterpretation between i64 and u64 is the point of zigzag.
    ((value << 1) ^ (value >> 63)) as u64
}

#[allow(clippy::cast_possible_wrap)]
pub fn zigzag_decode(value: u64) -> i64 {
    ((value >> 1) as i64) ^ -((value & 1) as i64)
}

/// LEB128, 7 bits per byte, low group first.
pub fn write_varint(out: &mut Vec<u8>, mut value: u64) {
    loop {
        let byte = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

pub fn write_string(out: &mut Vec<u8>, text: &str) {
    write_varint(out, text.len() as u64);
    out.extend_from_slice(text.as_bytes());
}

pub fn write_signed(out: &mut Vec<u8>, value: i64) {
    write_varint(out, zigzag_encode(value));
}

/// Sequential reader over a byte slice; every read is checked.
pub struct ByteReader<'a> {
    bytes: &'a [u8],
}

impl<'a> ByteReader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes }
    }

    pub fn remaining(&self) -> usize {
        self.bytes.len()
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8]> {
        if len > self.bytes.len() {
            return Err(CodecError::Truncated);
        }
        let (head, tail) = self.bytes.split_at(len);
        self.bytes = tail;
        Ok(head)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        self.take(N)?.try_into().map_err(|_| CodecError::Truncated)
    }

    pub fn u8(&mut self) -> Result<u8> {
        Ok(self.array::<1>()?[0])
    }

    pub fn u32_le(&mut self) -> Result<u32> {
        self.array().map(u32::from_le_bytes)
    }

    pub fn u64_le(&mut self) -> Result<u64> {
        self.array().map(u64::from_le_bytes)
    }

    pub fn i32_le(&mut self) -> Result<i32> {
        self.array().map(i32::from_le_bytes)
    }

    pub fn skip(&mut self, len: usize) -> Result<()> {
        self.take(len).map(drop)
    }

    pub fn varint(&mut self) -> Result<u64> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let byte = self.u8()?;
            let bits = u64::from(byte & 0x7f);
            if shift == 63 && bits > 1 {
                return Err(CodecError::VarintOverflow);
            }
            value |= bits << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(CodecError::VarintOverflow)
    }

    pub fn signed(&mut self) -> Result<i64> {
        self.varint().map(zigzag_decode)
    }

    /// A length-prefixed UTF-8 string.
    pub fn string(&mut self) -> Result<String> {
        let len = self.count()?;
        String::from_utf8(self.take(len)?.to_vec()).map_err(|_| CodecError::InvalidText)
    }

    /// An element count; each element takes at least one byte, so larger counts are corrupt.
    pub fn count(&mut self) -> Result<usize> {
        let count = usize::try_from(self.varint()?).map_err(|_| CodecError::Truncated)?;
        if count > self.remaining() {
            return Err(CodecError::Truncated);
        }
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zigzag_maps_small_magnitudes_to_small_values() {
        let pairs = [(0, 0), (-1, 1), (1, 2), (-2, 3), (2, 4)];
        for (signed, unsigned) in pairs {
            assert_eq!(zigzag_encode(signed), unsigned);
            assert_eq!(zigzag_decode(unsigned), signed);
        }
        for v in [i64::MIN, i64::MAX, -123_456_789, 987_654_321] {
            assert_eq!(zigzag_decode(zigzag_encode(v)), v);
        }
    }

    #[test]
    fn varint_round_trip_and_lengths() {
        for (value, len) in [
            (0u64, 1),
            (127, 1),
            (128, 2),
            (16_383, 2),
            (16_384, 3),
            (u64::MAX, 10),
        ] {
            let mut out = Vec::new();
            write_varint(&mut out, value);
            assert_eq!(out.len(), len);
            assert_eq!(ByteReader::new(&out).varint(), Ok(value));
        }
    }

    #[test]
    fn signed_round_trip() {
        let mut out = Vec::new();
        for v in [0, -1, 1, i64::MIN, i64::MAX] {
            write_signed(&mut out, v);
        }
        let mut reader = ByteReader::new(&out);
        for v in [0, -1, 1, i64::MIN, i64::MAX] {
            assert_eq!(reader.signed(), Ok(v));
        }
        assert_eq!(reader.remaining(), 0);
    }

    #[test]
    fn truncated_varint_is_an_error() {
        assert_eq!(
            ByteReader::new(&[0x80]).varint(),
            Err(CodecError::Truncated)
        );
        assert_eq!(ByteReader::new(&[]).varint(), Err(CodecError::Truncated));
    }

    #[test]
    fn overlong_varint_is_an_error() {
        assert_eq!(
            ByteReader::new(&[0xff; 11]).varint(),
            Err(CodecError::VarintOverflow)
        );
        let mut too_big = vec![0xff; 9];
        too_big.push(0x02);
        assert_eq!(
            ByteReader::new(&too_big).varint(),
            Err(CodecError::VarintOverflow)
        );
    }

    #[test]
    fn fixed_width_reads_are_little_endian() {
        let data = [1, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff];
        let mut reader = ByteReader::new(&data);
        assert_eq!(reader.u32_le(), Ok(1));
        assert_eq!(reader.u64_le(), Ok(2));
        assert_eq!(reader.i32_le(), Ok(-1));
        assert_eq!(reader.u8(), Err(CodecError::Truncated));
    }

    #[test]
    fn count_rejects_values_beyond_the_remaining_bytes() {
        assert_eq!(ByteReader::new(&[3, 0, 0, 0]).count(), Ok(3));
        assert_eq!(
            ByteReader::new(&[4, 0, 0, 0]).count(),
            Err(CodecError::Truncated)
        );
    }

    #[test]
    fn skip_is_bounds_checked() {
        let mut reader = ByteReader::new(&[1, 2, 3]);
        assert_eq!(reader.skip(2), Ok(()));
        assert_eq!(reader.skip(2), Err(CodecError::Truncated));
    }
}
