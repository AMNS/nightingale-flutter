//! The network that says what is where on a page. tools/omr/train.py has the same one, and teaches it.
//!
//! It is small: some 300,000 weights, which are a byte each in the file, and only convolutions. So
//! it needs no library, and runs in a browser too.

use super::page::Ink;
use std::sync::LazyLock;

/// What a place can be, in the order of tools/omr/pages.py
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum Symbol {
    Black,
    Half,
    Whole,
    Breve,
    X,
    Small,
    RestWhole,
    RestHalf,
    Rest4,
    Rest8,
    Rest16,
    Rest32,
    Rest64,
    ClefG,
    ClefF,
    ClefC,
    ClefPerc,
    Clef8,
    Sharp,
    Flat,
    Natural,
    DoubleSharp,
    DoubleFlat,
    Flag8,
    Flag16,
    Flag32,
    D0,
    D1,
    D2,
    D3,
    D4,
    D5,
    D6,
    D7,
    D8,
    D9,
    Common,
    Cut,
    Dot,
    Staccato,
    Accent,
    Tenuto,
    Marcato,
    Fermata,
    Trill,
    Mordent,
    Turn,
    Small3,
    SmallDigit,
    DynP,
    DynM,
    DynF,
    DynS,
    DynZ,
    RepeatDot,
    Segno,
    Coda,
}

const SYMBOLS: usize = Symbol::Coda as usize + 1;

impl Symbol {
    pub fn all() -> impl Iterator<Item = Self> {
        use Symbol::*;
        const ALL: [Symbol; SYMBOLS] = [
            Black,
            Half,
            Whole,
            Breve,
            X,
            Small,
            RestWhole,
            RestHalf,
            Rest4,
            Rest8,
            Rest16,
            Rest32,
            Rest64,
            ClefG,
            ClefF,
            ClefC,
            ClefPerc,
            Clef8,
            Sharp,
            Flat,
            Natural,
            DoubleSharp,
            DoubleFlat,
            Flag8,
            Flag16,
            Flag32,
            D0,
            D1,
            D2,
            D3,
            D4,
            D5,
            D6,
            D7,
            D8,
            D9,
            Common,
            Cut,
            Dot,
            Staccato,
            Accent,
            Tenuto,
            Marcato,
            Fermata,
            Trill,
            Mordent,
            Turn,
            Small3,
            SmallDigit,
            DynP,
            DynM,
            DynF,
            DynS,
            DynZ,
            RepeatDot,
            Segno,
            Coda,
        ];
        ALL.into_iter()
    }
}

/// What a line or an area is
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Area {
    None,
    Stem,
    Beam,
    Barline,
    Slur,
    Hairpin,
    Text,
    Ledger,
    Bracket,
}

pub const AREAS: [Area; 9] = [
    Area::None,
    Area::Stem,
    Area::Beam,
    Area::Barline,
    Area::Slur,
    Area::Hairpin,
    Area::Text,
    Area::Ledger,
    Area::Bracket,
];

/// A symbol, where it is on the page, and how sure it is, from 0 to 1
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Found {
    pub what: Symbol,
    pub x: f32,
    pub y: f32,
    pub sure: f32,
}

/// What the network says about a page
pub struct Seen {
    pub symbols: Vec<Found>,
    areas: Vec<Area>,
    width: usize,
    height: usize,
}

impl Seen {
    /// With what is known to be there, to check what follows by itself
    pub fn of(symbols: Vec<Found>, areas: Vec<Area>, width: usize, height: usize) -> Self {
        Self {
            symbols,
            areas,
            width,
            height,
        }
    }

    /// What a pixel of the page belongs to
    pub fn area(&self, x: f32, y: f32) -> Area {
        let (x, y) = (x / 2.0, y / 2.0);
        match x >= 0.0 && y >= 0.0 && (x as usize) < self.width && (y as usize) < self.height {
            true => self.areas[y as usize * self.width + x as usize],
            false => Area::None,
        }
    }

    /// The map of areas, at half the size of the page
    pub fn map(&self) -> (&[Area], usize, usize) {
        (&self.areas, self.width, self.height)
    }
}

/// Numbers for each place of a picture, and that `n` times
struct Layers {
    n: usize,
    width: usize,
    height: usize,
    at: Vec<f32>,
}

