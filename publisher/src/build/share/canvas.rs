//! Draws flat shapes and text on a dark background, and makes a PNG of them.
//!
//! Each pixel is one ink, more or less of it, over the background. So a pixel is a
//! number in a palette, which keeps the files small and quick to make.

use std::collections::HashMap;
use std::io::Write;
use std::sync::LazyLock;

use ab_glyph_rasterizer::{Point, Rasterizer, point};
use flate2::write::ZlibEncoder;
use flate2::{Compression, Crc};
use serde::Deserialize;

pub const WIDTH: usize = 1200;
pub const HEIGHT: usize = 630;

const BACKGROUND: [u8; 3] = [0x0a, 0x3d, 0x40];

/// The colors of the share image (`scripts/brand_mark.py`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ink {
    White,
    Mist,
    /// Mist that is partly see-through.
    Faint,
    Teal,
    Watermelon,
}

const INKS: [[u8; 3]; 5] = [
    [0xff, 0xff, 0xff],
    [0xbc, 0xd9, 0xd6],
    [0x6c, 0x93, 0x93],
    [0x3c, 0xc4, 0xb8],
    [0xff, 0x6b, 0x81],
];

/// How many amounts of an ink there are, besides none.
const LEVELS: u8 = 16;

#[derive(Clone, Copy, Debug)]
pub enum Weight {
    Medium,
    Bold,
}

/// A weight of the font, as `scripts/brand_mark.py` writes it.
#[derive(Deserialize)]
struct RawFont {
    /// How many units a line is high.
    units: f32,
    /// A box, for a character that the font lacks.
    missing: String,
    /// How far each character moves the pen, and then its outline.
    glyphs: HashMap<char, String>,
    /// How much closer or farther apart some pairs are.
    kerning: HashMap<String, f32>,
}

enum Command {
    Move([f32; 2]),
    Line([f32; 2]),
    Quad([f32; 2], [f32; 2]),
    Close,
}

struct Glyph {
    advance: f32,
    commands: Vec<Command>,
}

impl Glyph {
    fn parse(raw: &str) -> Self {
        let (advance, outline) = raw.split_once(' ').unwrap_or((raw, ""));
        Self {
            advance: number(advance),
            commands: parse_path(outline),
        }
    }
}

/// A pre-parsed weight of the font, ready to lay out and rasterize without string parsing.
pub struct Font {
    units: f32,
    missing: Glyph,
    glyphs: HashMap<char, Glyph>,
    kerning: HashMap<[char; 2], f32>,
}

static MEDIUM: LazyLock<Font> = LazyLock::new(|| Font::read(super::MEDIUM));
static BOLD: LazyLock<Font> = LazyLock::new(|| Font::read(super::BOLD));

impl Font {
    fn read(file: &str) -> Self {
        let raw: RawFont = serde_json::from_str(file).expect("the font comes with the program");
        let glyphs = raw
            .glyphs
            .into_iter()
            .map(|(letter, glyph)| (letter, Glyph::parse(&glyph)))
            .collect();
        let kerning = raw
            .kerning
            .into_iter()
            .filter_map(|(pair, shift)| {
                let mut chars = pair.chars();
                let first = chars.next()?;
                let second = chars.next()?;
                chars.next().is_none().then_some(([first, second], shift))
            })
            .collect();
        Self {
            units: raw.units,
            missing: Glyph::parse(&raw.missing),
            glyphs,
            kerning,
        }
    }

    #[cfg(test)]
    pub fn has(&self, letter: char) -> bool {
        self.glyphs.contains_key(&letter)
    }

    /// How far a character moves the pen, and its pre-parsed outline.
    fn glyph(&self, letter: char) -> &Glyph {
        // The site mustn't stop for one it lacks.
        self.glyphs.get(&letter).unwrap_or(&self.missing)
    }

    fn kerning(&self, pair: [char; 2]) -> f32 {
        self.kerning.get(&pair).copied().unwrap_or_default()
    }
}

impl Weight {
    pub fn font(self) -> &'static Font {
        match self {
            Self::Medium => &MEDIUM,
            Self::Bold => &BOLD,
        }
    }
}

/// How to write a line of text.
#[derive(Clone, Copy)]
pub struct Style {
    pub weight: Weight,
    /// The height of a line, in pixels.
    pub size: f32,
    pub ink: Ink,
}

impl Style {
    /// The same style, as much smaller as it takes for the text to fit a width.
    #[must_use]
    pub fn fit(self, text: &str, width: f32) -> Self {
        let size = self.size * (width / self.width(text)).min(1.0);
        Self { size, ..self }
    }

    pub fn width(self, text: &str) -> f32 {
        let font = self.weight.font();
        let scale = self.scale();
        let (mut x, mut before) = (0.0, None);
        for letter in text.chars() {
            if let Some(before) = before {
                x += font.kerning([before, letter]) * scale;
            }
            x += font.glyph(letter).advance * scale;
            before = Some(letter);
        }
        x
    }

