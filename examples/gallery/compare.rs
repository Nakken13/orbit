//! Compares two captures, or two folders of captures.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::io::BufReader;
use std::path::Path;

/// Largest difference of a color channel that still counts as the same pixel.
pub const TOLERANCE: u8 = 2;

const GAP: usize = 8;
const MARK: [u8; 4] = [255, 0, 200, 255];
const EMPTY: [u8; 4] = [40, 40, 40, 255];

#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub w: usize,
    pub h: usize,
    pub pixels: Vec<[u8; 4]>,
}

impl Image {
    pub fn new(w: usize, h: usize, color: [u8; 4]) -> Self {
        Self { w, h, pixels: vec![color; w * h] }
    }

    pub fn read(path: &Path) -> Result<Self, String> {
        let fail = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
        let file = std::fs::File::open(path).map_err(|e| fail(&e))?;
        let mut decoder = png::Decoder::new(BufReader::new(file));
        decoder
            .set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
        let mut reader = decoder.read_info().map_err(|e| fail(&e))?;
        let size = reader.output_buffer_size().ok_or_else(|| fail(&"too large"))?;
        let mut bytes = vec![0; size];
        let info = reader.next_frame(&mut bytes).map_err(|e| fail(&e))?;
        if info.color_type != png::ColorType::Rgba {
            return Err(fail(&"only color images can be compared"));
        }
        let pixels = bytes[..info.buffer_size()].as_chunks::<4>().0.to_vec();
        Ok(Self { w: info.width as usize, h: info.height as usize, pixels })
    }

    pub fn write(&self, path: &Path) -> Result<(), String> {
        let fail = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
        let file = std::fs::File::create(path).map_err(|e| fail(&e))?;
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), self.w as u32, self.h as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| fail(&e))?;
        writer.write_image_data(self.pixels.as_flattened()).map_err(|e| fail(&e))?;
        writer.finish().map_err(|e| fail(&e))
    }

    fn at(&self, x: usize, y: usize) -> Option<[u8; 4]> {
        (x < self.w && y < self.h).then(|| self.pixels[y * self.w + x])
    }
}

#[derive(Debug, PartialEq)]
pub struct Difference {
    pub changed: usize,
    pub total: usize,
    /// Largest difference of a color channel, within the tolerance or not.
    pub most: u8,
}

impl Difference {
    pub fn percent(&self) -> f64 {
        self.changed as f64 / self.total.max(1) as f64 * 100.0
    }
}

/// Largest difference of a color channel. A pixel that exists in one image only is a change.
fn apart(a: Option<[u8; 4]>, b: Option<[u8; 4]>) -> u8 {
    let (Some(a), Some(b)) = (a, b) else { return u8::MAX };
    a.iter().zip(b).map(|(a, b)| a.abs_diff(b)).max().unwrap_or(0)
}

pub fn compare(a: &Image, b: &Image, tolerance: u8) -> Difference {
    let (w, h) = (a.w.max(b.w), a.h.max(b.h));
    let mut d = Difference { changed: 0, total: w * h, most: 0 };
    for y in 0..h {
        for x in 0..w {
            let apart = apart(a.at(x, y), b.at(x, y));
            d.changed += usize::from(apart > tolerance);
            d.most = d.most.max(apart);
        }
    }
    d
}

/// Before, after, and the changed pixels marked on a dimmed copy.
fn sheet(a: &Image, b: &Image, tolerance: u8) -> Image {
    let (w, h) = (a.w.max(b.w), a.h.max(b.h));
    let mut sheet = Image::new(w * 3 + GAP * 2, h, EMPTY);
    for y in 0..h {
        for x in 0..w {
            let (before, after) = (a.at(x, y), b.at(x, y));
            let [red, green, blue, _] = after.unwrap_or(EMPTY);
            let same = apart(before, after) <= tolerance;
            let at = y * sheet.w + x;
            sheet.pixels[at] = before.unwrap_or(EMPTY);
            sheet.pixels[at + w + GAP] = after.unwrap_or(EMPTY);
            sheet.pixels[at + 2 * (w + GAP)] = if same { [red / 3, green / 3, blue / 3, 255] } else { MARK };
        }
    }
    sheet
}

