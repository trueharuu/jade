//! Comment text: a length, then base-96 groups of four ASCII characters.

use crate::Error;
use crate::codec::Reader;

/// Printable ASCII, space to `~`, 95 characters. Digit 95 is not used.
const BASE: u32 = 96;

/// Reads a comment: its length in characters, then five digits per group of four characters.
pub(crate) fn read(reader: &mut Reader) -> Result<String, Error> {
    let len = reader.poll(2)? as usize;
    let mut raw = String::with_capacity(len.div_ceil(4) * 4);
    for _ in 0..len.div_ceil(4) {
        let mut group = reader.poll(5)?;
        for _ in 0..4 {
            let digit = group % BASE;
            group /= BASE;
            if digit >= 95 {
                return Err(Error::Unsupported("comment character"));
            }
            raw.push(char::from(32 + digit as u8));
        }
    }
    raw.truncate(len);
    unescape(&raw)
}

/// Undoes JavaScript `escape()`: `%XX` and `%uXXXX`. Only ASCII results are supported.
fn unescape(raw: &str) -> Result<String, Error> {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(at) = rest.find('%') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let (hex_len, prefix) = if rest.as_bytes().get(1) == Some(&b'u') {
            (4, 2)
        } else {
            (2, 1)
        };
        let hex = rest.get(prefix..prefix + hex_len);
        match hex.and_then(|h| u32::from_str_radix(h, 16).ok()) {
            Some(code) if code < 128 => {
                out.push(char::from(u8::try_from(code).expect("code is below 128")));
                rest = &rest[prefix + hex_len..];
            }
            Some(_) => return Err(Error::Unsupported("non-ASCII comment")),
            None => {
                out.push('%');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    Ok(out)
}
