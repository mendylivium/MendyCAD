//! Reading of ZIP archives, as far as 3MF needs it.

const MOST: usize = 1 << 30;

fn u16_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?) as usize)
}

fn u32_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize)
}

/// The files in it whose names end like this.
pub fn files(b: &[u8], end: &str) -> Option<Vec<(String, Vec<u8>)>> {
    // The directory is at the end, before a comment.
    let tail = b.len().saturating_sub(65_557);
    let eocd = (tail..b.len().saturating_sub(21)).rev().find(|i| b[*i..].starts_with(b"PK\x05\x06"))?;
    let (count, mut at) = (u16_at(b, eocd + 10)?, u32_at(b, eocd + 16)?);
    let mut out = vec![];
    for _ in 0..count {
        if !b.get(at..)?.starts_with(b"PK\x01\x02") {
            return None;
        }
        let (method, packed, size) = (u16_at(b, at + 10)?, u32_at(b, at + 20)?, u32_at(b, at + 24)?);
        let (n, extra, comment, local) = (u16_at(b, at + 28)?, u16_at(b, at + 30)?, u16_at(b, at + 32)?, u32_at(b, at + 42)?);
        let name = String::from_utf8_lossy(b.get(at + 46..at + 46 + n)?).into_owned();
        at += 46 + n + extra + comment;
        if !name.to_lowercase().ends_with(end) {
            continue;
        }
        let data = local.checked_add(30)?.checked_add(u16_at(b, local + 26)?)?.checked_add(u16_at(b, local + 28)?)?;
        let raw = b.get(data..data.checked_add(packed)?)?;
        let file = match method {
            0 => raw.to_vec(),
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(raw, size.min(MOST)).ok()?,
            _ => return None,
        };
        out.push((name, file));
    }
    Some(out)
}
