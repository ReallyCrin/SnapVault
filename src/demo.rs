//! Synthetic gallery images used only by the isolated --ui-smoke fixture.
//! All artwork is procedural; no personal screenshots or external assets.
use crate::core::Vault;
use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
use std::{
    f32::consts::TAU,
    io::{self, Cursor},
};

type Colour = [u8; 3];
const W: u32 = 760;
const H: u32 = 462;

fn mix(a: Colour, b: Colour, t: f32) -> Colour {
    let s = t.clamp(0.0, 1.0);
    std::array::from_fn(|i| {
        (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * s).round() as u8
    })
}

fn rect(im: &mut RgbImage, x: i32, y: i32, w: i32, h: i32, colour: Colour) {
    for py in y.max(0)..(y + h).min(H as i32) {
        for px in x.max(0)..(x + w).min(W as i32) {
            im.put_pixel(px as u32, py as u32, Rgb(colour));
        }
    }
}
fn line(im: &mut RgbImage, a: (f32, f32), b: (f32, f32), r: f32, colour: Colour) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx * dx + dy * dy;
    for y in
        ((a.1.min(b.1) - r - 1.) as i32).max(0)..=((a.1.max(b.1) + r + 1.) as i32).min(H as i32 - 1)
    {
        for x in ((a.0.min(b.0) - r - 1.) as i32).max(0)
            ..=((a.0.max(b.0) + r + 1.) as i32).min(W as i32 - 1)
        {
            let t = if len > 0.0001 {
                (((x as f32 - a.0) * dx + (y as f32 - a.1) * dy) / len).clamp(0., 1.)
            } else {
                0.
            };
            let ex = x as f32 - a.0 - t * dx;
            let ey = y as f32 - a.1 - t * dy;
            let w = (r + 0.55 - (ex * ex + ey * ey).sqrt()).clamp(0., 1.);
            if w > 0. {
                let bg = im.get_pixel(x as u32, y as u32).0;
                im.put_pixel(x as u32, y as u32, Rgb(mix(bg, colour, w)));
            }
        }
    }
}

// A compact, original 5 × 7 block alphabet for fixture labels (no fonts required).
fn glyph(c: char) -> [u8; 7] {
    match c {
        'A' => [14, 17, 17, 31, 17, 17, 17],
        'B' => [30, 17, 17, 30, 17, 17, 30],
        'C' => [15, 16, 16, 16, 16, 16, 15],
        'D' => [28, 18, 17, 17, 17, 18, 28],
        'E' => [31, 16, 16, 30, 16, 16, 31],
        'F' => [31, 16, 16, 30, 16, 16, 16],
        'G' => [15, 16, 16, 19, 17, 17, 15],
        'H' => [17, 17, 17, 31, 17, 17, 17],
        'I' => [31, 4, 4, 4, 4, 4, 31],
        'J' => [7, 2, 2, 2, 2, 18, 12],
        'K' => [17, 18, 20, 24, 20, 18, 17],
        'L' => [16, 16, 16, 16, 16, 16, 31],
        'M' => [17, 27, 21, 21, 17, 17, 17],
        'N' => [17, 25, 25, 21, 19, 19, 17],
        'O' => [14, 17, 17, 17, 17, 17, 14],
        'P' => [30, 17, 17, 30, 16, 16, 16],
        'Q' => [14, 17, 17, 17, 21, 18, 13],
        'R' => [30, 17, 17, 30, 20, 18, 17],
        'S' => [15, 16, 16, 14, 1, 1, 30],
        'T' => [31, 4, 4, 4, 4, 4, 4],
        'U' => [17, 17, 17, 17, 17, 17, 14],
        'V' => [17, 17, 17, 17, 17, 10, 4],
        'W' => [17, 17, 17, 21, 21, 27, 17],
        'X' => [17, 17, 10, 4, 10, 17, 17],
        'Y' => [17, 17, 10, 4, 4, 4, 4],
        'Z' => [31, 1, 2, 4, 8, 16, 31],
        '0' => [14, 17, 19, 21, 25, 17, 14],
        '1' => [4, 12, 4, 4, 4, 4, 14],
        '2' => [14, 17, 1, 2, 4, 8, 31],
        '3' => [30, 1, 1, 14, 1, 1, 30],
        '4' => [2, 6, 10, 18, 31, 2, 2],
        '/' => [1, 2, 2, 4, 8, 8, 16],
        '-' => [0, 0, 0, 14, 0, 0, 0],
        _ => [0; 7],
    }
}
fn label(im: &mut RgbImage, x: i32, y: i32, size: i32, text: &str, c: Colour) {
    for (n, ch) in text.chars().enumerate() {
        for (row, mask) in glyph(ch).iter().enumerate() {
            for col in 0..5 {
                if mask & (1 << (4 - col)) != 0 {
                    rect(
                        im,
                        x + (n as i32 * 6 + col) * size,
                        y + row as i32 * size,
                        size,
                        size,
                        c,
                    );
                }
            }
        }
    }
}
fn titlebar(im: &mut RgbImage, c: Colour, index: &str) {
    label(im, 28, 24, 2, "STUDIO / SERIES", c);
    label(im, W as i32 - 128, 24, 2, index, c);
}