impl Layers {
    fn row(&self, n: usize, y: usize) -> &[f32] {
        let from = (n * self.height + y) * self.width;
        &self.at[from..from + self.width]
    }

    fn add(mut self, other: &Self) -> Self {
        self.at.iter_mut().zip(&other.at).for_each(|(a, b)| *a += b);
        self
    }

    /// Twice as large, or as large as another one that this was made from
    fn twice(&self, like: &Self) -> Self {
        let mut new = Self {
            n: self.n,
            width: like.width,
            height: like.height,
            at: Vec::with_capacity(self.n * like.width * like.height),
        };
        for n in 0..self.n {
            for y in 0..like.height {
                let row = self.row(n, (y / 2).min(self.height - 1));
                new.at
                    .extend((0..like.width).map(|x| row[(x / 2).min(self.width - 1)]));
            }
        }
        new
    }
}

/// A convolution, with the normalization after it worked in
struct Conv {
    from: usize,
    to: usize,
    size: usize,
    stride: usize,
    dilation: usize,
    /// Each layer by itself
    apart: bool,
    weights: Vec<f32>,
    bias: Vec<f32>,
}

impl Conv {
    fn run(&self, input: &Layers, relu: bool) -> Layers {
        debug_assert_eq!(input.n, self.from);
        let size = |n: usize| n.div_ceil(self.stride);
        let (width, height) = (size(input.width), size(input.height));
        let mut at = vec![0.0; self.to * width * height];
        {
            // Each thread has some of the rows, of all layers.
            let mut rows: Vec<Vec<&mut [f32]>> =
                (0..height).map(|_| Vec::with_capacity(self.to)).collect();
            for (i, row) in at.chunks_mut(width).enumerate() {
                rows[i % height].push(row);
            }
            in_parallel(rows, |y, out| self.row(input, y, out, relu));
        }
        Layers {
            n: self.to,
            width,
            height,
            at,
        }
    }

    /// Only one of the layers that come out, where nothing but what is in the same place counts
    fn layer(&self, input: &Layers, n: usize) -> Vec<f32> {
        debug_assert!(self.size == 1 && self.stride == 1 && !self.apart);
        let mut out = vec![self.bias[n]; input.width * input.height];
        let weights = &self.weights[n * self.from..(n + 1) * self.from];
        for (layer, w) in input.at.chunks(input.width * input.height).zip(weights) {
            out.iter_mut().zip(layer).for_each(|(o, v)| *o += w * v);
        }
        out
    }

    /// The same row of all layers that come out
    fn row(&self, input: &Layers, y: usize, out: &mut [&mut [f32]], relu: bool) {
        let width = out[0].len();
        let reach = (self.size / 2 * self.dilation) as i32;
        let points = self.size * self.size;
        // What each weight is multiplied with: the input, moved
        let plain = self.size == 1 && self.stride == 1;
        let mut moved = vec![0.0f32; if plain { 0 } else { self.from * points * width }];
        if !plain {
            for (i, to) in moved.chunks_mut(width).enumerate() {
                let (n, point) = (i / points, i % points);
                let down = (point / self.size * self.dilation) as i32 - reach;
                let across = (point % self.size * self.dilation) as i32 - reach;
                let from = (y * self.stride) as i32 + down;
                if from < 0 || from >= input.height as i32 {
                    continue;
                }
                let row = input.row(n, from as usize);
                if self.stride == 1 {
                    let start = (-across).max(0) as usize;
                    let end = (width as i32 - across.max(0)).max(0) as usize;
                    if start < end {
                        let first = (start as i32 + across) as usize;
                        to[start..end].copy_from_slice(&row[first..first + end - start]);
                    }
                } else {
                    for (x, t) in to.iter_mut().enumerate() {
                        let x = (x * self.stride) as i32 + across;
                        *t = row
                            .get(x as usize)
                            .copied()
                            .filter(|_| x >= 0)
                            .unwrap_or(0.0);
                    }
                }
            }
        }
        let source = |i: usize| match plain {
            true => input.row(i, y),
            false => &moved[i * width..(i + 1) * width],
        };
        let each = if self.apart {
            points
        } else {
            self.from * points
        };
        for (c, out) in out.iter_mut().enumerate() {
            out.fill(self.bias[c]);
            let weights = &self.weights[c * each..(c + 1) * each];
            let first = if self.apart { c * points } else { 0 };
            let mut i = 0;
            while i + 4 <= each {
                let w = [weights[i], weights[i + 1], weights[i + 2], weights[i + 3]];
                let s = |k: usize| &source(first + i + k)[..width];
                let (s0, s1, s2, s3) = (s(0), s(1), s(2), s(3));
                let out = &mut out[..width];
                for x in 0..width {
                    out[x] += w[0] * s0[x] + w[1] * s1[x] + w[2] * s2[x] + w[3] * s3[x];
                }
                i += 4;
            }
            for (k, w) in weights.iter().enumerate().skip(i) {
                out.iter_mut()
                    .zip(source(first + k))
                    .for_each(|(o, s)| *o += w * s);
            }
            if relu {
                out.iter_mut().for_each(|o| *o = o.max(0.0));
            }
        }
    }
}

