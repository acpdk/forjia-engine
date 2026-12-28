use std::collections::BTreeMap;

use forja_assets::Font;
use forja_core::{Game, World};
use forja_platform::{Pointed, WindowBox};
use forja_render::{Panel, place_in_window};
use forja_schema::{Area, InputFrame, Menu, MenuCover, Pixels, Text};
use serde::Serialize;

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
        MenuCover::Lines => Some(grown(lines_area(menu, fonts), [MARGIN * menu.size; 2])),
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

/// The same box with these margins more to the left and right, and above and below.
fn grown(mut area: Area, margins: [f32; 2]) -> Area {
    let shares = area.place.shares();
    for (((offset, side), share), margin) in
        area.offset.iter_mut().zip(&mut area.size).zip(shares).zip(margins)
    {
        // In the middle it grows to both sides without moving.
        *offset -= margin * (share * 2.0 - 1.0).abs();
        *side += margin * 2.0;
    }
    area
}

/// What of the art of a level says where its menus are.
pub(crate) struct MenuArt {
    pub(crate) fonts: BTreeMap<String, Font>,
    pub(crate) pixels: Option<Pixels>,
}

/// The menu that is open, and the number of the entry that would be chosen now.
pub(crate) fn open_menu<S: Serialize>(world: &World<S>) -> Option<(&Menu, usize)> {
    let (name, entry) = world.open_menu_entry()?;
    Some((world.menus.get(name)?, entry))
}

/// The boxes of a window of `size` pixels in which the player points at each entry of the open menu.
pub(crate) fn boxes_of<S: Serialize>(
    world: &World<S>,
    art: &MenuArt,
    size: (u32, u32),
) -> Vec<WindowBox> {
    let picture = art.pixels.as_ref().map_or(size, |it| (it.width, it.height));
    let ([left, top], scale) = place_in_window(picture, size);
    let (picture, [width, height]) = (numbers(picture), numbers(size));
    let share = |[x, y]: [f32; 2]| {
        [(left as f32 + x * scale as f32) / width, (top as f32 + y * scale as f32) / height]
    };
    let rows = open_menu(world).into_iter().flat_map(|(menu, _)| rows_of(menu, &art.fonts));
    let boxes = rows.map(|row| {
        let [[x, y], [width, height]] = row.pixels(picture);
        WindowBox { from: share([x, y]), to: share([x + width, y + height]) }
    });
    boxes.collect()
}

fn numbers((width, height): (u32, u32)) -> [f32; 2] {
    [width as f32, height as f32]
}

/// The box of each entry: as wide as the widest line, and up to the middle of the way to the next.
fn rows_of(menu: &Menu, fonts: &BTreeMap<String, Font>) -> Vec<Area> {
    let [width, _] = lines_area(menu, fonts).size;
    let lines = lines_of(menu, 0).into_iter().skip(usize::from(menu.title.is_some()));
    let margins = [MARGIN, (LINE - 1.0) / 2.0].map(|margin| margin * menu.size);
    let row =
        |line: Text| Area { place: line.place, offset: line.offset, size: [width, line.size] };
    lines.map(|line| grown(row(line), margins)).collect()
}

/// Puts in `input` what the player points at, among the boxes of [`boxes_of`].
pub(crate) fn point<G: Game>(input: &mut InputFrame, world: &World<G::State>, pointed: Pointed) {
    let entry = open_menu(world).zip(pointed.at).and_then(|((menu, _), at)| menu.entries.get(at));
    input.menu_entry = entry.map(|entry| entry.name.clone());
    if let Some(controls) = G::MENU_CONTROLS.filter(|_| pointed.is_chosen && entry.is_some()) {
        let accept = G::ACTIONS.iter().find(|(_, action)| *action == controls.accept);
        input.actions.extend(accept.map(|(name, _)| name.to_string()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::tests::Opener;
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

    #[test]
    fn each_entry_is_pointed_at_where_the_window_shows_it() {
        let scene = json!({"format": 1, "seed": 1, "background": [0, 0, 0], "entities": [],
            "camera": {"position": [0, 1, 1], "target": [0, 0, 0],
                "projection": {"kind": "orthographic", "height": 1}},
            "fonts": {"f": "f.ttf"}, "menus": {"start": {"font": "f", "size": 0.1,
                "title": "ooooo", "place": "top_left", "offset": [0.1, 0.1], "entries": [
                    {"name": "on", "text": "o"}, {"name": "off", "text": "oooo"}]}}});
        let scene = forja_schema::parse_scene(&scene.to_string()).unwrap();
        let still = forja_schema::InputLog { format: 1, ticks: 1, spans: Vec::new() };
        let mut replay = forja_core::Replay::new(&Opener, &scene, &still);
        let font = Font::read(crate::letters::letters()).unwrap();
        let mut art = MenuArt { fonts: [("f".to_string(), font)].into(), pixels: None };
        assert_eq!(boxes_of(replay.world(), &art, (200, 100)), [], "no menu is open");
        replay.step();

        // Lines of 10 pixels every 14; the title goes before them, a line and a half apart.
        let expected = |start: [f32; 2], scale: f32, window: [f32; 2]| {
            [29.0, 43.0].map(|top| {
                let place = |x: f32, y: f32| {
                    [(start[0] + x * scale) / window[0], (start[1] + y * scale) / window[1]]
                };
                WindowBox { from: place(5.0, top), to: place(40.0, top + 14.0) }
            })
        };
        let is_near = |found: Vec<WindowBox>, expected: [WindowBox; 2]| {
            assert_eq!(found.len(), 2);
            for (found, expected) in found.iter().zip(expected) {
                let sides = |it: &WindowBox| [it.from, it.to].concat();
                let pairs = sides(found).into_iter().zip(sides(&expected));
                let far = pairs.filter(|(found, expected)| (found - expected).abs() > 1e-4);
                assert_eq!(far.count(), 0, "{found:?} {expected:?}");
            }
        };
        is_near(
            boxes_of(replay.world(), &art, (200, 100)),
            expected([0.0, 0.0], 1.0, [200.0, 100.0]),
        );
        // The small picture is seen three times larger, in the middle of the window.
        art.pixels = Some(Pixels { width: 200, height: 100, palette: Vec::new() });
        is_near(
            boxes_of(replay.world(), &art, (700, 320)),
            expected([50.0, 10.0], 3.0, [700.0, 320.0]),
        );

        let frame = |at, is_chosen| {
            let mut input = InputFrame::default();
            point::<Opener>(&mut input, replay.world(), Pointed { at, is_chosen });
            (input.menu_entry, input.actions.into_iter().collect::<Vec<_>>())
        };
        assert_eq!(frame(None, false), (None, vec![]));
        assert_eq!(frame(Some(1), false), (Some("off".to_string()), vec![]));
        assert_eq!(frame(Some(0), true), (Some("on".to_string()), vec!["yes".to_string()]));
        assert_eq!(frame(Some(2), true), (None, vec![]), "there is no such entry");
    }
}