/// Compares two files, or every image of two folders. Returns whether they are all equal.
pub fn run(a: &Path, b: &Path, out: &Path, tolerance: u8) -> Result<bool, String> {
    if out.canonicalize().is_ok_and(|o| [a, b].iter().any(|p| p.canonicalize().is_ok_and(|p| p == o))) {
        return Err(format!("{}: the result would replace what is compared", out.display()));
    }
    if !a.is_dir() && !b.is_dir() {
        let (a, b) = (Image::read(a)?, Image::read(b)?);
        let d = compare(&a, &b, tolerance);
        sheet(&a, &b, tolerance).write(out)?;
        println!(
            "{:.4}% changed, {} of {} pixels, largest difference {}",
            d.percent(),
            d.changed,
            d.total,
            d.most
        );
        return Ok(d.changed == 0);
    }
    let (left, right) = (images(a)?, images(b)?);
    let names: BTreeSet<_> = left.union(&right).collect();
    if names.is_empty() {
        return Err("no image to compare".into());
    }
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let (mut different, mut ignored) = (0, 0);
    for name in &names {
        // From an earlier comparison: it would look like a difference of this one.
        let result = out.join(name);
        if result.is_file() {
            std::fs::remove_file(&result).map_err(|e| format!("{}: {e}", result.display()))?;
        }
        let shown = name.to_string_lossy();
        if !left.contains(*name) || !right.contains(*name) {
            println!("{shown}: only in {}", if left.contains(*name) { a } else { b }.display());
            different += 1;
            continue;
        }
        let (before, after) = (Image::read(&a.join(name))?, Image::read(&b.join(name))?);
        let d = compare(&before, &after, tolerance);
        if d.changed > 0 {
            println!("{shown}: {:.4}% changed, {} pixels", d.percent(), d.changed);
            sheet(&before, &after, tolerance).write(&result)?;
            different += 1;
        } else {
            ignored = ignored.max(d.most);
        }
    }
    println!("{} images compared, {different} different", names.len());
    if ignored > 0 {
        println!("largest difference within the tolerance: {ignored}");
    }
    Ok(different == 0)
}

fn images(dir: &Path) -> Result<BTreeSet<OsString>, String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let names = entries.flatten().map(|e| e.file_name());
    Ok(names.filter(|n| Path::new(n).extension().is_some_and(|e| e.eq_ignore_ascii_case("png"))).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DARK: [u8; 4] = [20, 22, 26, 255];

    #[test]
    fn small_differences_are_within_the_tolerance() {
        let a = Image::new(40, 30, DARK);
        let mut b = a.clone();
        b.pixels[7] = [22, 20, 26, 255];
        assert_eq!(compare(&a, &b, 2).changed, 0);
        assert_eq!((compare(&a, &b, 1).changed, compare(&a, &b, 2).most), (1, 2));
    }

    #[test]
    fn a_one_pixel_border_on_one_card_is_reported() {
        let a = Image::new(1366, 768, DARK);
        let mut b = a.clone();
        let (x0, y0, x1, y1) = (300, 200, 420, 280);
        for y in y0..=y1 {
            for x in x0..=x1 {
                if x == x0 || x == x1 || y == y0 || y == y1 {
                    // As faint as the step between the two border colors of a card.
                    b.pixels[y * b.w + x] = [28, 30, 34, 255];
                }
            }
        }
        let d = compare(&a, &b, TOLERANCE);
        assert_eq!(d.changed, 2 * 121 + 2 * 79);
        assert!(d.percent() > 0.0);
        let sheet = sheet(&a, &b, TOLERANCE);
        assert_eq!(sheet.pixels[y0 * sheet.w + 2 * (1366 + GAP) + x0], MARK);
        assert_eq!(sheet.pixels.iter().filter(|p| **p == MARK).count(), d.changed);
    }

    #[test]
    fn another_size_is_a_change() {
        let d = compare(&Image::new(10, 10, DARK), &Image::new(12, 10, DARK), 2);
        assert_eq!((d.changed, d.total), (20, 120));
    }

    #[test]
    fn folders_report_missing_and_changed_images() {
        let base = std::env::temp_dir().join(format!("orbit-compare-{}", orbit::platform::uuid_v4()));
        let (a, b, out) = (base.join("a"), base.join("b"), base.join("out"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let image = Image::new(8, 8, DARK);
        for dir in [&a, &b] {
            image.write(&dir.join("same.png")).unwrap();
        }
        assert_eq!(Image::read(&a.join("same.png")).unwrap(), image);
        assert!(run(&a, &b, &out, 2).unwrap());
        image.write(&a.join("gone.png")).unwrap();
        assert!(!run(&a, &b, &out, 2).unwrap());
        Image::new(8, 8, MARK).write(&b.join("gone.png")).unwrap();
        assert!(!run(&a, &b, &out, 2).unwrap());
        assert!(out.join("gone.png").is_file() && !out.join("same.png").exists());
        // The sheet goes once the images are equal, and the images are never replaced.
        image.write(&b.join("gone.png")).unwrap();
        assert!(run(&a, &b, &out, 2).unwrap());
        assert!(!out.join("gone.png").exists());
        assert!(run(&a, &b, &a, 2).is_err() && run(&a, &b, &out.join("../b"), 2).is_err());
        let file = a.join("same.png");
        assert!(run(&file, &b.join("same.png"), &file, 2).is_err());
        assert_eq!(Image::read(&file).unwrap(), image);
        std::fs::remove_dir_all(&base).unwrap();
    }
}