/// Do something with each of these, on all processors. Browsers have only one for us.
fn in_parallel<T: Send>(mut all: Vec<T>, each: impl Fn(usize, &mut T) + Sync) {
    let most = if cfg!(target_family = "wasm") {
        1
    } else {
        std::thread::available_parallelism().map_or(1, |n| n.get().min(8))
    };
    if most < 2 || all.len() < 2 {
        all.iter_mut().enumerate().for_each(|(i, t)| each(i, t));
        return;
    }
    let size = all.len().div_ceil(most);
    std::thread::scope(|scope| {
        for (n, some) in all.chunks_mut(size).enumerate() {
            let each = &each;
            scope.spawn(move || {
                let some = some.iter_mut().enumerate();
                some.for_each(|(i, t)| each(n * size + i, t));
            });
        }
    });
}

/// A depthwise and a pointwise convolution, added to what comes in
struct Block(Conv, Conv);

impl Block {
    fn run(&self, input: Layers) -> Layers {
        self.1.run(&self.0.run(&input, false), true).add(&input)
    }
}

struct Net {
    first: Conv,
    at2: Vec<Block>,
    to4: Conv,
    at4: Vec<Block>,
    to8: Conv,
    at8: Vec<Block>,
    to16: Conv,
    at16: Vec<Block>,
    back8: Conv,
    again8: Vec<Block>,
    back4: Conv,
    again4: Vec<Block>,
    back2: Conv,
    again2: Vec<Block>,
    out: Conv,
}

/// The weights, in the order that `Net` has them
struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn float(&mut self) -> f32 {
        let (now, rest) = self.0.split_at(4);
        self.0 = rest;
        f32::from_le_bytes(now.try_into().expect("four bytes"))
    }

    fn conv(
        &mut self,
        from: usize,
        to: usize,
        size: usize,
        stride: usize,
        dilation: usize,
        apart: bool,
    ) -> Conv {
        let each = size * size * if apart { 1 } else { from };
        let mut new = Conv {
            from,
            to,
            size,
            stride,
            dilation,
            apart,
            weights: Vec::with_capacity(each * to),
            bias: Vec::with_capacity(to),
        };
        for _ in 0..to {
            new.bias.push(self.float());
            let scale = self.float();
            let (now, rest) = self.0.split_at(each);
            self.0 = rest;
            new.weights
                .extend(now.iter().map(|w| *w as i8 as f32 * scale));
        }
        new
    }

    fn blocks(&mut self, n: usize, dilations: &[usize]) -> Vec<Block> {
        let all = dilations.iter();
        all.map(|d| {
            Block(
                self.conv(n, n, 3, 1, *d, true),
                self.conv(n, n, 1, 1, 1, false),
            )
        })
        .collect()
    }
}

