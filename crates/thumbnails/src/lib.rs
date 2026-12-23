//! Pictures of Mendy CAD files in Windows Explorer.
//!
//! A saved file carries a small PNG of itself, as base64 on its second line
//! (`preview.rs` of the program). This library gives it to Explorer, which
//! loads it by what the installer writes into the registry
//! (packaging/windows/mendy-cad.nsi). It knows nothing of the model, so it is
//! small and quick, and a file it cannot read only keeps its icon.

/// What the second line begins with.
const HEAD: &[u8] = b"  \"preview\": \"";
/// No picture is nearly as large.
pub const MOST: usize = 4 << 20;

/// A picture: four bytes for each pixel (blue, green, red, 255), from the top.
#[derive(Debug, PartialEq)]
pub struct Picture {
    pub w: usize,
    pub h: usize,
    pub bgra: Vec<u8>,
}

/// The second line of a file, read a piece at a time (`read` gives how much
/// it read, 0 at the end): the model after it is not needed.
pub fn second_line(mut read: impl FnMut(&mut [u8]) -> Option<usize>) -> Option<Vec<u8>> {
    let (mut all, mut piece) = (vec![], [0u8; 16 << 10]);
    let mut from = None;
    loop {
        let n = read(&mut piece)?.min(piece.len());
        let seen = all.len();
        all.extend_from_slice(&piece[..n]);
        let mut at = seen;
        while let Some(i) = all[at..].iter().position(|b| *b == b'\n') {
            at += i + 1;
            match from {
                None => from = Some(at),
                Some(a) => return Some(all[a..at - 1].to_vec()),
            }
        }
        // (A file without a second line that is a picture is not read on.)
        let head = from.map(|a| &all[a..]).unwrap_or_default();
        let no = from.is_some() && head.len() >= HEAD.len() && !head.starts_with(HEAD);
        if n == 0 || no || all.len() > MOST || (from.is_none() && all.len() > 64) {
            return None;
        }
    }
}

/// The picture on that line.
pub fn picture(line: &[u8]) -> Option<Picture> {
    let text = line.strip_prefix(HEAD)?;
    let png = base64(&text[..text.iter().position(|b| *b == b'"')?])?;
    let mut d = png::Decoder::new(std::io::Cursor::new(png));
    d.set_transformations(png::Transformations::normalize_to_color8());
    let mut r = d.read_info().ok()?;
    let mut px = vec![0; r.output_buffer_size().filter(|n| *n <= MOST * 4)?];
    let i = r.next_frame(&mut px).ok()?;
    let (w, h, n) = (i.width as usize, i.height as usize, i.color_type.samples());
    let bgra = px[..w * h * n].chunks_exact(n).flat_map(|p| match n {
        1 | 2 => [p[0], p[0], p[0], 255],
        _ => [p[2], p[1], p[0], 255],
    });
    Some(Picture { w, h, bgra: bgra.collect() }).filter(|p| w > 0 && h > 0 && p.bgra.len() == w * h * 4)
}

fn base64(text: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut n) = (0u32, 0);
    for b in text.iter().take_while(|b| **b != b'=') {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | v as u32;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    Some(out)
}

impl Picture {
    /// No wider or higher than `most`: each pixel the mean of those it stands
    /// for. (Explorer makes a smaller one larger itself.)
    pub fn within(self, most: usize) -> Picture {
        let large = self.w.max(self.h);
        if most == 0 || large <= most {
            return self;
        }
        let to = |n: usize| (n * most / large).max(1);
        let (w, h) = (to(self.w), to(self.h));
        let mut bgra = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            let ys = y * self.h / h..((y + 1) * self.h).div_ceil(h);
            for x in 0..w {
                let xs = x * self.w / w..((x + 1) * self.w).div_ceil(w);
                let mut sum = [0usize; 4];
                for i in ys.clone().flat_map(|y| xs.clone().map(move |x| (y * self.w + x) * 4)) {
                    sum.iter_mut().zip(&self.bgra[i..i + 4]).for_each(|(s, v)| *s += *v as usize);
                }
                bgra.extend(sum.map(|s| (s / (ys.len() * xs.len())) as u8));
            }
        }
        Picture { w, h, bgra }
    }
}

#[cfg(windows)]
mod shell;

#[cfg(test)]
mod tests {
    use super::*;

    /// Red on the left, blue on the right.
    fn png() -> Vec<u8> {
        let mut out = vec![];
        let mut e = png::Encoder::new(&mut out, 8, 4);
        e.set_color(png::ColorType::Rgb);
        let px: Vec<u8> = (0..32).flat_map(|i| if i % 8 < 4 { [255, 0, 0] } else { [0, 0, 255] }).collect();
        e.write_header().unwrap().write_image_data(&px).unwrap();
        out
    }

    fn encoded(b: &[u8]) -> String {
        const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        b.chunks(3)
            .flat_map(|c| {
                let n = c.iter().enumerate().fold(0u32, |n, (i, b)| n | (*b as u32) << (16 - 8 * i));
                (0..4).map(move |k| if k <= c.len() { ABC[(n >> (18 - 6 * k)) as usize & 63] as char } else { '=' })
            })
            .collect()
    }

    fn line(file: &str, step: usize) -> Option<Vec<u8>> {
        let mut rest = file.as_bytes();
        second_line(|b| {
            let n = rest.len().min(step).min(b.len());
            b[..n].copy_from_slice(&rest[..n]);
            rest = &rest[n..];
            Some(n)
        })
    }

    #[test]
    fn the_picture_of_a_file() {
        let file = format!("{{\n  \"preview\": \"{}\",\n  \"name\": \"Box\"\n}}", encoded(&png()));
        for step in [1, 7, 100_000] {
            let p = picture(&line(&file, step).unwrap()).unwrap();
            assert_eq!((p.w, p.h, &p.bgra[..4], &p.bgra[28..32]), (8, 4, &[0, 0, 255, 255][..], &[255, 0, 0, 255][..]));
            let p = p.within(2);
            assert_eq!(p, Picture { w: 2, h: 1, bgra: vec![0, 0, 255, 255, 255, 0, 0, 255] });
        }
    }

    #[test]
    fn files_without_one() {
        for f in ["", "{", "{\n", "{\n  \"name\": \"Box\",\n  \"x\": 1\n}", "a\nb\nc"] {
            assert!(line(f, 5).and_then(|l| picture(&l)).is_none(), "{f}");
        }
        // A long line that is none, and one that is damaged.
        let long = format!("{{\n  \"name\": \"{}\"", "x".repeat(MOST * 2));
        assert_eq!(line(&long, 100_000), None);
        assert_eq!(picture(b"  \"preview\": \"iVBORw0KGgo=\","), None);
        assert_eq!(picture(b"  \"preview\": \"!!\","), None);
        assert_eq!(picture(b"  \"preview\": \"AAAA"), None);
    }
}