    /// The outline of each letter with where it starts, and where the last one ends.
    fn place(self, text: &str) -> (Vec<(&'static [Command], f32)>, f32) {
        let font = self.weight.font();
        let scale = self.scale();
        let (mut outlines, mut x, mut before) = (Vec::with_capacity(text.len()), 0.0, None);
        for letter in text.chars() {
            if let Some(before) = before {
                x += font.kerning([before, letter]) * scale;
            }
            let glyph = font.glyph(letter);
            outlines.push((glyph.commands.as_slice(), x));
            x += glyph.advance * scale;
            before = Some(letter);
        }
        (outlines, x)
    }

    fn scale(self) -> f32 {
        self.size / self.weight.font().units
    }
}

/// Where text is, sideways.
#[derive(Clone, Copy)]
pub enum At {
    Left(f32),
    Right(f32),
}

#[derive(Clone)]
pub struct Canvas {
    /// The place of each pixel's color in the palette.
    pixels: Vec<u8>,
}

impl Canvas {
    pub fn new() -> Self {
        Self {
            pixels: vec![0; WIDTH * HEIGHT],
        }
    }

    /// Writes a line of text on a baseline.
    pub fn text(&mut self, text: &str, at: At, baseline: f32, style: Style) {
        let (outlines, width) = style.place(text);
        let left = match at {
            At::Left(x) => x,
            At::Right(x) => x - width,
        };
        for (commands, x) in outlines {
            if commands.is_empty() {
                continue;
            }
            let mut shape = Shape::new([left + x, baseline], [style.scale(), -style.scale()]);
            shape.trace_commands(commands);
            self.fill(&shape, style.ink);
        }
    }

    pub fn fill(&mut self, shape: &Shape, ink: Ink) {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "it is within the image"
        )]
        let within = |value: f32, most: usize| (value.max(0.0) as usize).min(most);
        let [left, top] = [within(shape.least.x, WIDTH), within(shape.least.y, HEIGHT)];
        let right = within(shape.most.x.ceil() + 1.0, WIDTH);
        let bottom = within(shape.most.y.ceil() + 1.0, HEIGHT);
        if left >= right || top >= bottom {
            return;
        }
        let (width, height) = (right - left, bottom - top);
        let mut rasterizer = Rasterizer::new(width, height);
        #[expect(clippy::cast_precision_loss, reason = "it is within the image")]
        let corner = point(left as f32, top as f32);
        for line in &shape.lines {
            match *line {
                Line::Straight(from, to) => rasterizer.draw_line(from - corner, to - corner),
                Line::Curved(from, by, to) => {
                    rasterizer.draw_quad(from - corner, by - corner, to - corner);
                }
            }
        }
        rasterizer.for_each_pixel_2d(|x, y, amount| {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "it is at most LEVELS"
            )]
            let level = (amount.min(1.0) * f32::from(LEVELS)).round() as u8;
            if level > 0 {
                let pixel = &mut self.pixels[(top + y as usize) * WIDTH + left + x as usize];
                // Where the edges of two letters meet, the one with more ink wins.
                *pixel = (*pixel).max(ink as u8 * LEVELS + level);
            }
        });
    }

    pub fn png(&self) -> Result<Vec<u8>, String> {
        // Each row starts with 0, for no filter.
        let mut rows = Vec::with_capacity((WIDTH + 1) * HEIGHT);
        for row in self.pixels.as_chunks::<WIDTH>().0 {
            rows.push(0);
            rows.extend_from_slice(row);
        }
        let mut data = ZlibEncoder::new(Vec::new(), Compression::new(4));
        let data = data.write_all(&rows).and_then(|()| data.finish());
        let data = data.map_err(|error| format!("compress an image: {error}"))?;

        let mut header = Vec::new();
        for side in [WIDTH, HEIGHT] {
            let side = u32::try_from(side).expect("it is small");
            header.extend(side.to_be_bytes());
        }
        // 8 bits a pixel, from a palette, and nothing unusual.
        header.extend([8, 3, 0, 0, 0]);
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        for (name, body) in [
            (b"IHDR", header),
            (b"PLTE", palette()),
            (b"IDAT", data),
            (b"IEND", Vec::new()),
        ] {
            let length = u32::try_from(body.len()).map_err(|error| error.to_string())?;
            png.extend(length.to_be_bytes());
            let mut sum = Crc::new();
            for part in [&name[..], &body] {
                sum.update(part);
                png.extend(part);
            }
            png.extend(sum.sum().to_be_bytes());
        }
        Ok(png)
    }
}

