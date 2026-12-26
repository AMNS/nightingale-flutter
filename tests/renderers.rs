//! Drawing pages for the screen and for paper, with the fonts that the app has: Briard for what
//! it has, and Bravura for the rest. The bitmaps kept in `golden_bitmaps` are with Bravura only.

use nightingale_core::draw::score_renderer::render_score;
use nightingale_core::edit::editor::Editor;
use nightingale_core::music_font;
use nightingale_core::render::{
    BarLineType, BitmapRenderer, Color, CommandRenderer, MusicGlyph, MusicRenderer, PdfRenderer,
    Point, RenderRect, TextFont,
};
use std::path::Path;

mod common;

const FONTS: &str = "assets/fonts";

fn font(name: &str) -> Vec<u8> {
    std::fs::read(Path::new(FONTS).join(name)).unwrap()
}

/// With these music fonts, and those for text
fn bitmap(music: &[&str]) -> BitmapRenderer {
    let mut r = BitmapRenderer::new(144.0);
    for name in music {
        assert!(r.load_music_font(font(name)), "{name}");
    }
    assert_eq!(r.load_text_fonts_from_dir(Path::new(FONTS)), 8);
    r
}

fn open(name: &str) -> Editor {
    Editor::open(&std::fs::read(format!("tests/fixtures/{name}.ngl")).unwrap()).unwrap()
}

/// How many pixels aren't white
fn ink(rgba: &[u8]) -> usize {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[0] < 128)
        .count()
}

