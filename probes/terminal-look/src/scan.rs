//! Reads a screenshot of the terminal: which exact colours it shows, and
//! how the block glyphs of the glyph sheet came out in pixels.

use crate::steps::{EIGHTHS, FRAME, SOLID};
use crate::util::{hex, parse_hex, Args};
use serde_json::{json, Value};
use std::collections::HashMap;

pub struct Image {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<[u8; 3]>,
}

impl Image {
    pub fn load(path: &str) -> Image {
        let file = std::io::BufReader::new(std::fs::File::open(path).expect("open png"));
        let mut decoder = png::Decoder::new(file);
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder.read_info().expect("png header");
        let mut buf = vec![0; reader.output_buffer_size().expect("png size")];
        let info = reader.next_frame(&mut buf).expect("png frame");
        let step = info.color_type.samples();
        let pixels = buf[..info.buffer_size()]
            .chunks(step)
            .map(|p| {
                if step >= 3 {
                    [p[0], p[1], p[2]]
                } else {
                    [p[0]; 3]
                }
            })
            .collect();
        Image {
            width: info.width as usize,
            height: info.height as usize,
            pixels,
        }
    }

    fn at(&self, x: usize, y: usize) -> [u8; 3] {
        self.pixels[y * self.width + x]
    }
}

/// Where one exact colour is: its pixel count and bounding box.
#[derive(Debug, PartialEq, Clone, Copy)]
pub struct Found {
    pub count: usize,
    pub x0: usize,
    pub y0: usize,
    pub x1: usize,
    pub y1: usize,
}

impl Found {
    fn width(&self) -> usize {
        self.x1 - self.x0 + 1
    }
    fn height(&self) -> usize {
        self.y1 - self.y0 + 1
    }
    fn json(&self) -> Value {
        json!({"count": self.count, "bbox": [self.x0, self.y0, self.x1, self.y1]})
    }
}

pub fn find(img: &Image, rgb: [u8; 3]) -> Option<Found> {
    let mut f: Option<Found> = None;
    for y in 0..img.height {
        for x in 0..img.width {
            if img.at(x, y) == rgb {
                let g = f.get_or_insert(Found {
                    count: 0,
                    x0: x,
                    y0: y,
                    x1: x,
                    y1: y,
                });
                g.count += 1;
                g.x0 = g.x0.min(x);
                g.x1 = g.x1.max(x);
                g.y1 = y;
            }
        }
    }
    f
}

pub fn find_cmd(a: &Args) {
    let img = Image::load(&a.get("png").expect("--png"));
    let rgb = parse_hex(&a.get("rgb").expect("--rgb")).expect("--rgb rrggbb");
    println!(
        "{}",
        find(&img, rgb).map(|f| f.json()).unwrap_or(Value::Null)
    );
}

pub fn run(a: &Args) {
    let img = Image::load(&a.get("png").expect("--png"));
    let expect: Value =
        serde_json::from_str(&std::fs::read_to_string(a.get("expect").expect("--expect")).unwrap())
            .unwrap();
    let mut out = if expect.get("colours").is_some() {
        colours(&img, &expect)
    } else {
        glyphs(&img)
    };
    out["tag"] = json!(a.get("tag"));
    out["png"] = json!(a.get("png"));
    out["size"] = json!([img.width, img.height]);
    println!("{out}");
}

/// For each expected colour, whether the screenshot holds it exactly, and
/// if not, the commonest colour within 48 of it per channel: what the host
/// drew instead, as when it rounds 24-bit colour to its 256.
pub fn colours(img: &Image, expect: &Value) -> Value {
    let mut counts: HashMap<[u8; 3], usize> = HashMap::new();
    for p in &img.pixels {
        *counts.entry(*p).or_default() += 1;
    }
    let rows: Vec<Value> = expect["colours"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            let rgb = parse_hex(c["rgb"].as_str().unwrap()).unwrap();
            let near = counts
                .iter()
                .filter(|(k, _)| **k != rgb && k.iter().zip(rgb).all(|(a, b)| a.abs_diff(b) <= 48))
                .max_by_key(|(k, n)| (**n, **k))
                .map(|(k, n)| json!({"rgb": hex(*k), "count": n}));
            json!({"name": c["name"], "rgb": c["rgb"], "exact": find(img, rgb).map(|f| f.json()), "nearest_other": near})
        })
        .collect();
    json!({"scan": "colours", "colours": rows})
}

