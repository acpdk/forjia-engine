use forja_schema::{Menu, Text};

/// Heights of a line between two entries.
const LINE: f32 = 1.4;
/// Lines between the title and the first entry.
const TITLE_LINES: f32 = 1.5;

/// The texts that show a menu, one for each line.
pub(crate) fn lines_of(menu: &Menu, chosen: usize) -> Vec<Text> {
    let [_, share] = menu.place.shares();
    let title = if menu.title.is_some() { TITLE_LINES } else { 0.0 };
    let last = title + menu.entries.len().saturating_sub(1) as f32;
    let line = |at: f32, text: &str, color| {
        // Offsets go towards the middle, so those of the bottom count from the last line.
        let lines = if share == 1.0 { last - at } else { at - last * share };
        let [across, down] = menu.offset;
        Text {
            text: text.to_string(),
            font: menu.font.clone(),
            place: menu.place,
            offset: [across, down + lines * menu.size * LINE],
            size: menu.size,
            color,
            outline: menu.outline,
        }
    };
    let entries = menu.entries.iter().enumerate().map(|(index, entry)| {
        let color = if index == chosen { menu.chosen_color } else { menu.color };
        line(title + index as f32, &entry.text, color)
    });
    menu.title.iter().map(|title| line(0.0, title, menu.color)).chain(entries).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use forja_schema::TextPlace;
    use serde_json::json;

    #[test]
    fn the_lines_of_a_menu_go_down_from_any_place() {
        let menu: Menu =
            serde_json::from_value(json!({"font": "sans", "size": 0.1, "title": "Rest",
            "offset": [0, 0.05], "entries": [
                {"name": "on", "text": "Go on"}, {"name": "off", "text": "Leave"}]}))
            .unwrap();
        for (place, expected) in [
            (TextPlace::TopLeft, [0.05, 0.26, 0.4]),
            (TextPlace::Middle, [-0.125, 0.085, 0.225]),
            // From the bottom, so the first is the highest.
            (TextPlace::Bottom, [0.4, 0.19, 0.05]),
        ] {
            let lines = lines_of(&Menu { place, ..menu.clone() }, 1);
            for (line, expected) in lines.iter().zip(expected) {
                assert!((line.offset[1] - expected).abs() < 1e-6, "{place:?} {:?}", line.offset);
            }
            let colors: Vec<_> = lines.iter().map(|line| line.color).collect();
            assert_eq!(colors, [menu.color, menu.color, menu.chosen_color]);
        }
    }
}
