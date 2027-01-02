use std::collections::BTreeMap;

use forja_schema::{Camera, RoomEcho};
use kira::Decibels;
use kira::command::CommandWriter;
use serde::{Deserialize, Serialize};

use crate::echo::{Bounce, Echo, Inside, Room};
use crate::place::{dot, ear_of, minus, right_of};

/// A room of the game: a box that may be turned.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct RoomBox<'a> {
    /// The id of its entity.
    pub name: &'a str,
    /// Its middle, in metres.
    pub position: [f32; 3],
    /// Its sides, in metres.
    pub size: [f32; 3],
    /// Where each of its sides points, with length 1.
    pub axes: [[f32; 3]; 3],
}

/// The rooms with echo, and which one the player is in.
pub(crate) struct Rooms {
    echoes: BTreeMap<String, RoomEcho>,
    writer: CommandWriter<Option<Inside>>,
    pub heard: BTreeMap<String, u64>,
}

impl Rooms {
    pub(crate) fn new(echoes: BTreeMap<String, RoomEcho>) -> (Echo, Self) {
        let (echo, writer) = Echo::new();
        let heard = echoes.keys().map(|name| (name.clone(), 0)).collect();
        (echo, Self { echoes, writer, heard })
    }

    pub(crate) fn hear<'a>(
        &mut self,
        rooms: impl IntoIterator<Item = RoomBox<'a>>,
        camera: &Camera,
    ) {
        let around = rooms.into_iter().filter_map(|room| {
            let echo = *self.echoes.get(room.name)?;
            Some((room.name, inside(&room, echo, camera)?))
        });
        let volume = |place: &Inside| place.room.size.iter().product::<f32>();
        let smallest = around.min_by(|(_, one), (_, other)| volume(one).total_cmp(&volume(other)));
        if let Some(ticks) = smallest.and_then(|(name, _)| self.heard.get_mut(name)) {
            *ticks = ticks.saturating_add(1);
        }
        self.writer.write(smallest.map(|(_, place)| place));
    }
}

/// Where the player is in `room`, or nothing when outside.
fn inside(room: &RoomBox, echo: RoomEcho, camera: &Camera) -> Option<Inside> {
    let (from_middle, right) = (minus(ear_of(camera), room.position), right_of(camera));
    let ear = room.axes.map(|axis| dot(from_middle, axis));
    let is_inside = ear.iter().zip(room.size).all(|(at, side)| at.abs() <= side / 2.0);
    let walls = Bounce::new(echo.walls, Decibels(echo.volume_db).as_amplitude());
    is_inside.then(|| Inside {
        room: Room { size: room.size, walls },
        ear,
        right: room.axes.map(|axis| dot(right, axis)),
    })
}

#[cfg(test)]
mod tests {
    use forja_schema::{Projection, Walls};

    use super::*;

    #[test]
    fn the_smallest_room_around_the_player_is_heard() {
        let echo = RoomEcho { walls: Walls::Stone, volume_db: 0.0 };
        let names = ["hall", "corner", "far"].map(|name| (name.to_string(), echo));
        let (_echo, mut rooms) = Rooms::new(names.into());
        // The corner is turned a quarter around the height, so its long side goes along z.
        let quarter = [[0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]];
        let straight = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let room = |name, x, size, axes| RoomBox { name, position: [x, 0.0, 0.0], size, axes };
        let mut hear = |ear: [f32; 3]| {
            let camera = Camera {
                position: ear,
                target: [ear[0], ear[1], ear[2] - 1.0],
                projection: Projection::Perspective { fov_degrees: 60.0 },
            };
            let boxes = [
                room("hall", 0.0, [20.0, 5.0, 20.0], straight),
                room("corner", 0.0, [8.0, 5.0, 2.0], quarter),
                room("far", 50.0, [4.0, 4.0, 4.0], straight),
                room("without_echo", 0.0, [1.0, 1.0, 1.0], straight),
            ];
            rooms.hear(boxes, &camera);
            rooms.heard.values().copied().collect::<Vec<_>>()
        };
        // In the order of the names: corner, far, hall.
        assert_eq!(hear([0.0, 0.0, 3.5]), [1, 0, 0]);
        assert_eq!(hear([3.5, 0.0, 0.0]), [1, 0, 1]);
        assert_eq!(hear([50.0, 0.0, 1.0]), [1, 1, 1]);
        assert_eq!(hear([0.0, 9.0, 0.0]), [1, 1, 1]);
    }
}