/// The glyph sheet in pixels. The solid rectangle (6 by 3 cells) gives the
/// cell size; the frame and the eighths are measured against it.
pub fn glyphs(img: &Image) -> Value {
    let Some(solid) = find(img, SOLID) else {
        return json!({"scan": "glyphs", "error": "solid rectangle colour not found: no 24-bit colour, or the sheet was not drawn"});
    };
    let (cw, ch) = (solid.width() as f64 / 6.0, solid.height() as f64 / 3.0);
    let cells = |px: f64| (px / ch * 100.0).round() / 100.0;
    let mut out = json!({
        "scan": "glyphs", "cell_px": [cw, ch],
        "solid": {"found": solid.json(), "holes": solid.width() * solid.height() - solid.count},
    });
    if let Some(f) = find(img, FRAME) {
        let side = |x: usize| (f.y0..=f.y1).filter(|y| img.at(x, *y) != FRAME).count();
        let mid = (f.x0 + f.x1) / 2;
        let band = |ys: Box<dyn Iterator<Item = usize>>| {
            ys.take_while(|y| img.at(mid, *y) == FRAME).count()
        };
        let (half_w, inner) = ((cw / 2.0) as usize, f.y0 + (ch * 2.0) as usize);
        out["frame"] = json!({
            "found": f.json(),
            "width_cells": (f.width() as f64 / cw * 100.0).round() / 100.0,
            "height_cells": cells(f.height() as f64),
            "top_from_solid_top_cells": cells(f.y0 as f64 - solid.y0 as f64),
            "left_side_gaps_px": side(f.x0 + half_w),
            "right_side_gaps_px": side(f.x1 - half_w),
            "top_band_cells": cells(band(Box::new(f.y0..=f.y1)) as f64),
            "bottom_band_cells": cells(band(Box::new((f.y0..=f.y1).rev())) as f64),
            "inside_is_background": img.at(mid, inner) != FRAME,
        });
    } else {
        out["frame"] = json!({"error": "frame colour not found"});
    }
    out["eighths"] = eighths(img, solid.y0, ch);
    out
}

