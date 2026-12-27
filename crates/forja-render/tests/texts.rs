//! Letters over the picture.
//!
//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_assets::Font;
use forja_render::{Art, Frame, Image, RenderError, Renderer};
use forja_schema::{Camera, Pixels, Projection, Text, TextPlace};

#[path = "../../forja-assets/tests/letters/mod.rs"]
mod letters;

const RED: [u8; 3] = [255, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];
const GREEN: [u8; 3] = [0, 255, 0];

fn art() -> Art {
    let fonts = [("font".to_string(), Font::read(letters::letters()).unwrap())].into();
    Art { fonts, ..Art::default() }
}

/// Red letters.
fn text(text: &str, place: TextPlace, size: f32) -> Text {
    Text {
        text: text.to_string(),
        font: "font".to_string(),
        place,
        offset: [0.0; 2],
        size,
        color: [1.0, 0.0, 0.0],
        outline: None,
    }
}

/// On blue.
fn frame(texts: Vec<Text>) -> Frame {
    let projection = Projection::Orthographic { height: 1.0 };
    let camera = Camera { position: [0.0; 3], target: [0.0, 0.0, -1.0], projection };
    Frame { texts, ..Frame::new(camera, [0.0, 0.0, 1.0]) }
}

fn draw(art: &Art, texts: Vec<Text>, size: (u32, u32)) -> Image {
    let mut renderer = Renderer::new().unwrap();
    renderer.load(art).unwrap();
    renderer.render(&frame(texts), size.0, size.1).unwrap()
}

fn pixel(image: &Image, x: f32, y: f32) -> [u8; 3] {
    let start = (y as usize * image.width as usize + x as usize) * 4;
    image.rgba[start..start + 3].try_into().unwrap()
}

#[test]
fn a_letter_is_sharp_and_in_its_place_at_any_size() {
    for size in [40.0, 100.0, 390.0] {
        let image = draw(&art(), vec![text("o", TextPlace::TopLeft, size / 400.0)], (600, 400));
        let at = |x: f32, y: f32| pixel(&image, x * size, y * size);
        // Three pixels, or less for a small letter, from each side of an edge.
        let near = (3.0 / size).min(0.03);
        for (x, y) in [(0.05, 0.6), (0.35, 0.6), (0.25, 0.4), (0.25, 0.7)] {
            let (dx, dy) = if y == 0.6 { (near, 0.0) } else { (0.0, near) };
            assert_eq!(at(x + dx, y + dy), RED, "{size}: {x} {y}");
            assert_eq!(at(x - dx, y - dy), BLUE, "{size}: {x} {y}");
        }
    }
}

#[test]
fn a_text_is_beside_its_place_and_its_lines_too() {
    // The letters are 100 pixels tall and 50 wide; the lines are 110 from each other.
    let middle_of = |image: &Image| {
        let red = (0..image.width * image.height).filter(|index| {
            let (x, y) = (index % image.width, index / image.width);
            pixel(image, x as f32, y as f32) == RED
        });
        let red: Vec<_> = red.map(|index| (index % image.width, index / image.width)).collect();
        let ends = |of: fn(&(u32, u32)) -> u32| {
            (red.iter().map(of).min().unwrap(), red.iter().map(of).max().unwrap())
        };
        let ((left, right), (top, bottom)) = (ends(|it| it.0), ends(|it| it.1));
        [(left + right).div_ceil(2), (top + bottom).div_ceil(2)]
    };
    // The middle of the square of `o` is 25 to the right and 60 down from the corner of its line.
    for (place, x, y) in [
        (TextPlace::TopLeft, 25 + 20, 60 + 40),
        (TextPlace::Top, 300 + 20, 60 + 40),
        (TextPlace::Right, 600 - 25 - 20, 200 + 10 + 40),
        (TextPlace::BottomRight, 600 - 25 - 20, 400 - 40 - 40),
    ] {
        let one = Text { offset: [0.05, 0.1], ..text("o", place, 0.25) };
        let [found_x, found_y] = middle_of(&draw(&art(), vec![one], (600, 400)));
        assert!(
            found_x.abs_diff(x) <= 1 && found_y.abs_diff(y) <= 1,
            "{place:?} {found_x} {found_y}"
        );
    }
    // The second line is shorter, and ends where the first one does.
    let two = draw(&art(), vec![text("ooo\no", TextPlace::BottomRight, 0.25)], (600, 400));
    let [first, second] = [400.0 - 210.0, 400.0 - 100.0].map(|top| top + 45.0);
    assert_eq!(pixel(&two, 600.0 - 140.0, first), RED);
    assert_eq!(pixel(&two, 600.0 - 140.0, second), BLUE);
    assert_eq!(pixel(&two, 600.0 - 40.0, second), RED);
}