static NET: LazyLock<Net> = LazyLock::new(|| {
    let mut r = Reader(include_bytes!("../../assets/omr/net.bin"));
    let [a, b, c, d] = std::array::from_fn(|_| r.float() as usize);
    let net = Net {
        first: r.conv(1, a, 5, 2, 1, false),
        at2: r.blocks(a, &[1, 1]),
        to4: r.conv(a, b, 3, 2, 1, false),
        at4: r.blocks(b, &[1, 1, 1]),
        to8: r.conv(b, c, 3, 2, 1, false),
        at8: r.blocks(c, &[1, 2, 1, 2]),
        to16: r.conv(c, d, 3, 2, 1, false),
        at16: r.blocks(d, &[1, 2, 4, 1]),
        back8: r.conv(d, c, 1, 1, 1, false),
        again8: r.blocks(c, &[1, 1]),
        back4: r.conv(c, b, 1, 1, 1, false),
        again4: r.blocks(b, &[1, 1]),
        back2: r.conv(b, a, 1, 1, 1, false),
        again2: r.blocks(a, &[1, 1]),
        out: r.conv(a, SYMBOLS + AREAS.len(), 1, 1, 1, false),
    };
    assert!(r.0.is_empty(), "net.bin is for another network");
    net
});

fn run(blocks: &[Block], input: Layers) -> Layers {
    blocks.iter().fold(input, |x, b| b.run(x))
}

/// Look at a page whose staves are as large as `staves::SPACE` says.
pub fn look(page: &Ink) -> Seen {
    let net = &*NET;
    let input = Layers {
        n: 1,
        width: page.width,
        height: page.height,
        at: page.at.clone(),
    };
    let x2 = run(&net.at2, net.first.run(&input, true));
    let x4 = run(&net.at4, net.to4.run(&x2, true));
    let x8 = run(&net.at8, net.to8.run(&x4, true));
    let x16 = run(&net.at16, net.to16.run(&x8, true));
    let y = run(&net.again8, net.back8.run(&x16, true).twice(&x8).add(&x8));
    let y = run(&net.again4, net.back4.run(&y, true).twice(&x4).add(&x4));
    let y = run(&net.again2, net.back2.run(&y, true).twice(&x2).add(&x2));

    // One layer at a time, as all would need a lot of memory
    let (width, height) = (y.width, y.height);
    let mut most = net.out.layer(&y, SYMBOLS);
    let mut areas = vec![Area::None; width * height];
    for (k, area) in AREAS.iter().enumerate().skip(1) {
        let layer = net.out.layer(&y, SYMBOLS + k);
        for ((a, m), v) in areas.iter_mut().zip(&mut most).zip(layer) {
            if v > *m {
                (*a, *m) = (*area, v);
            }
        }
    }
    let mut symbols = Vec::new();
    for what in Symbol::all() {
        let layer = net.out.layer(&y, what as usize);
        peaks(&layer, (width, height), what, &mut symbols);
    }
    Seen {
        symbols,
        areas,
        width,
        height,
    }
}

/// The tops of hills. Less than this sure isn't worth a thought.
const LEAST: f32 = 0.2;

fn peaks(at: &[f32], (width, height): (usize, usize), what: Symbol, found: &mut Vec<Found>) {
    let sigmoid = |v: f32| 1.0 / (1.0 + (-v).exp());
    let least = (LEAST / (1.0 - LEAST)).ln();
    for y in 1..height.saturating_sub(1) {
        for x in 1..width - 1 {
            let i = y * width + x;
            let v = at[i];
            if v < least {
                continue;
            }
            let near = [
                i - width - 1,
                i - width,
                i - width + 1,
                i - 1,
                i + 1,
                i + width - 1,
                i + width,
                i + width + 1,
            ];
            // Of two that are the same, the first
            let (before, after) = near.split_at(4);
            if before.iter().any(|j| at[*j] >= v) || after.iter().any(|j| at[*j] > v) {
                continue;
            }
            // Between the pixels, by how high those beside it are
            let p = |j: usize| sigmoid(at[j]).max(1e-4).ln();
            let shift = |a: f32, b: f32, c: f32| {
                ((a - c) / (2.0 * (a - 2.0 * b + c)).min(-1e-3)).clamp(-0.5, 0.5)
            };
            let (dx, dy) = (
                shift(p(i - 1), p(i), p(i + 1)),
                shift(p(i - width), p(i), p(i + width)),
            );
            found.push(Found {
                what,
                x: (x as f32 + dx) * 2.0 + 0.5,
                y: (y as f32 + dy) * 2.0 + 0.5,
                sure: sigmoid(v),
            });
        }
    }
}
