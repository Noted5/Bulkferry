// The BulkShare mark: a stack of three slabs, and the one in the middle is on its way out.
// It is drawn by this code for every size, for the tray and for the programs, so there are no picture files.
// Used with `#[path]` by the agent and by the build scripts.

/// Colour of one pixel: red, green, blue, opacity.
pub type Rgba = [u8; 4];

pub struct Mark {
    /// Rounded square behind the slabs, for the program icon.
    pub back: Option<Rgba>,
    pub slabs: Rgba,
    pub middle: Rgba,
    /// A dot in the corner, when something waits for the person.
    pub dot: Option<Rgba>,
}

pub const BLUE: Rgba = [0x29, 0x7C, 0xEF, 255];

/// The program icon.
#[allow(dead_code)]
pub const PROGRAM: Mark = Mark {
    back: Some(BLUE),
    slabs: [255, 255, 255, 255],
    middle: [255, 255, 255, 255],
    dot: None,
};

/// Left, top, width, height and corner radius on a field of 16 by 16.
type Shape = [f32; 5];

fn inside([left, top, width, height, radius]: Shape, x: f32, y: f32) -> bool {
    let from_middle = |at: f32, start: f32, size: f32| ((at - start - size / 2.0).abs() - size / 2.0 + radius).max(0.0);
    from_middle(x, left, width).hypot(from_middle(y, top, height)) <= radius
}

/// Rows of pixels from the top.
pub fn draw(size: u32, mark: &Mark) -> Vec<u8> {
    const FINE: u32 = 4;
    // Inside the square there has to be space around the slabs.
    let (scale, x0, y0) = if mark.back.is_some() {
        (0.62, 3.04, 3.35)
    } else {
        (1.0, 0.0, 0.0)
    };
    let slab = |left: f32, top: f32| {
        [
            left * scale + x0,
            top * scale + y0,
            11.0 * scale,
            3.0 * scale,
            1.2 * scale,
        ]
    };
    let mut layers = Vec::new();
    layers.extend(mark.back.map(|color| ([0.0, 0.0, 16.0, 16.0, 3.6], color)));
    layers.push((slab(1.0, 1.0), mark.slabs));
    layers.push((slab(4.0, 6.0), mark.middle));
    layers.push((slab(1.0, 11.0), mark.slabs));
    layers.extend(mark.dot.map(|color| ([9.5, 0.0, 6.5, 6.5, 3.25], color)));

    let step = 16.0 / (size * FINE) as f32;
    let mut pixels = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let mut sum = [0.0_f32; 4];
            for part in 0..FINE * FINE {
                let at = |pixel: u32, part: u32| ((pixel * FINE + part) as f32 + 0.5) * step;
                let (x, y) = (at(x, part % FINE), at(y, part / FINE));
                let top = layers.iter().rev().find(|(shape, _)| inside(*shape, x, y));
                if let Some((_, color)) = top {
                    let opacity = f32::from(color[3]) / 255.0;
                    for (sum, color) in sum.iter_mut().zip(&color[..3]) {
                        *sum += f32::from(*color) * opacity;
                    }
                    sum[3] += opacity;
                }
            }
            let opacity = sum[3].max(0.001);
            pixels.extend(sum[..3].iter().map(|sum| (sum / opacity) as u8));
            pixels.push((sum[3] * 255.0 / (FINE * FINE) as f32) as u8);
        }
    }
    pixels
}

/// A Windows icon file with all usual sizes.
#[allow(dead_code)]
pub fn ico(mark: &Mark) -> Vec<u8> {
    const SIZES: [u32; 8] = [16, 20, 24, 32, 40, 48, 64, 128];
    let mut header = vec![0, 0, 1, 0, SIZES.len() as u8, 0];
    let mut images = Vec::new();
    for size in SIZES {
        let pixels = draw(size, mark);
        // Every row of the mask fills whole groups of 4 bytes.
        let mask = vec![0_u8; (size.div_ceil(32) * 4 * size) as usize];
        let mut image = Vec::new();
        for value in [
            40,
            size,
            size * 2,
            1 | 32 << 16,
            0,
            (pixels.len() + mask.len()) as u32,
            0,
            0,
            0,
            0,
        ] {
            image.extend(value.to_le_bytes());
        }
        // Windows wants blue first and the lowest row first.
        for row in pixels.chunks_exact(size as usize * 4).rev() {
            image.extend(row.as_chunks::<4>().0.iter().flat_map(|[r, g, b, a]| [*b, *g, *r, *a]));
        }
        image.extend(mask);
        let start = 6 + 16 * SIZES.len() + images.len();
        header.extend([size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
        header.extend((image.len() as u32).to_le_bytes());
        header.extend((start as u32).to_le_bytes());
        images.extend(image);
    }
    header.extend(images);
    header
}