#[test]
fn an_outline_goes_around_the_letters_and_the_last_text_is_on_top() {
    let outlined = Text { outline: Some([0.0, 1.0, 0.0]), ..text("oo", TextPlace::TopLeft, 1.0) };
    let image = draw(&art(), vec![outlined.clone()], (800, 400));
    // Its first square starts at 20 and the line is 20 wide.
    let across = [10.0, 30.0, 100.0, 190.0].map(|x| pixel(&image, x, 240.0));
    assert_eq!(across, [GREEN, RED, BLUE, GREEN]);
    let over = Text { color: [0.0, 1.0, 0.0], ..text("o", TextPlace::TopLeft, 1.0) };
    let image = draw(&art(), vec![outlined, over], (800, 400));
    assert_eq!(pixel(&image, 30.0, 240.0), GREEN);
}

#[test]
fn in_pixel_art_no_pixel_of_a_letter_is_half_covered() {
    let pixels = Pixels { width: 96, height: 64, palette: Vec::new() };
    let art = Art { pixels: Some(pixels), ..art() };
    let text = Text { offset: [0.013, 0.027], ..text("oO+", TextPlace::TopLeft, 0.37) };
    let image = draw(&art, vec![text], (96, 64));
    let count = |color: [u8; 3]| image.rgba.chunks(4).filter(|it| it[..3] == color).count();
    assert!(count(RED) > 100);
    assert_eq!(count(RED) + count(BLUE), 96 * 64);
}

#[test]
fn letters_that_come_later_do_not_change_the_others() {
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&art()).unwrap();
    let render = |letters: &str, size: f32| {
        let text = text(letters, TextPlace::Left, size);
        renderer.render(&frame(vec![text]), 300, 100).unwrap()
    };
    let sizes = [0.13, 0.2, 0.37, 0.61, 0.83];
    let first = sizes.map(|size| render("o+", size));
    // More than fit in the texture, a part in each picture.
    for start in [0x4e00_u32, 0x5000, 0x5200] {
        let many: String = (start..start + 500).filter_map(char::from_u32).collect();
        render(&many, 0.2);
    }
    // Not even by the rounding of the card: the letters are now at another place of the texture.
    assert!(sizes.map(|size| render("o+", size)) == first);
}

#[test]
fn a_picture_with_too_many_letters_is_refused_and_an_unknown_font_is_not() {
    let mut renderer = Renderer::new().unwrap();
    let render = |letters: String, font: &str| {
        let text = Text { font: font.to_string(), ..text(&letters, TextPlace::Left, 0.2) };
        renderer.render(&frame(vec![text]), 100, 100)
    };
    // Without fonts there are no letters.
    assert_eq!(pixel(&render("o".to_string(), "font").unwrap(), 5.0, 50.0), BLUE);
    assert!(matches!(render("o".repeat(20_000), "font"), Err(RenderError::TooManyLetters)));
    renderer.load(&art()).unwrap();
    let render = |letters: String, font: &str| {
        let text = Text { font: font.to_string(), ..text(&letters, TextPlace::Left, 0.9) };
        renderer.render(&frame(vec![text]), 100, 100)
    };
    let different = (0x4e00_u32..0x5100).filter_map(char::from_u32).collect();
    assert!(matches!(render(different, "font"), Err(RenderError::TooManyLetters)));
    // The first font takes the place of one that is not there.
    let image = render("o".to_string(), "other").unwrap();
    assert!(image.rgba.chunks(4).any(|it| it[..3] == RED));
}

#[test]
fn a_tiny_letter_does_not_show_its_square() {
    let outlined = Text { outline: Some([1.0, 0.0, 0.0]), ..text("+", TextPlace::Middle, 0.06) };
    let image = draw(&art(), vec![outlined], (100, 100));
    let near = image.rgba.chunks(4).filter(|it| it[..3] != BLUE).count();
    // The cross is 4 pixels wide.
    assert!((5..30).contains(&near), "{near}");
}
