//! Escapes text in templates. It also escapes `+`, and writes quotes as numbers, as the
//! Go language's templates do: pages have always had that form, and another would
//! change many of them.

use std::fmt::{self, Write};

#[derive(Clone, Copy, Default)]
pub struct GoHtml;

impl askama::filters::Escaper for GoHtml {
    fn write_escaped_str<W: Write>(&self, mut dest: W, text: &str) -> fmt::Result {
        text.chars()
            .try_for_each(|c| self.write_escaped_char(&mut dest, c))
    }

    fn write_escaped_char<W: Write>(&self, mut dest: W, c: char) -> fmt::Result {
        match c {
            '&' => dest.write_str("&amp;"),
            '<' => dest.write_str("&lt;"),
            '>' => dest.write_str("&gt;"),
            '"' => dest.write_str("&#34;"),
            '\'' => dest.write_str("&#39;"),
            '+' => dest.write_str("&#43;"),
            _ => dest.write_char(c),
        }
    }
}
