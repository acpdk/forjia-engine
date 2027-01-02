use std::path::Path;

use super::*;
use crate::CHANNELS;

/// Frames that a browser asks for each time.
const BLOCK: usize = 128 * CHANNELS;

fn sounds() -> SoundBank {
    let list = r#"{"format": 1, "occlusion": true, "air_absorption": true,
        "events": {"hit": {"files": ["coin_1.flac", "coin_2.flac"], "volume_db": 3},
                   "far": {"files": ["caught.flac"], "fade": {"from": 1, "to": 30}}},
        "loops": {"engine": {"layers": [{"file": "coin_1.flac", "at": 1}, {"file": "caught.flac", "at": 3}]}},
        "echoes": {"hall": {"walls": "stone"}},
        "music_ducking_db": 8,
        "music": {"file": "music.flac", "volume_db": -12},
        "tracks": {"battle": {"file": "caught.flac"}}}"#;
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/minimal/sounds");
    SoundBank::load(&parse_sounds(list).unwrap(), &folder).unwrap()
}

#[test]
fn a_far_mix_is_the_same_bit_by_bit() {
    compare_mixes(false);
    compare_mixes(true);
}

fn compare_mixes(in_headphones: bool) {
    let volumes = Volumes { music: 0.5, effects: 0.9 };
    let (mut near, mut voices) = Mixer::new(sounds(), volumes);
    let (mut far, orders) = FarMixer::new(sounds(), volumes);
    let mut station = Station::default();
    let mut early = [1.0; BLOCK];
    station.fill(&mut early);
    assert_eq!(early, [0.0; BLOCK], "nothing is heard before it starts");
    assert_eq!(station.report(), None);
    orders.for_each(|order| station.obey(&order));

    if in_headphones {
        near.use_headphones();
        far.use_headphones();
    }

    let projections =
        [Projection::Perspective { fov_degrees: 50.0 }, Projection::Orthographic { height: 9.0 }];
    for tick in 0..400_u16 {
        let x = f32::from(tick) / 40.0 - 5.0;
        let projection = projections[usize::from(tick / 200)].clone();
        let camera = Camera { position: [0.0, 5.0, 9.0], target: [0.0; 3], projection };
        let value = if tick == 300 { f32::NAN } else { 1.0 + f32::from(tick % 50) / 20.0 };
        let engine = SoundLoop { sound: "engine", entity: "car".to_string(), strength: 0.7, value };
        let loops = if tick % 90 < 60 { vec![engine] } else { Vec::new() };
        let position_of = |id: &str| {
            (id == "car").then_some(SoundSource { position: [x, 0.0, -2.0], occlusion: 0.2 })
        };
        for (kind, every) in [("hit", 7), ("far", 31), ("unknown", 5)] {
            if tick.is_multiple_of(every) {
                let position = (tick % 2 == 0)
                    .then_some(SoundSource { position: [x, 0.0, 1.0], occlusion: 0.4 });
                near.play(kind, position, &camera);
                far.play(kind, position, &camera);
            }
        }
        near.set_loops(&loops, position_of, &camera, 0.01);
        far.set_loops(&loops, position_of, &camera, 0.01);
        let room = |name, size| RoomBox {
            name,
            position: [x, 4.0, 6.0],
            size: [size; 3],
            axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        };
        let rooms = [room("hall", 8.0), room("without_echo", 7.0)];
        near.hear_rooms(rooms, &camera);
        far.hear_rooms(rooms, &camera);
        let volume = if tick == 200 { f32::NAN } else { f32::from(tick / 9 % 5) / 4.0 };
        let battle = MusicTrack { track: "battle", volume, seconds: 0.1 };
        let music = [MusicTrack::default(), battle];
        near.set_music(&music[..usize::from(tick / 40 % 3)]);
        far.set_music(&music[..usize::from(tick / 40 % 3)]);
        station.obey(&far.take_orders().unwrap());
        let (mut here, mut there) = ([0.0; BLOCK], [0.0; BLOCK]);
        voices.fill(&mut here);
        station.fill(&mut there);
        assert_eq!(here.map(f32::to_bits), there.map(f32::to_bits), "tick {tick}");
    }
    far.note(&station.report().unwrap());
    assert_eq!(far.played(), near.played());
    assert_eq!(far.loops_heard(), near.loops_heard());
    assert_eq!(far.music_heard(), near.music_heard());
    assert!(far.loops_heard()["engine"] > 200);
    assert_eq!(far.echoes_heard(), near.echoes_heard());
    assert!((100..400).contains(&far.echoes_heard()["hall"]), "inside and outside");
    assert_eq!(far.most_loop_voices(), near.most_loop_voices());
    assert_eq!((far.dropped(), far.limited_db()), (near.dropped(), near.limited_db()));
}

#[test]
fn music_is_only_told_when_it_changes() {
    let (mut far, _) = FarMixer::new(sounds(), Volumes::default());
    far.set_music(&[MusicTrack::default()]);
    assert!(far.take_orders().is_some());
    far.set_music(&[MusicTrack::default()]);
    assert_eq!((far.take_orders(), far.music_heard()["music"]), (None, 2));
    let (mut silent, _) = FarMixer::new(SoundBank::default(), Volumes::default());
    silent.set_music(&[MusicTrack::default()]);
    assert_eq!(silent.take_orders(), None, "a game without music sends nothing");
}

#[test]
fn damaged_orders_are_left_out() {
    let (mut far, orders) = FarMixer::new(sounds(), Volumes::default());
    let mut station = Station::default();
    orders.for_each(|order| station.obey(&order));
    let camera = Camera {
        position: [0.0, 5.0, 9.0],
        target: [0.0; 3],
        projection: Projection::Orthographic { height: 9.0 },
    };
    far.play("hit", None, &camera);
    let order = far.take_orders().unwrap();
    assert_eq!(far.take_orders(), None);
    (0..order.len()).for_each(|end| station.obey(&order[..end]));
    station.obey(&[255; 64]);
    far.note(&[255; 3]);
    assert_eq!((far.dropped(), far.played()["hit"]), (0, 1));
}
