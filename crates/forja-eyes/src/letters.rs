use forja_render::Image;

/// Five columns of seven dots; the lowest bit of each row is the right one.
fn dots(letter: char) -> [u8; 7] {
    match letter {
        'a' => [0, 0, 14, 1, 15, 17, 15],
        'b' => [16, 16, 30, 17, 17, 17, 30],
        'c' => [0, 0, 14, 16, 16, 17, 14],
        'd' => [1, 1, 15, 17, 17, 17, 15],
        'e' => [0, 0, 14, 17, 31, 16, 14],
        'f' => [6, 9, 8, 28, 8, 8, 8],
        'g' => [0, 15, 17, 17, 15, 1, 14],
        'h' => [16, 16, 22, 25, 17, 17, 17],
        'i' => [4, 0, 12, 4, 4, 4, 14],
        'j' => [2, 0, 6, 2, 2, 18, 12],
        'k' => [16, 16, 18, 20, 24, 20, 18],
        'l' => [12, 4, 4, 4, 4, 4, 14],
        'm' => [0, 0, 26, 21, 21, 17, 17],
        'n' => [0, 0, 22, 25, 17, 17, 17],
        'o' => [0, 0, 14, 17, 17, 17, 14],
        'p' => [0, 0, 30, 17, 30, 16, 16],
        'q' => [0, 0, 13, 19, 15, 1, 1],
        'r' => [0, 0, 22, 25, 16, 16, 16],
        's' => [0, 0, 14, 16, 14, 1, 30],
        't' => [8, 8, 28, 8, 8, 9, 6],
        'u' => [0, 0, 17, 17, 17, 19, 13],
        'v' => [0, 0, 17, 17, 17, 10, 4],
        'w' => [0, 0, 17, 17, 21, 21, 10],
        'x' => [0, 0, 17, 10, 4, 10, 17],
        'y' => [0, 0, 17, 17, 15, 1, 14],
        'z' => [0, 0, 31, 2, 4, 8, 31],
        '0' => [14, 17, 19, 21, 25, 17, 14],
        '1' => [4, 12, 4, 4, 4, 4, 14],
        '2' => [14, 17, 1, 2, 4, 8, 31],
        '3' => [31, 2, 4, 2, 1, 17, 14],
        '4' => [2, 6, 10, 18, 31, 2, 2],
        '5' => [31, 16, 30, 1, 1, 17, 14],
        '6' => [6, 8, 16, 30, 17, 17, 14],
        '7' => [31, 1, 2, 4, 8, 8, 8],
        '8' => [14, 17, 17, 14, 17, 17, 14],
        '9' => [14, 17, 17, 15, 1, 2, 12],
        '_' => [0, 0, 0, 0, 0, 0, 31],
        '-' => [0, 0, 0, 31, 0, 0, 0],
        '.' => [0, 0, 0, 0, 0, 12, 12],
        ':' => [0, 12, 12, 0, 12, 12, 0],
        '+' => [0, 4, 4, 31, 4, 4, 0],
        _ => [0; 7],
    }
}

pub(crate) fn dot(image: &mut Image, x: i32, y: i32, color: [u8; 3]) {
    if x >= 0 && y >= 0 && x < image.width as i32 && y < image.height as i32 {
        let at = (y as usize * image.width as usize + x as usize) * 4;
        image.rgba[at..at + 3].copy_from_slice(&color);
    }
}

/// Writes a text whose upper left corner is at `x`, `y`, each letter 12 pixels wide and 14 high.
pub(crate) fn write(image: &mut Image, (x, y): (i32, i32), text: &str, color: [u8; 3]) {
    for (index, letter) in text.chars().enumerate() {
        for (row, bits) in dots(letter.to_ascii_lowercase()).into_iter().enumerate() {
            for column in (0..5).filter(|it| bits & (16 >> it) != 0) {
                for (a, b) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let left = x + index as i32 * 12;
                    dot(image, left + column * 2 + a, y + row as i32 * 2 + b, color);
                }
            }
        }
    }
}

/// A frame of 3 pixels.
pub(crate) fn frame(image: &mut Image, [left, top, right, bottom]: [i32; 4], color: [u8; 3]) {
    for n in 0..3 {
        for x in left - n..=right + n {
            dot(image, x, top - n, color);
            dot(image, x, bottom + n, color);
        }
        for y in top - n..=bottom + n {
            dot(image, left - n, y, color);
            dot(image, right + n, y, color);
        }
    }
}
