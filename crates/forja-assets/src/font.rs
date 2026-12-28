use std::path::Path;

use glam::Vec2;
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, MetadataProvider};

use crate::AssetError;

/// Pixels of each side of the picture of a letter.
pub const LETTER_SIDE: u32 = 128;
/// Empty room around a letter, in heights of a line. It is also the furthest distance that its
/// picture tells.
const ROOM: f32 = 0.1;
/// Longest straight piece of an outline, in heights of a line.
const LONGEST_PIECE: f32 = 0.05;
/// Most pieces of an outline, so that a letter never takes long.
const MAX_PIECES: usize = 4_000;
/// How far from a piece its two sides are looked at, in heights of a line.
const BESIDE: f32 = 0.001;
const MAX_CURVE_PIECES: u16 = 16;

/// A TrueType or OpenType font. A variable one has its usual shape.
///
/// Every length is in heights of a line, from the top of its tallest letters to the bottom of the
/// lowest.
#[derive(Clone, Debug)]
pub struct Font {
    bytes: Vec<u8>,
    /// From the base of the letters to the top of a line, in the units of the file.
    ascent: f32,
    /// Units of the file in the height of a line.
    height: f32,
    step: f32,
}

/// A letter of a font, whatever its size.
#[derive(Clone, Debug)]
pub struct Letter {
    /// From its start to the start of the next one.
    pub advance: f32,
    /// Its picture. Nothing for a space.
    pub picture: Option<LetterPicture>,
}

/// How far each place is from the edge of a letter, so that it is sharp at any size.
#[derive(Clone, Debug)]
pub struct LetterPicture {
    /// The upper left corner, to the right and down from the start of the letter at the top of the
    /// line.
    pub corner: [f32; 2],
    /// Its width and height.
    pub side: f32,
    /// [`LETTER_SIDE`] rows of as many distances, positive inside.
    pub distances: Vec<f32>,
}

impl LetterPicture {
    /// The furthest distance that it tells.
    pub const REACH: f32 = ROOM;
}

impl Font {
    /// Reads `file`, whose path is relative to `folder`, uses `/` and does not leave it.
    ///
    /// # Errors
    /// When the file cannot be read or is not a font with outlines.
    pub fn load(folder: &Path, file: &str) -> Result<Self, AssetError> {
        Self::read(crate::source::read(folder, file)?)
    }

    /// Reads the bytes of a file.
    ///
    /// # Errors
    /// When they are not a font with outlines.
    pub fn read(bytes: Vec<u8>) -> Result<Self, AssetError> {
        let refuse = |what| {
            AssetError::new(what, "Use a `.ttf` or `.otf` file with outlines, not a bitmap font.")
        };
        let font = FontRef::new(&bytes)
            .map_err(|error| refuse(format!("the file is not a font: {error}")))?;
        let metrics = font.metrics(Size::unscaled(), LocationRef::default());
        let height = metrics.ascent - metrics.descent;
        if !(height.is_finite() && height > 0.0) {
            return Err(refuse("the font does not say how tall its lines are".to_string()));
        }
        if font.outline_glyphs().format().is_none() {
            return Err(refuse("the font has no outlines".to_string()));
        }
        let gap = if metrics.leading > 0.0 { metrics.leading } else { 0.0 };
        let (ascent, step) = (metrics.ascent, 1.0 + gap / height);
        Ok(Self { bytes, ascent, height, step })
    }

    /// From the top of a line to the top of the next one.
    pub fn line_step(&self) -> f32 {
        self.step
    }

    /// Whether the font has `letter`.
    pub fn has(&self, letter: char) -> bool {
        FontRef::new(&self.bytes).is_ok_and(|font| font.charmap().map(letter).is_some())
    }

    /// From the start of a line of letters to its end.
    pub fn width(&self, line: &str) -> f32 {
        let Ok(font) = FontRef::new(&self.bytes) else { return 0.0 };
        let (letters, widths) =
            (font.charmap(), font.glyph_metrics(Size::unscaled(), LocationRef::default()));
        let glyphs = line.chars().map(|letter| letters.map(letter).unwrap_or_default());
        let advances = glyphs.map(|it| widths.advance_width(it).unwrap_or_default() / self.height);
        advances.sum()
    }