#[test]
fn a_page_on_the_screen_is_as_printed() {
    let dir = std::env::temp_dir().join(format!("ngale-pages-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // A brace, tuplets and small notes; texts, dynamics and slurs
    for name in ["wedding_16_prelude_a", "og_05_tuplets", "byrd_lento_duet"] {
        let e = open(name);
        let mut r = bitmap(&["Briard.ttf", "Bravura.otf"]);
        render_score(e.score(), &mut r);
        assert_eq!(r.page_count(), e.page_count(), "{name}");
        let (width, height, pixels) = r.take_page(0).unwrap();
        assert_eq!(r.pages().len(), e.page_count() - 1);
        assert!(r.take_page(99).is_none());

        let pdf = dir.join(format!("{name}.pdf"));
        std::fs::write(&pdf, e.to_pdf(music_font::chosen(Path::new(FONTS)))).unwrap();
        let png = dir.join(name);
        let mut tool = std::process::Command::new("pdftoppm");
        let tool = tool.args(["-png", "-singlefile", "-r", "144", "-l", "1"]);
        // Not everyone has it.
        let Ok(done) = tool.arg(&pdf).arg(&png).output() else {
            break;
        };
        assert!(done.status.success());
        let printed = image::open(png.with_extension("png")).unwrap().to_rgba8();
        assert_eq!(printed.dimensions(), (width, height), "{name}");
        // What is black is no more than a pixel from something on the other. Thin lines are grey on
        // one of them.
        let value = |p: &[u8], x: u32, y: u32| p[((y * width + x) * 4) as usize];
        let near = |p: &[u8], x: u32, y: u32| {
            (y - 1..=y + 1).any(|y| (x - 1..=x + 1).any(|x| value(p, x, y) < 240))
        };
        let mut alone = 0;
        for y in 1..height - 1 {
            for x in 1..width - 1 {
                let (a, b) = (&pixels[..], printed.as_raw());
                alone += (value(a, x, y) < 128 && !near(b, x, y)) as usize;
                alone += (value(b, x, y) < 128 && !near(a, x, y)) as usize;
            }
        }
        let black = ink(&printed);
        assert!(
            black > 10_000 && alone < black / 500,
            "{name}: {alone} of {black}"
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn only_one_page_with_fonts_from_before() {
    let e = open("byrd_lento_duet");
    let mut first = bitmap(&["Briard.ttf", "Bravura.otf"]);
    render_score(e.score(), &mut first);
    let (_, _, second) = first.take_page(1).unwrap();
    let mut again = BitmapRenderer::new(144.0);
    again.set_fonts(first.into_fonts());
    again.set_only_page(2);
    render_score(e.score(), &mut again);
    assert_eq!(again.page_count(), 1);
    assert_eq!(again.take_page(0).unwrap().2, second);
}

#[test]
fn files_that_are_no_fonts() {
    let mut r = BitmapRenderer::new(72.0);
    assert!(!r.load_music_font(b"not a font".to_vec()));
    assert!(!r.load_text_font(b"not a font".to_vec(), "sans"));
    assert!(!r.load_music_font_file(Path::new("nowhere")));
    assert!(!r.load_text_font_file(Path::new("nowhere"), "sans"));
    assert_eq!(r.load_text_fonts_from_dir(Path::new("nowhere")), 0);
    let mut pdf = PdfRenderer::new(100.0, 100.0);
    assert!(!pdf.load_music_font(b"not a font".to_vec()));
    assert!(!pdf.load_music_font_file(Path::new("nowhere")));
}

/// Everything there is to draw
fn draw_all(r: &mut dyn MusicRenderer) {
    r.set_page_size(400.0, 300.0);
    r.begin_page(1);
    r.set_widths(0.5, 0.6, 0.5, 0.8);
    r.set_music_size(24.0);
    r.staff(20.0, 20.0, 380.0, 5, 6.0);
    r.staff_line(60.0, 20.0, 380.0);
    r.line(20.0, 70.0, 100.0, 70.0, 1.0);
    r.line_horizontal_thick(20.0, 75.0, 100.0, 80.0, 3.0);
    r.hdashed_line(20.0, 85.0, 100.0, 1.0, 4.0);
    let bars = [
        BarLineType::Single,
        BarLineType::Double,
        BarLineType::FinalDouble,
        BarLineType::RepeatLeft,
        BarLineType::RepeatRight,
        BarLineType::RepeatBoth,
        BarLineType::Dotted,
    ];
    for (i, kind) in bars.into_iter().enumerate() {
        r.bar_line(20.0, 44.0, 120.0 + 25.0 * i as f32, kind, 6.0);
    }
    r.connector_line(20.0, 100.0, 15.0);
    r.ledger_line(14.0, 60.0, 5.0);
    r.note_stem(64.0, 14.0, 34.0, 0.5);
    r.frame_rect(&RenderRect::new(300.0, 100.0, 20.0, 15.0), 1.0);
    r.bracket(12.0, 20.0, 100.0);
    r.brace(8.0, 20.0, 100.0);
    // Too low to be anything
    r.bracket(12.0, 20.0, 20.0);
    r.brace(8.0, 20.0, 20.0);
    r.beam(20.0, 110.0, 80.0, 105.0, 3.0, true, false);
    let p = |x, y| Point { x, y };
    for dashed in [false, true] {
        let (a, b) = (p(100.0, 110.0), p(120.0, 100.0));
        r.slur(a, b, p(160.0, 100.0), p(180.0, 110.0), dashed);
    }
    r.set_color(Color::rgb(0.8, 0.1, 0.1));
    r.scale(1.0, 1.0);
    // In both fonts, only in Bravura, by Sonata's code, and in none
    for (i, glyph) in [
        MusicGlyph::smufl(0xE050),
        MusicGlyph::smufl(0xE856),
        MusicGlyph::sonata(b'&'),
        MusicGlyph::smufl(0xF8FE),
        MusicGlyph::sonata(1),
    ]
    .into_iter()
    .enumerate()
    {
        r.music_char(200.0 + 25.0 * i as f32, 140.0, glyph, 100.0);
    }
    for (i, name) in ["Times New Roman", "Helvetica", "Courier"]
        .iter()
        .enumerate()
    {
        for (j, (bold, italic)) in [(false, false), (true, false), (false, true), (true, true)]
            .into_iter()
            .enumerate()
        {
            let font = TextFont::new(*name, 10.0).bold(bold).italic(italic);
            let (x, y) = (20.0 + 90.0 * j as f32, 170.0 + 15.0 * i as f32);
            r.text_string(x, y, "Più ♯ “fi” Ж", &font);
        }
    }
    r.end_page();
}

#[test]
fn everything_can_be_drawn_with_any_fonts() {
    for fonts in [&["Briard.ttf", "Bravura.otf"][..], &["Bravura.otf"]] {
        let mut r = bitmap(fonts);
        draw_all(&mut r);
        assert_eq!(r.page_count(), 1);
        let (width, height) = r.page_dimensions(0).unwrap();
        assert_eq!((width, height), (800, 600));
        let all = r.page_data(0).unwrap();
        // Something in each part of the page
        let part = |x0: f32, y0: f32, x1: f32, y1: f32| {
            let at = |v: f32| (2.0 * v) as usize;
            let rows = at(y0)..at(y1);
            let dark = |(x, y): (usize, usize)| all[(y * width as usize + x) * 4 + 1] < 200;
            rows.flat_map(|y| (at(x0)..at(x1)).map(move |x| (x, y)))
                .any(dark)
        };
        for (what, rect) in [
            ("brace", (0.0, 40.0, 9.0, 80.0)),
            ("bracket", (10.0, 40.0, 14.0, 80.0)),
            ("dashes", (20.0, 84.0, 100.0, 86.0)),
            ("dotted bar", (268.0, 20.0, 272.0, 25.0)),
            ("slur", (120.0, 98.0, 160.0, 108.0)),
            ("clef", (200.0, 115.0, 215.0, 150.0)),
            ("fretboard", (225.0, 115.0, 247.0, 140.0)),
            ("what is in no font", (272.0, 135.0, 280.0, 145.0)),
            ("bold italic", (290.0, 160.0, 340.0, 200.0)),
        ] {
            let (x0, y0, x1, y1) = rect;
            assert!(part(x0, y0, x1, y1), "{what} {fonts:?}");
        }

        let mut pdf = PdfRenderer::new(400.0, 300.0);
        for name in fonts {
            assert!(pdf.load_music_font(font(name)));
        }
        draw_all(&mut pdf);
        assert!(pdf.finish().starts_with(b"%PDF"));
    }
    // Without fonts there are marks where something should be.
    let mut r = BitmapRenderer::new(144.0);
    draw_all(&mut r);
    assert!(ink(r.page_data(0).unwrap()) > 1000);
    let mut pdf = PdfRenderer::new(400.0, 300.0);
    draw_all(&mut pdf);
    assert!(pdf.finish().starts_with(b"%PDF"));

    let mut kept = CommandRenderer::new();
    draw_all(&mut kept);
    assert_eq!(kept.count_commands("BarLine"), 7);
    assert!(!kept.is_empty() && kept.len() == kept.commands().len());
    let names: std::collections::HashSet<_> = kept.commands().iter().map(|c| c.name()).collect();
    assert!(names.len() > 20, "{names:?}");
    kept.clear();
    assert!(kept.is_empty());
}
