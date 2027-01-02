//! Pages as pictures: how much ink there is where.

use std::sync::Arc;

/// 1 is black, and 0 is paper.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Ink {
    pub width: usize,
    pub height: usize,
    pub at: Vec<f32>,
}

/// The resolution that PDF files are drawn in
const DPI: f32 = 300.0;
/// Larger pictures are made smaller first.
const MOST_PIXELS: usize = 24_000_000;

impl Ink {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            at: vec![0.0; width * height],
        }
    }

    pub fn get(&self, x: i32, y: i32) -> f32 {
        let inside = x >= 0 && y >= 0 && (x as usize) < self.width && (y as usize) < self.height;
        match inside {
            true => self.at[y as usize * self.width + x as usize],
            false => 0.0,
        }
    }

    pub fn row(&self, y: usize) -> &[f32] {
        &self.at[y * self.width..(y + 1) * self.width]
    }

    /// Between pixels
    pub fn between(&self, x: f32, y: f32) -> f32 {
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let (x0, y0) = (x0 as i32, y0 as i32);
        let row = |y| self.get(x0, y) * (1.0 - fx) + self.get(x0 + 1, y) * fx;
        row(y0) * (1.0 - fy) + row(y0 + 1) * fy
    }

    /// From how light each pixel is
    fn from_gray(width: usize, height: usize, gray: &[u8]) -> Self {
        let at = gray.iter().map(|g| 1.0 - *g as f32 / 255.0).collect();
        let whole = Self { width, height, at };
        let by = (whole.at.len() as f32 / MOST_PIXELS as f32).sqrt();
        let whole = if by > 1.0 {
            whole.scaled(1.0 / by)
        } else {
            whole
        };
        whole.on_white()
    }

    /// Each new pixel is the mean of those that it covers.
    pub fn scaled(&self, by: f32) -> Self {
        let size = |n: usize| ((n as f32 * by).round() as usize).max(1);
        let (width, height) = (size(self.width), size(self.height));
        let across = covers(self.width, width);
        let down = covers(self.height, height);
        let mut half = Self::new(width, self.height);
        for y in 0..self.height {
            let from = self.row(y);
            for (to, parts) in half.at[y * width..].iter_mut().zip(&across) {
                *to = parts.iter().map(|(i, part)| from[*i] * part).sum();
            }
        }
        let mut new = Self::new(width, height);
        for (y, parts) in down.iter().enumerate() {
            let to = &mut new.at[y * width..(y + 1) * width];
            for (i, part) in parts {
                for (t, f) in to.iter_mut().zip(half.row(*i)) {
                    *t += f * part;
                }
            }
        }
        new
    }

    /// Make paper white and ink black, also where a page is gray, yellow, or darker on one side.
    fn on_white(self) -> Self {
        /// Paper is looked for in squares as large as this, in pixels.
        const SQUARE: usize = 64;
        let (w, h) = (self.width.div_ceil(SQUARE), self.height.div_ceil(SQUARE));
        let mut paper = Self::new(w, h);
        let mut all = vec![0u32; 256];
        for by in 0..h {
            for bx in 0..w {
                let mut counts = [0u32; 256];
                let mut n = 0;
                for y in (by * SQUARE..((by + 1) * SQUARE).min(self.height)).step_by(2) {
                    let row = self.row(y);
                    for v in row[bx * SQUARE..((bx + 1) * SQUARE).min(self.width)]
                        .iter()
                        .step_by(2)
                    {
                        counts[(v * 255.0) as usize] += 1;
                        n += 1;
                    }
                }
                // Most of a page is paper, so a fourth of each square is at most as dark as that.
                let mut sum = 0;
                let light = counts.iter().position(|c| {
                    sum += c;
                    sum * 4 >= n
                });
                paper.at[by * w + bx] = light.unwrap_or(0) as f32 / 255.0;
                all.iter_mut().zip(&counts).for_each(|(a, c)| *a += c);
            }
        }
        // As dark as the darkest hundredth
        let n: u32 = all.iter().sum();
        let mut sum = 0;
        let dark = all.iter().rposition(|c| {
            sum += c;
            sum * 100 >= n
        });
        let dark = (dark.unwrap_or(255) as f32 / 255.0).max(0.25);
        let mut new = self;
        for y in 0..new.height {
            for x in 0..new.width {
                let place = |v: usize| (v as f32 + 0.5) / SQUARE as f32 - 0.5;
                let (px, py) = (
                    place(x).clamp(0.0, (w - 1) as f32),
                    place(y).clamp(0.0, (h - 1) as f32),
                );
                let light = paper.between(px, py).min(0.9 * dark);
                let v = &mut new.at[y * new.width + x];
                *v = ((*v - light - 0.04) / (dark - light - 0.08).max(0.1)).clamp(0.0, 1.0);
            }
        }
        new
    }

    pub fn is_black(&self, x: i32, y: i32) -> bool {
        self.get(x, y) > 0.5
    }
}