/// Each run of columns holding the eighths' colour is one glyph: its
/// height in eighths of a cell, and where its bottom sits.
fn eighths(img: &Image, top: usize, ch: f64) -> Value {
    let column_has = |x: usize| (0..img.height).any(|y| img.at(x, y) == EIGHTHS);
    let mut runs = Vec::new();
    let mut x = 0;
    while x < img.width {
        if column_has(x) {
            let start = x;
            while x < img.width && column_has(x) {
                x += 1;
            }
            let ys: Vec<usize> = (0..img.height)
                .filter(|y| (start..x).any(|xx| img.at(xx, *y) == EIGHTHS))
                .collect();
            let (y0, y1) = (ys[0], *ys.last().unwrap());
            runs.push(json!({
                "x": [start, x - 1],
                "height_eighths": ((y1 - y0 + 1) as f64 / ch * 8.0 * 100.0).round() / 100.0,
                "bottom_from_cell_bottom_px": (top as f64 + 8.0 * ch - 1.0 - y1 as f64).round(),
                "gaps_px": (y0..=y1).count() - ys.len(),
            }));
        }
        x += 1;
    }
    json!(runs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::steps::SHEET_BG;

    /// A picture of the sheet as a perfect host would draw it, with cells
    /// of 8 by 16 pixels: column c and row r (1-based) start at
    /// ((c-1)*8, (r-1)*16).
    fn perfect(gap_rows: &[usize]) -> Image {
        let (w, h) = (40 * 8, 15 * 16);
        let mut img = Image {
            width: w,
            height: h,
            pixels: vec![SHEET_BG; w * h],
        };
        let mut fill = |c0: usize, r0: f64, cols: usize, rows: f64, rgb: [u8; 3]| {
            let (y0, y1) = (
                ((r0 - 1.0) * 16.0) as usize,
                ((r0 - 1.0 + rows) * 16.0) as usize,
            );
            for y in y0..y1 {
                for x in (c0 - 1) * 8..(c0 - 1 + cols) * 8 {
                    img.pixels[y * w + x] = rgb;
                }
            }
        };
        fill(20, 3.0, 6, 3.0, SOLID);
        fill(3, 3.5, 12, 0.5, FRAME);
        fill(3, 4.0, 1, 3.0, FRAME);
        fill(14, 4.0, 1, 3.0, FRAME);
        fill(3, 7.0, 12, 0.5, FRAME);
        for i in 0..8 {
            fill(
                3 + 2 * i,
                10.0 + 1.0 - (i as f64 + 1.0) / 8.0,
                1,
                (i as f64 + 1.0) / 8.0,
                EIGHTHS,
            );
        }
        for y in gap_rows {
            for x in 0..w {
                img.pixels[y * w + x] = SHEET_BG;
            }
        }
        img
    }

    #[test]
    fn a_perfect_sheet_measures_whole() {
        let v = glyphs(&perfect(&[]));
        assert_eq!(v["cell_px"], json!([8.0, 16.0]));
        assert_eq!(v["solid"]["holes"], 0);
        let f = &v["frame"];
        assert_eq!(
            (f["width_cells"].as_f64(), f["height_cells"].as_f64()),
            (Some(12.0), Some(4.0))
        );
        assert_eq!(f["top_from_solid_top_cells"].as_f64(), Some(0.5));
        assert_eq!(
            (
                f["left_side_gaps_px"].as_u64(),
                f["right_side_gaps_px"].as_u64()
            ),
            (Some(0), Some(0))
        );
        assert_eq!(
            (
                f["top_band_cells"].as_f64(),
                f["bottom_band_cells"].as_f64()
            ),
            (Some(0.5), Some(0.5))
        );
        let e = v["eighths"].as_array().unwrap();
        assert_eq!(e.len(), 8);
        for (i, g) in e.iter().enumerate() {
            assert_eq!(g["height_eighths"].as_f64(), Some(i as f64 + 1.0));
            assert_eq!(g["bottom_from_cell_bottom_px"].as_f64(), Some(0.0));
        }
    }

    #[test]
    fn a_seam_between_rows_shows_as_gaps() {
        // One pixel row lost at the top of sheet row 5 (y = 64).
        let v = glyphs(&perfect(&[64]));
        assert_eq!(v["frame"]["left_side_gaps_px"].as_u64(), Some(1));
        assert_eq!(v["solid"]["holes"].as_u64(), Some(6 * 8));
    }

    #[test]
    fn a_missing_colour_reports_what_was_drawn_instead() {
        let img = Image {
            width: 2,
            height: 1,
            pixels: vec![[0x3a, 0x5f, 0x87], [0, 0, 0]],
        };
        let v = colours(
            &img,
            &json!({"colours": [{"name": "fixed-a-bg", "rgb": "3a5f81"}, {"name": "black", "rgb": "000000"}]}),
        );
        assert_eq!(v["colours"][0]["exact"], Value::Null);
        assert_eq!(v["colours"][0]["nearest_other"]["rgb"], "3a5f87");
        assert_eq!(v["colours"][1]["exact"]["count"], 1);
    }

    #[test]
    fn without_the_solid_colour_it_says_why() {
        let img = Image {
            width: 1,
            height: 1,
            pixels: vec![[0; 3]],
        };
        assert!(glyphs(&img)["error"].as_str().unwrap().contains("24-bit"));
    }

    #[test]
    fn reads_a_png_file() {
        let dir = std::env::temp_dir().join(format!("c2probe-scan-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.png");
        let mut enc = png::Encoder::new(std::fs::File::create(&path).unwrap(), 2, 1);
        enc.set_color(png::ColorType::Rgba);
        enc.write_header()
            .unwrap()
            .write_image_data(&[1, 2, 3, 255, 4, 5, 6, 255])
            .unwrap();
        let img = Image::load(path.to_str().unwrap());
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(img.pixels, vec![[1, 2, 3], [4, 5, 6]]);
    }
}