/// The background, and then each amount of each ink over it.
fn palette() -> Vec<u8> {
    let mut palette = BACKGROUND.to_vec();
    for ink in INKS {
        for level in 1..=u16::from(LEVELS) {
            let most = u16::from(LEVELS);
            let colors = ink.into_iter().zip(BACKGROUND);
            palette.extend(colors.map(|(ink, under)| {
                let sum = u16::from(ink) * level + u16::from(under) * (most - level);
                u8::try_from((sum + most / 2) / most).expect("it is between two bytes")
            }));
        }
    }
    palette
}

enum Line {
    Straight(Point, Point),
    Curved(Point, Point, Point),
}

/// An outline, placed on the image.
pub struct Shape {
    origin: [f32; 2],
    scale: [f32; 2],
    lines: Vec<Line>,
    start: Point,
    at: Point,
    least: Point,
    most: Point,
}

impl Shape {
    /// An outline whose own origin goes to a point of the image.
    pub fn new(origin: [f32; 2], scale: [f32; 2]) -> Self {
        Self {
            origin,
            scale,
            lines: Vec::new(),
            start: point(0.0, 0.0),
            at: point(0.0, 0.0),
            least: point(f32::MAX, f32::MAX),
            most: point(f32::MIN, f32::MIN),
        }
    }

    pub fn rectangle([x, y]: [f32; 2], [width, height]: [f32; 2]) -> Self {
        let mut shape = Self::new([x, y], [1.0, 1.0]);
        shape.move_to(0.0, 0.0);
        shape.line_to(width, 0.0);
        shape.line_to(width, height);
        shape.line_to(0.0, height);
        shape.close();
        shape
    }

    /// Follows an SVG path that has only the commands that `scripts/brand_mark.py` writes:
    /// absolute moves, lines, and quadratic curves.
    pub fn trace(&mut self, path: &str) {
        self.trace_commands(&parse_path(path));
    }

    fn trace_commands(&mut self, commands: &[Command]) {
        for command in commands {
            match *command {
                Command::Move([x, y]) => self.move_to(x, y),
                Command::Line([x, y]) => self.line_to(x, y),
                Command::Quad([by_x, by_y], [x, y]) => self.quad_to(by_x, by_y, x, y),
                Command::Close => self.close(),
            }
        }
    }

    fn placed(&mut self, x: f32, y: f32) -> Point {
        let x = self.origin[0] + x * self.scale[0];
        let y = self.origin[1] + y * self.scale[1];
        self.least = point(self.least.x.min(x), self.least.y.min(y));
        self.most = point(self.most.x.max(x), self.most.y.max(y));
        point(x, y)
    }

    fn move_to(&mut self, x: f32, y: f32) {
        self.at = self.placed(x, y);
        self.start = self.at;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let to = self.placed(x, y);
        self.lines.push(Line::Straight(self.at, to));
        self.at = to;
    }

    fn quad_to(&mut self, by_x: f32, by_y: f32, x: f32, y: f32) {
        let (by, to) = (self.placed(by_x, by_y), self.placed(x, y));
        self.lines.push(Line::Curved(self.at, by, to));
        self.at = to;
    }

    fn close(&mut self) {
        self.lines.push(Line::Straight(self.at, self.start));
        self.at = self.start;
    }
}

fn parse_path(path: &str) -> Vec<Command> {
    let mut commands = Vec::new();
    let (mut x, mut y) = (0.0, 0.0);
    let mut rest = path;
    while let Some(command) = rest.chars().next() {
        let end = rest[1..].find(|c: char| c.is_ascii_alphabetic());
        let (numbers, next) = rest[1..].split_at(end.unwrap_or(rest.len() - 1));
        rest = next;
        let numbers = numbers.replace('-', " -");
        let numbers = numbers.split([' ', ',']).filter(|text| !text.is_empty());
        let numbers: Vec<_> = numbers.map(number).collect();
        match command {
            'M' | 'L' => {
                for (at, to) in numbers.as_chunks::<2>().0.iter().enumerate() {
                    [x, y] = *to;
                    if command == 'M' && at == 0 {
                        commands.push(Command::Move([x, y]));
                    } else {
                        commands.push(Command::Line([x, y]));
                    }
                }
            }
            'H' => {
                x = numbers[0];
                commands.push(Command::Line([x, y]));
            }
            'V' => {
                y = numbers[0];
                commands.push(Command::Line([x, y]));
            }
            'Q' => {
                for to in numbers.as_chunks::<4>().0 {
                    let [by_x, by_y, to_x, to_y] = *to;
                    [x, y] = [to_x, to_y];
                    commands.push(Command::Quad([by_x, by_y], [x, y]));
                }
            }
            'Z' => commands.push(Command::Close),
            _ => panic!("an outline has a {command}"),
        }
    }
    commands
}

pub fn number(text: &str) -> f32 {
    text.parse().expect("an outline's numbers are plain")
}