/// Which old pixels are in each new one, and how much of it they are
fn covers(old: usize, new: usize) -> Vec<Vec<(usize, f32)>> {
    let by = old as f32 / new as f32;
    let parts = |i: usize| {
        if by <= 1.0 {
            // Larger: between the nearest two
            let at = ((i as f32 + 0.5) * by - 0.5).clamp(0.0, (old - 1) as f32);
            let low = at.floor() as usize;
            let part = at - low as f32;
            return vec![(low, 1.0 - part), ((low + 1).min(old - 1), part)];
        }
        let (from, to) = (i as f32 * by, (i + 1) as f32 * by);
        let last = (to.ceil() as usize).min(old);
        let each = (from as usize..last).map(|j| {
            let part = (to.min((j + 1) as f32) - from.max(j as f32)).max(0.0);
            (j, part / by)
        });
        each.collect()
    };
    (0..new).map(parts).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Pdf,
    Png,
    Jpeg,
}

/// Which kind of file this is, if it is one that can be read
pub fn kind(data: &[u8]) -> Option<Kind> {
    // Something can be before a PDF.
    let start = &data[..data.len().min(1024)];
    match () {
        _ if data.starts_with(b"\x89PNG") => Some(Kind::Png),
        _ if data.starts_with(b"\xff\xd8") => Some(Kind::Jpeg),
        _ if start.windows(5).any(|w| w == b"%PDF-") => Some(Kind::Pdf),
        _ => None,
    }
}

/// The pages of a PDF file, or the one of a PNG or JPEG file
pub fn load(data: &[u8]) -> Result<Pages, String> {
    match kind(data).ok_or("It has to be a PDF, PNG or JPEG file.")? {
        Kind::Png => Ok(Pages::One(Some(png(data)?))),
        Kind::Jpeg => Ok(Pages::One(Some(jpeg(data)?))),
        Kind::Pdf => {
            let pdf = hayro::hayro_syntax::Pdf::new(Arc::new(data.to_vec()));
            let pdf = pdf.map_err(|_| "The PDF file is damaged, or it has a password.")?;
            Ok(Pages::Pdf(Box::new(pdf)))
        }
    }
}

/// Pages are drawn one at a time, as each takes a lot of memory.
pub enum Pages {
    Pdf(Box<hayro::hayro_syntax::Pdf>),
    One(Option<Ink>),
}

impl Pages {
    pub fn count(&self) -> usize {
        match self {
            Self::Pdf(pdf) => pdf.pages().len(),
            Self::One(_) => 1,
        }
    }

    pub fn draw(&mut self, page: usize) -> Option<Ink> {
        match self {
            Self::One(one) => one.take(),
            Self::Pdf(pdf) => draw_pdf(pdf, page),
        }
    }
}

fn draw_pdf(pdf: &hayro::hayro_syntax::Pdf, page: usize) -> Option<Ink> {
    use hayro::{render, PixmapSettings, RenderCache, RenderSettings};
    let page = pdf.pages().get(page)?;
    let (width, height) = page.render_dimensions();
    let most = (MOST_PIXELS as f32 / (width * height).max(1.0)).sqrt();
    let scale = (DPI / 72.0).min(most).min(16_000.0 / width.max(height));
    let size = PixmapSettings {
        x_scale: scale,
        y_scale: scale,
        bg_color: hayro::vello_cpu::color::palette::css::WHITE,
    };
    let how = RenderSettings {
        hinting: false,
        ..Default::default()
    };
    let cache = RenderCache::new();
    let map = render(page, &cache, &Default::default(), &how, &size);
    let (width, height) = (map.width() as usize, map.height() as usize);
    let gray = map.data().iter();
    let gray = gray.map(|p| luma(p.r, p.g, p.b)).collect::<Vec<u8>>();
    Some(Ink::from_gray(width, height, &gray))
}

fn luma(r: u8, g: u8, b: u8) -> u8 {
    ((r as u32 * 77 + g as u32 * 150 + b as u32 * 29) >> 8) as u8
}

/// From pixels of 1 to 4 bytes: gray, gray and alpha, RGB, or RGBA
fn to_gray(pixels: &[u8], bytes: usize) -> Vec<u8> {
    let on_white = |gray: u8, alpha: u8| (255 - (255 - gray as u32) * alpha as u32 / 255) as u8;
    let all = pixels.chunks_exact(bytes);
    let gray = all.map(|p| match *p {
        [g] => g,
        [g, a] => on_white(g, a),
        [r, g, b] => luma(r, g, b),
        [r, g, b, a, ..] => on_white(luma(r, g, b), a),
        [] => 255,
    });
    gray.collect()
}

fn png(data: &[u8]) -> Result<Ink, String> {
    let failed = |e: png::DecodingError| format!("The PNG file can't be read: {e}");
    let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(failed)?;
    let size = reader
        .output_buffer_size()
        .ok_or("The picture is too large.")?;
    let mut pixels = vec![0; size];
    let info = reader.next_frame(&mut pixels).map_err(failed)?;
    let bytes = info.color_type.samples();
    let (width, height) = (info.width as usize, info.height as usize);
    let gray = to_gray(&pixels[..info.buffer_size()], bytes);
    Ok(Ink::from_gray(width, height, &gray))
}

fn jpeg(data: &[u8]) -> Result<Ink, String> {
    use zune_jpeg::zune_core::{
        bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions,
    };
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::Luma);
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(data), options);
    let pixels = decoder
        .decode()
        .map_err(|e| format!("The JPEG file can't be read: {e}"))?;
    let (width, height) = decoder.dimensions().ok_or("The JPEG file is damaged.")?;
    let gray = to_gray(&pixels, (pixels.len() / (width * height).max(1)).max(1));
    Ok(Ink::from_gray(width, height, &gray))
}
