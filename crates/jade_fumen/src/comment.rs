//! Comment text: a length, then base-96 groups of four ASCII characters.

use crate::Error;
use crate::codec::Reader;
use crate::codec::push;

/// Printable ASCII, space to `~`, 95 characters. Digit 95 is not used.
const BASE: u32 = 96;

/// The longest escaped comment. Its length takes two base-64 digits.
const MAX_LEN: usize = 4095;

/// Appends a comment, escaping `%`. Fails on non-ASCII text or a comment past `MAX_LEN`.
pub(crate) fn write(text: &str, out: &mut String) -> Result<(), Error> {
    let mut raw = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '%' => raw.push_str("%25"),
            ' '..='~' => raw.push(ch),
            _ => return Err(Error::Unsupported("non-ASCII comment")),
        }
    }
    if raw.len() > MAX_LEN {
        return Err(Error::Unsupported("long comment"));
    }
    push(
        out,
        u32::try_from(raw.len()).expect("length is at most MAX_LEN"),
        2,
    );
    for chunk in raw.as_bytes().chunks(4) {
        let mut group = 0;
        let mut scale = 1;
        for &byte in chunk {
            group += u32::from(byte - b' ') * scale;
            scale *= BASE;
        }
        push(out, group, 5);
    }
    Ok(())
}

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
