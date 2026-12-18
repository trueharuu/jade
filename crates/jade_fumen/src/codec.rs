//! Base-64 digits of the v115 format, and little-endian values made of them.

use crate::Error;

const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Digit value of each byte, or 64 when the byte is not a digit.
const VALUE: [u8; 256] = {
    let mut table = [64u8; 256];
    let mut i = 0;
    while i < 64 {
        // `i` is below 64, so the cast cannot truncate. `TryFrom` is not const.
        #[allow(clippy::cast_possible_truncation)]
        {
            table[DIGITS[i] as usize] = i as u8;
        }
        i += 1;
    }
    table
};

/// Reads digits from a string. Skips `?`, white space and any byte the format never uses.
pub(crate) struct Reader<'a> {
    digits: std::slice::Iter<'a, u8>,
    pos: usize,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(data: &'a str) -> Self {
        Self {
            digits: data.as_bytes().iter(),
            pos: 0,
        }
    }

    /// Reads `count` digits as one little-endian value.
    pub(crate) fn poll(&mut self, count: usize) -> Result<u32, Error> {
        let mut value = 0u32;
        for shift in 0..count {
            let byte = *self.digits.next().ok_or(Error::Truncated)?;
            self.pos += 1;
            let digit = VALUE[usize::from(byte)];
            if digit == 64 {
                return Err(Error::Character {
                    at: self.pos - 1,
                    found: char::from(byte),
                });
            }
            value += u32::from(digit) << (6 * shift);
        }
        Ok(value)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.digits.len() == 0
    }
}

/// Appends `count` digits of `value`, least significant first.
pub(crate) fn push(out: &mut String, mut value: u32, count: usize) {
    for _ in 0..count {
        out.push(char::from(DIGITS[(value & 63) as usize]));
        value >>= 6;
    }
}
