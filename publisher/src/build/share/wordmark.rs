//! The site's wordmark, from the outlines in the header's SVG, which
//! `scripts/brand_mark.py` draws.

use ttf_parser::OutlineBuilder;

use super::canvas::{Canvas, Ink, Shape};

/// How wide the mark is, in its own units.
pub const WIDTH: f32 = 115.0;

/// Draws the mark with its top left corner at a point.
pub fn draw(canvas: &mut Canvas, origin: [f32; 2], scale: f32) {
    for (class, ink) in [("letters", Ink::White), ("tagline", Ink::Mist)] {
        let mut shape = Shape::new(origin, [scale, scale]);
        trace(attribute(class, "d"), &mut shape);
        canvas.fill(&shape, ink);
    }
    let bars = [
        ("bar-data", Ink::Teal),
        ("bar-even", Ink::Faint),
        ("bar-rest", Ink::White),
    ];
    for (class, ink) in bars {
        let [x, y, width, height] =
            ["x", "y", "width", "height"].map(|name| number(attribute(class, name)) * scale);
        let corner = [origin[0] + x, origin[1] + y];
        canvas.fill(&Shape::rectangle(corner, [width, height]), ink);
    }
}

/// An attribute of the part of the mark with a class.
fn attribute(class: &str, name: &str) -> &'static str {
    let part = super::WORDMARK.split('<');
    let mut part = part.filter(|part| part.contains(&format!("class=\"brand-{class}\"")));
    let value = part.next().and_then(|part| {
        let (_, value) = part.split_once(&format!(" {name}=\""))?;
        Some(value.split_once('"')?.0)
    });
    value.expect("the mark has each part")
}

fn number(text: &str) -> f32 {
    text.parse().expect("the mark's numbers are plain")
}

/// Follows an SVG path that has only the commands that the script writes: absolute
/// moves, lines, and quadratic curves.
fn trace(path: &str, shape: &mut Shape) {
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
                        shape.move_to(x, y);
                    } else {
                        shape.line_to(x, y);
                    }
                }
            }
            'H' => {
                x = numbers[0];
                shape.line_to(x, y);
            }
            'V' => {
                y = numbers[0];
                shape.line_to(x, y);
            }
            'Q' => {
                for to in numbers.as_chunks::<4>().0 {
                    let [by_x, by_y, to_x, to_y] = *to;
                    [x, y] = [to_x, to_y];
                    shape.quad_to(by_x, by_y, x, y);
                }
            }
            'Z' => shape.close(),
            _ => panic!("the mark has a {command} in a path"),
        }
    }
}
