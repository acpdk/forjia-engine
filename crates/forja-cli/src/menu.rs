use std::collections::BTreeMap;

use forja_assets::Font;
use forja_render::Panel;
use forja_schema::{Area, Menu, MenuCover, Text};

/// Heights of a line between two entries.
const LINE: f32 = 1.4;
/// Lines between the title and the first entry.
const TITLE_LINES: f32 = 1.5;
/// Lines from the letters to the edge of the background.
const MARGIN: f32 = 0.5;

/// The texts that show a menu, one for each line.
pub(crate) fn lines_of(menu: &Menu, chosen: usize) -> Vec<Text> {
    let [_, share] = menu.place.shares();
    let (title, last) = (first_line(menu), last_line(menu));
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

fn first_line(menu: &Menu) -> f32 {
    if menu.title.is_some() { TITLE_LINES } else { 0.0 }
}

fn last_line(menu: &Menu) -> f32 {
    first_line(menu) + menu.entries.len().saturating_sub(1) as f32
}

/// The background of a menu.
pub(crate) fn panel_of(menu: &Menu, fonts: &BTreeMap<String, Font>) -> Option<Panel> {
    let background = menu.background.as_ref()?;
    let area = match background.covers {
        MenuCover::Lines => Some(grown(lines_area(menu, fonts), MARGIN * menu.size)),
        MenuCover::Picture => None,
    };
    Some(Panel { area, color: background.color, opacity: background.opacity })
}

/// The box around every line of a menu.
fn lines_area(menu: &Menu, fonts: &BTreeMap<String, Font>) -> Area {
    // As the letters are drawn: without its font, with the first one.
    let font = fonts.get(&menu.font).or_else(|| fonts.values().next());
    let widths = menu.texts().map(|(_, text)| font.map_or(0.0, |font| font.width(text)));
    let size = [widths.fold(0.0, f32::max), last_line(menu) * LINE + 1.0];
    Area { place: menu.place, offset: menu.offset, size: size.map(|side| side * menu.size) }
}

/// The same box with `margin` more on each side.
fn grown(area: Area, margin: f32) -> Area {
    let (shares, size) = (area.place.shares(), area.size.map(|side| side + margin * 2.0));
    let mut offset = area.offset;
    for (offset, share) in offset.iter_mut().zip(shares) {
        // In the middle it grows to both sides without moving.
        *offset -= margin * (share * 2.0 - 1.0).abs();
    }
    Area { offset, size, ..area }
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

    #[test]
    fn a_background_goes_around_the_lines_from_any_place() {
        let menu: Menu = serde_json::from_value(json!({"font": "f", "size": 0.1,
            "offset": [0.2, 0.1], "background": {"color": [0, 0, 0]}, "entries": [
                {"name": "on", "text": "o"}, {"name": "off", "text": "oooo"}]}))
        .unwrap();
        let font = Font::read(crate::letters::letters()).unwrap();
        let fonts = [("f".to_string(), font)].into();
        // Two lines of 10 pixels with 14 between their starts; the widest has 4 letters of 5.
        for (place, corner) in [
            (TextPlace::TopLeft, [20.0, 10.0]),
            (TextPlace::Middle, [100.0 + 20.0 - 10.0, 50.0 + 10.0 - 12.0]),
            (TextPlace::BottomRight, [200.0 - 20.0 - 20.0, 100.0 - 10.0 - 24.0]),
        ] {
            let panel = panel_of(&Menu { place, ..menu.clone() }, &fonts).unwrap();
            let [found, size] = panel.area.unwrap().pixels([200.0, 100.0]);
            let expected = [corner.map(|at| at - 5.0), [30.0, 34.0]].concat();
            for (found, expected) in [found, size].concat().iter().zip(expected) {
                assert!((found - expected).abs() < 1e-3, "{place:?} {found} {expected}");
            }
        }
        let mut whole = menu;
        whole.background.as_mut().unwrap().covers = MenuCover::Picture;
        assert!(panel_of(&whole, &fonts).unwrap().area.is_none());
    }
}