fn orbit() -> RgbImage {
    let mut im = RgbImage::from_fn(W, H, |x, y| {
        let d = ((x as f32 - 485.).powi(2) + (y as f32 - 208.).powi(2)).sqrt() / 480.;
        Rgb(mix([50, 29, 84], [10, 11, 29], d))
    });
    for i in 0..60 {
        let x = ((i * 113 + 29) % W) as i32;
        let y = ((i * 211 + 73) % H) as i32;
        rect(&mut im, x, y, 2, 2, [76, 76, 118]);
    }
    // Sliced twisting torus plotted in curved, uninterrupted filaments.
    for layer in 0..56 {
        let s = layer as f32 / 55.;
        let c = mix([83, 128, 244], [254, 168, 221], s);
        let point = |k: f32| {
            let t = k * TAU;
            let u = 2. * t + s * TAU;
            let radius = 121. + 31. * u.cos();
            (
                W as f32 * 0.58 + radius * t.cos() * 1.67 + 22. * u.sin(),
                H as f32 * 0.49 + radius * t.sin() * 0.72 + 46. * u.sin() - 42. * t.cos(),
            )
        };
        let mut prev = point(0.);
        for k in 1..=160 {
            let p = point(k as f32 / 160.);
            line(&mut im, prev, p, 0.63, c);
            prev = p;
        }
    }
    titlebar(&mut im, [205, 210, 251], "01 / 04");
    label(&mut im, 28, 378, 6, "ORBIT", [236, 235, 250]);
    label(
        &mut im,
        30,
        435,
        1,
        "MOTION STUDY / SYNTHETIC CAPTURE",
        [166, 170, 211],
    );
    im
}
fn range() -> RgbImage {
    let mut im = RgbImage::from_fn(W, H, |x, y| {
        let u = x as f32 / W as f32;
        let v = y as f32 / H as f32;
        let sun = ((u - 0.72).powi(2) + (v * H as f32 / W as f32 - 0.212).powi(2)).sqrt();
        let mut c = mix([214, 161, 144], [255, 213, 157], v);
        if sun < 0.09 {
            c = [254, 232, 168];
        }
        for i in 0..6 {
            let n = i as f32;
            let ridge = 0.46
                + n * 0.074
                + 0.064 * (u * 6.25 + n * 1.61).sin()
                + 0.028 * (u * 15.6 - n * 1.53).sin();
            if v > ridge {
                c = mix([163, 106, 115], [33, 44, 66], n / 5.);
            }
        }
        Rgb(c)
    });
    titlebar(&mut im, [64, 46, 65], "02 / 04");
    label(&mut im, 28, 378, 6, "RANGE", [251, 229, 197]);
    label(
        &mut im,
        30,
        435,
        1,
        "TERRAIN STUDY / SYNTHETIC CAPTURE",
        [224, 196, 182],
    );
    im
}
fn signals() -> RgbImage {
    let mut im = RgbImage::from_pixel(W, H, Rgb([14, 34, 39]));
    for x in (28..W as i32 - 26).step_by(22) {
        rect(&mut im, x, 76, 1, 267, [30, 53, 59]);
    }
    for y in (76..343).step_by(22) {
        rect(&mut im, 28, y, W as i32 - 56, 1, [30, 53, 59]);
    }
    for row in 0..12 {
        let t = row as f32 / 11.;
        let mut prev = (29., 190.);
        for x in (30..W - 28).step_by(3) {
            let u = x as f32 / W as f32;
            let env = (1. - ((u - 0.58) * 2.22).powi(2)).clamp(0., 1.);
            let y = 221.
                + t * 37.
                + (u * 10. + t * 4.).sin() * env * (59. + 17. * t)
                + (u * 28. + t * 2.2).cos() * env * 19.;
            let p = (x as f32, y);
            if x > 30 {
                line(
                    &mut im,
                    prev,
                    p,
                    0.9,
                    mix([55, 108, 109], [155, 246, 190], t),
                );
            }
            prev = p;
        }
    }
    titlebar(&mut im, [164, 223, 209], "03 / 04");
    label(&mut im, 28, 378, 6, "SIGNAL", [205, 247, 220]);
    label(
        &mut im,
        30,
        435,
        1,
        "FREQUENCY STUDY / SYNTHETIC CAPTURE",
        [147, 195, 182],
    );
    im
}
fn vista() -> RgbImage {
    let mut im = RgbImage::from_fn(W, H, |x, y| {
        let _ = x;
        let v = y as f32 / H as f32;
        let c = if v < 0.68 {
            mix([226, 226, 211], [242, 221, 190], v)
        } else {
            mix([103, 120, 141], [66, 83, 110], (v - 0.68) / 0.32)
        };
        Rgb(c)
    });
    for n in 0..7 {
        let x = 173 + n * 56;
        let h = 73 + n * 29;
        let c = mix([181, 97, 92], [130, 66, 80], n as f32 / 6.);
        for dx in 0..48 {
            let roof = 16. - (dx as f32 - 24.).abs() * 0.36;
            rect(
                &mut im,
                x + dx,
                316 - h - roof as i32,
                1,
                h + roof as i32,
                mix(c, [245, 172, 124], (dx as f32 / 47.) * 0.75),
            );
        }
    }
    titlebar(&mut im, [73, 76, 89], "04 / 04");
    label(&mut im, 28, 378, 6, "FORMA", [245, 232, 205]);
    label(
        &mut im,
        30,
        435,
        1,
        "VOLUME STUDY / SYNTHETIC CAPTURE",
        [202, 213, 221],
    );
    im
}

pub fn seed(vault: &Vault) -> io::Result<()> {
    let fixtures: [(&str, &str, fn() -> RgbImage); 4] = [
        ("Illustration", "Forma poster", vista),
        ("Notebook", "Signal study", signals),
        ("Canvas", "Range study", range),
        ("Studio", "Orbit study", orbit),
    ];
    for (app, name, render) in fixtures {
        let mut dst = Cursor::new(Vec::new());
        DynamicImage::ImageRgb8(render())
            .write_to(&mut dst, ImageFormat::Png)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let capture = vault.save_png(dst.get_ref(), app)?;
        vault.rename(&capture, name)?;
    }
    Ok(())
}
