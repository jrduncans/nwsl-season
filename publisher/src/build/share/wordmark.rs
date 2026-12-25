//! The site's wordmark, from the outlines in the header's SVG, which
//! `scripts/brand_mark.py` draws.

use super::canvas::{Canvas, Ink, Shape, number};

/// How wide the mark is, in its own units.
pub const WIDTH: f32 = 115.0;

/// Draws the mark with its top left corner at a point.
pub fn draw(canvas: &mut Canvas, origin: [f32; 2], scale: f32) {
    for (class, ink) in [("letters", Ink::White), ("tagline", Ink::Mist)] {
        let mut shape = Shape::new(origin, [scale, scale]);
        shape.trace(attribute(class, "d"));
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