    /// Draws `letter`, or the box with which the font shows that it does not have it.
    pub fn letter(&self, letter: char) -> Letter {
        let nothing = Letter { advance: 0.0, picture: None };
        let Ok(font) = FontRef::new(&self.bytes) else { return nothing };
        let glyph = font.charmap().map(letter).unwrap_or_default();
        let widths = font.glyph_metrics(Size::unscaled(), LocationRef::default());
        let advance = widths.advance_width(glyph).unwrap_or_default() / self.height;
        let mut pen = Pen { font: self, pieces: Vec::new(), start: Vec2::ZERO, at: Vec2::ZERO };
        if let Some(outline) = font.outline_glyphs().get(glyph) {
            let settings = DrawSettings::unhinted(Size::unscaled(), LocationRef::default());
            if outline.draw(settings, &mut pen).is_err() {
                return Letter { advance, picture: None };
            }
        }
        Letter { advance, picture: picture_of(&pen.pieces) }
    }
}

/// A straight piece of an outline.
#[derive(Clone, Copy)]
struct Piece {
    from: Vec2,
    to: Vec2,
}

/// Cuts the outline that it is told in straight pieces.
struct Pen<'a> {
    font: &'a Font,
    pieces: Vec<Piece>,
    start: Vec2,
    at: Vec2,
}

impl Pen<'_> {
    fn place(&self, x: f32, y: f32) -> Vec2 {
        Vec2::new(x, self.font.ascent - y) / self.font.height
    }

    fn go(&mut self, to: Vec2) {
        let from = std::mem::replace(&mut self.at, to);
        let pieces = (from.distance(to) / LONGEST_PIECE).ceil().clamp(1.0, MAX_PIECES as f32);
        let mut last = from;
        for index in 1..=pieces as usize {
            let next =
                if index as f32 >= pieces { to } else { from.lerp(to, index as f32 / pieces) };
            // One too many tells that there were more.
            if last != next && self.pieces.len() <= MAX_PIECES {
                self.pieces.push(Piece { from: last, to: next });
            }
            last = next;
        }
    }

    fn curve(&mut self, place: impl Fn(f32) -> Vec2) {
        for index in 1..=MAX_CURVE_PIECES {
            self.go(place(f32::from(index) / f32::from(MAX_CURVE_PIECES)));
        }
    }
}

impl OutlinePen for Pen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.at = self.place(x, y);
        self.start = self.at;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.go(self.place(x, y));
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (a, b, c) = (self.at, self.place(x1, y1), self.place(x, y));
        self.curve(|t| a.lerp(b, t).lerp(b.lerp(c, t), t));
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (a, b, c, d) = (self.at, self.place(x1, y1), self.place(x2, y2), self.place(x, y));
        self.curve(|t| {
            let middle = b.lerp(c, t);
            a.lerp(b, t).lerp(middle, t).lerp(middle.lerp(c.lerp(d, t), t), t)
        });
    }

    fn close(&mut self) {
        self.go(self.start);
    }
}

/// Nothing without pieces, or with too many or in impossible places.
fn picture_of(pieces: &[Piece]) -> Option<LetterPicture> {
    let ends = || pieces.iter().flat_map(|it| [it.from, it.to]);
    if pieces.is_empty() || pieces.len() > MAX_PIECES || !ends().all(Vec2::is_finite) {
        return None;
    }
    let least = ends().fold(Vec2::INFINITY, Vec2::min);
    let most = ends().fold(Vec2::NEG_INFINITY, Vec2::max);
    let side = (most - least).max_element() + ROOM * 2.0;
    let corner = (least + most - side) / 2.0;
    // Parts of a letter may overlap: what is inside of the whole is not an edge.
    let edges: Vec<Piece> = pieces.iter().copied().filter(|it| is_edge(pieces, *it)).collect();
    let pixel = side / LETTER_SIDE as f32;
    let place = |column, row| corner + (Vec2::new(column as f32, row as f32) + 0.5) * pixel;
    let places = (0..LETTER_SIDE).flat_map(|row| (0..LETTER_SIDE).map(move |x| place(x, row)));
    let distances = places.map(|place| {
        let nearest = edges.iter().map(|it| distance(*it, place)).fold(ROOM, f32::min);
        if is_inside(pieces, place) { nearest } else { -nearest }
    });
    Some(LetterPicture { corner: corner.to_array(), side, distances: distances.collect() })
}

fn is_edge(pieces: &[Piece], piece: Piece) -> bool {
    let middle = (piece.from + piece.to) / 2.0;
    let beside = (piece.to - piece.from).normalize_or_zero().perp() * BESIDE;
    is_inside(pieces, middle + beside) != is_inside(pieces, middle - beside)
}

