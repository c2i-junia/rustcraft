//! The colours of the texts the mods show (`docs/MODS.md`): a line of the side panel or of the
//! action bar colours its parts with the tags of a fixed palette, `{ember}Braise{/} 3 - 2
//! {frost}Givre{/}`. A tag colours what follows it, up to the next tag; `{/}` goes back to the
//! colour of the line. Anything else between braces, `{0}` or `{x}`, is text.

/// A colour of the palette of the mods' texts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tint {
    Ember,
    Gold,
    Frost,
    Green,
    Red,
    Grey,
    White,
}

impl Tint {
    pub const ALL: [Tint; 7] = [
        Self::Ember,
        Self::Gold,
        Self::Frost,
        Self::Green,
        Self::Red,
        Self::Grey,
        Self::White,
    ];

    /// The name of its tag: `ember` is `{ember}`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Ember => "ember",
            Self::Gold => "gold",
            Self::Frost => "frost",
            Self::Green => "green",
            Self::Red => "red",
            Self::Grey => "grey",
            Self::White => "white",
        }
    }

    /// Its colour, in sRGB.
    pub fn rgb(self) -> [u8; 3] {
        match self {
            Self::Ember => [0xFF, 0x6A, 0x1A],
            Self::Gold => [0xFF, 0xC1, 0x4D],
            Self::Frost => [0x5F, 0xE1, 0xFF],
            Self::Green => [0x6B, 0xE0, 0x6B],
            Self::Red => [0xFF, 0x55, 0x55],
            Self::Grey => [0xA0, 0xA0, 0xA0],
            Self::White => [0xFF, 0xFF, 0xFF],
        }
    }

    fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tint| tint.name() == name)
    }
}

/// A piece of a text: a tag, or text in the colour of the tag before it.
#[derive(Debug, PartialEq)]
enum Piece<'a> {
    /// A tag: its colour, none for `{/}`.
    Tag(Option<Tint>),
    Text(&'a str),
}

/// The pieces of `text`, in order.
fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut pieces = Vec::new();
    // where the text not yet in a piece starts, and where the next tag is looked for
    let (mut start, mut search) = (0, 0);
    while let Some(open) = text[search..].find('{').map(|at| search + at) {
        let tag = text[open + 1..].find('}').and_then(|close| {
            let tint = match &text[open + 1..open + 1 + close] {
                "/" => Some(None),
                name => Tint::named(name).map(Some),
            };
            tint.map(|tint| (tint, open + close + 2))
        });
        match tag {
            Some((tint, end)) => {
                if open > start {
                    pieces.push(Piece::Text(&text[start..open]));
                }
                pieces.push(Piece::Tag(tint));
                (start, search) = (end, end);
            }
            // a brace of the text
            None => search = open + 1,
        }
    }
    if start < text.len() {
        pieces.push(Piece::Text(&text[start..]));
    }
    pieces
}

/// The parts of `text` and their colours, none for that of the line: its tags read, the empty
/// parts left out.
pub fn spans(text: &str) -> Vec<(String, Option<Tint>)> {
    let mut spans: Vec<(String, Option<Tint>)> = Vec::new();
    let mut tint = None;
    for piece in pieces(text) {
        match piece {
            Piece::Tag(next) => tint = next,
            Piece::Text(part) => match spans.last_mut() {
                Some((last, last_tint)) if *last_tint == tint => last.push_str(part),
                _ => spans.push((part.to_string(), tint)),
            },
        }
    }
    spans
}

/// `text` without its tags: what it reads.
pub fn plain(text: &str) -> String {
    spans(text).into_iter().map(|(part, _)| part).collect()
}

/// `text` cut to `max` characters of what it reads, its tags not counted and never cut.
pub fn cut_visible(text: String, max: usize) -> String {
    let mut out = String::with_capacity(text.len());
    let mut left = max;
    for piece in pieces(&text) {
        match piece {
            Piece::Tag(tint) => {
                if left == 0 {
                    break;
                }
                out.push('{');
                out.push_str(tint.map_or("/", Tint::name));
                out.push('}');
            }
            Piece::Text(part) => {
                let end = part
                    .char_indices()
                    .nth(left)
                    .map_or(part.len(), |(at, _)| at);
                out.push_str(&part[..end]);
                left -= part[..end].chars().count();
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tags_colour_what_follows_them_and_the_rest_is_text() {
        assert_eq!(
            spans("{ember}Braise{/} 3 - 2 {frost}Givre"),
            [
                ("Braise".to_string(), Some(Tint::Ember)),
                (" 3 - 2 ".to_string(), None),
                ("Givre".to_string(), Some(Tint::Frost)),
            ]
        );
        assert_eq!(spans("{0} wins {x}"), [("{0} wins {x}".to_string(), None)]);
        assert_eq!(
            spans("a{red}{gold}b{"),
            [
                ("a".to_string(), None),
                ("b{".to_string(), Some(Tint::Gold))
            ]
        );
        assert_eq!(
            spans("{a{grey}b}"),
            [
                ("{a".to_string(), None),
                ("b}".to_string(), Some(Tint::Grey))
            ]
        );
        assert!(spans("").is_empty());
        assert_eq!(plain("{ember}Braise{/} {nope}"), "Braise {nope}");
    }

    #[test]
    fn a_cut_counts_what_reads_and_keeps_the_tags_whole() {
        let text = "{ember}abc{/}def{frost}ghi".to_string();
        assert_eq!(cut_visible(text.clone(), 100), text);
        assert_eq!(cut_visible(text.clone(), 4), "{ember}abc{/}d");
        assert_eq!(cut_visible(text.clone(), 3), "{ember}abc");
        assert_eq!(cut_visible("éé{red}é".to_string(), 2), "éé");
        assert_eq!(cut_visible("{x}yz".to_string(), 2), "{x");
    }
}