/// Whether the outlines go around `place`, counting the turns to each side.
fn is_inside(pieces: &[Piece], place: Vec2) -> bool {
    let turns = pieces.iter().map(|piece| {
        let is_down = piece.to.y > place.y;
        if (piece.from.y > place.y) == is_down {
            return 0;
        }
        let along = (place.y - piece.from.y) / (piece.to.y - piece.from.y);
        let crossed = piece.from.x + (piece.to.x - piece.from.x) * along > place.x;
        if crossed { if is_down { 1 } else { -1 } } else { 0 }
    });
    turns.fold(0_i32, i32::saturating_add) != 0
}

fn distance(piece: Piece, place: Vec2) -> f32 {
    let along = piece.to - piece.from;
    let share = (place - piece.from).dot(along) / along.length_squared().max(f32::MIN_POSITIVE);
    place.distance(piece.from + along * share.clamp(0.0, 1.0))
}

#[cfg(test)]
#[path = "../tests/letters/mod.rs"]
mod letters;

#[cfg(test)]
mod tests {
    use super::letters::letters;
    use super::*;

    fn font() -> Font {
        Font::read(letters()).unwrap()
    }

    /// The distance to the edge at a place of the line.
    #[allow(clippy::arithmetic_side_effects)]
    fn at(letter: &Letter, x: f32, y: f32) -> f32 {
        let picture = letter.picture.as_ref().unwrap();
        let [left, top] = picture.corner;
        let pixel =
            |at: f32, from: f32| ((at - from) / picture.side * LETTER_SIDE as f32).floor() as usize;
        let index = pixel(y, top) * LETTER_SIDE as usize + pixel(x, left);
        picture.distances[index]
    }

    #[test]
    fn a_letter_tells_how_far_its_edge_is() {
        let near = |found: f32, expected: f32| assert!((found - expected).abs() < 0.012, "{found}");
        let square = font().letter('o');
        near(square.advance, 0.5);
        // From 0.05 to 0.45 across, on the base; its hole is in the middle.
        near(at(&square, 0.1, 0.6), 0.05);
        near(at(&square, 0.02, 0.6), -0.03);
        near(at(&square, 0.25, 0.6), -0.1);
        near(at(&square, 0.25, 0.75), 0.05);
        near(at(&square, 0.25, 0.83), -0.03);
        let wheel = font().letter('O');
        // Its middle is at 0.3, 0.5, and its radius is 0.3.
        for (x, y) in [(0.0, -1.0), (0.6, 0.8), (-0.8, 0.6)] {
            near(at(&wheel, 0.3 + x * 0.25, 0.5 + y * 0.25), 0.05);
        }
    }

    #[test]
    fn parts_of_a_letter_that_overlap_have_no_edge_inside() {
        let cross = font().letter('+');
        // The bars cross at 0.3, 0.5; without the edges of each bar the nearest is a corner.
        let middle = at(&cross, 0.3, 0.5);
        assert!((middle - 0.0707).abs() < 0.012, "{middle}");
        assert!(at(&cross, 0.3, 0.42) > 0.035);
    }

    #[test]
    fn a_space_has_only_a_width_and_what_is_missing_is_a_box() {
        let font = font();
        let space = font.letter(' ');
        assert!(space.picture.is_none() && space.advance == 0.25);
        // What is missing takes the room of its box.
        let line = "o +\u{4e2d}";
        let apart: f32 = line.chars().map(|letter| font.letter(letter).advance).sum();
        assert_eq!((font.width(line), font.width("")), (apart, 0.0));
        assert!(font.has('o') && !font.has('\u{4e2d}'));
        assert!(font.letter('\u{4e2d}').picture.is_some());
        assert_eq!(font.line_step(), 1.1);
    }

    #[test]
    fn what_is_not_a_font_is_refused() {
        assert!(Font::read(b"not a font".to_vec()).is_err());
        let whole = letters();
        // Cut or changed in many places, it gives an error or some letters, never a panic.
        for index in (0..whole.len()).step_by(17) {
            let mut bytes = whole.clone();
            bytes[index] ^= 0xFF;
            let changed = Font::read(bytes);
            let cut = Font::read(whole[..index].to_vec());
            for font in [changed, cut].into_iter().flatten() {
                "o+O ".chars().for_each(|letter| drop(font.letter(letter)));
            }
        }
    }
}
