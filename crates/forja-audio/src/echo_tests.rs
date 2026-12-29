use assert_no_alloc::assert_no_alloc;

use super::*;

const RATE: usize = SOUND_RATE as usize;

fn inside(size: [f32; 3], walls: Walls) -> Inside {
    let walls = Bounce::new(walls, 1.0);
    Inside { room: Room { size, walls }, ear: [0.0; 3], right: [1.0, 0.0, 0.0] }
}

/// The echo alone of a single sample of 1.
fn answer_of(inside: Inside, seconds: usize) -> Vec<Frame> {
    let (mut echo, _writer) = Echo::new();
    echo.wanted = Some(inside);
    // The player has been there for a moment.
    echo.add_to(&mut [Frame::ZERO; 4_800]);
    let mut frames = vec![Frame::ZERO; seconds * RATE];
    frames[0] = Frame::from_mono(1.0);
    frames.chunks_mut(128).for_each(|part| echo.add_to(part));
    frames[0] -= Frame::from_mono(1.0);
    frames
}

fn energy(frames: &[Frame]) -> f32 {
    frames.iter().map(|it| it.left * it.left + it.right * it.right).sum()
}

/// Seconds until 60 decibels less, from how it falls between 5 and 25 decibels less.
fn seconds_of(frames: &[Frame]) -> f32 {
    let whole = energy(frames);
    let mut left = whole;
    let mut at = [0.0; 2];
    for (index, frame) in frames.iter().enumerate() {
        for (at, share) in at.iter_mut().zip([0.316_227_77, 0.003_162_277_7]) {
            if left > whole * share {
                *at = index as f32 / RATE as f32;
            }
        }
        left -= frame.left * frame.left + frame.right * frame.right;
    }
    (at[1] - at[0]) * 3.0
}

#[test]
fn an_echo_starts_when_sound_comes_back_and_lasts_as_the_room_says() {
    // Sabine's rule: 0.161 of the volume, by the surface and the share that the walls take.
    let cases = [
        ([10.0, 4.0, 12.0], Walls::Stone, 0.06),
        ([5.0, 3.0, 4.0], Walls::Wood, 0.15),
        ([30.0, 12.0, 40.0], Walls::Stone, 0.06),
    ];
    for (size, walls, taken) in cases {
        let answer = answer_of(inside(size, walls), 8);
        let [x, y, z] = size;
        // The floor is the nearest wall.
        let first = answer.iter().position(|frame| frame.left.abs() > 1e-3).unwrap();
        assert!((first as f32 - y * SAMPLES_PER_METRE).abs() < 3.0, "{size:?}: {first}");
        let sabine = 0.161 * x * y * z / (2.0 * (x * y + y * z + z * x) * taken);
        let seconds = seconds_of(&answer);
        assert!((0.8..1.4).contains(&(seconds / sabine)), "{size:?}: {seconds} {sabine}");
        assert!(energy(&answer[7 * RATE..]) < 1e-3, "it ends");
    }
}

#[test]
fn soft_walls_take_the_echo_away() {
    let size = [6.0, 3.0, 6.0];
    let seconds = |walls| seconds_of(&answer_of(inside(size, walls), 4));
    let all = [Walls::Tile, Walls::Stone, Walls::Wood, Walls::Cloth].map(seconds);
    assert!(all.windows(2).all(|two| two[0] > 1.5 * two[1]), "{all:?}");
}

#[test]
fn a_near_wall_answers_first_from_its_side() {
    let mut place = inside([20.0, 10.0, 20.0], Walls::Stone);
    place.ear = [9.0, 0.0, 0.0];
    let answer = answer_of(place, 1);
    let first = answer.iter().find(|frame| frame.right.abs() > 1e-3).unwrap();
    assert!(first.right > 2.0 * first.left, "{first:?}");
}

/// The same bits on every system, a browser included: `ci.sh web` runs it as WebAssembly.
#[test]
fn an_echo_has_the_same_bits_everywhere() {
    let mut place = inside([7.0, 3.0, 9.0], Walls::Wood);
    let (mut echo, _writer) = Echo::new();
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for part in 0..400_usize {
        place.ear = [part as f32 * 0.005, 0.3, -1.0];
        echo.wanted = Some(place);
        let mut frames: [Frame; 128] = std::array::from_fn(|index| {
            let saw = ((part * 128 + index) % 97) as f32 / 97.0 - 0.5;
            Frame::new(saw, saw * 0.3)
        });
        echo.add_to(&mut frames);
        for bits in frames.iter().flat_map(|it| [it.left.to_bits(), it.right.to_bits()]) {
            hash = (hash ^ u64::from(bits)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    assert_eq!(format!("{hash:016x}"), "f56131e95326fb56");
}

#[test]
fn going_from_room_to_room_neither_clicks_nor_asks_for_memory() {
    let rooms = [[4.0, 3.0, 5.0], [20.0, 8.0, 30.0], [9.0, 3.0, 9.0]];
    let (mut echo, _writer) = Echo::new();
    // A low tone moves little from one sample to the next, so a click stands out.
    let wave = |index: usize| (index % 480) as f32 / 480.0;
    let tone = |index: usize| 4.0 * wave(index) * (1.0 - wave(index)) * 0.2;
    let (mut last, mut largest) = (Frame::ZERO, 0.0_f32);
    let mut index = 0_usize;
    for turn in 0..400_usize {
        echo.wanted = (turn % 40 < 37).then(|| inside(rooms[turn / 7 % 3], Walls::Stone));
        let mut frames = [Frame::ZERO; 128];
        for frame in &mut frames {
            *frame = Frame::from_mono(tone(index));
            index += 1;
        }
        assert_no_alloc(|| echo.add_to(&mut frames));
        for frame in frames {
            largest = largest.max((frame.left - last.left).abs());
            last = frame;
        }
    }
    assert!(largest < 0.05, "{largest}");
}

#[test]
fn a_loud_steady_sound_does_not_pile_up() {
    let (mut echo, _writer) = Echo::new();
    echo.wanted = Some(inside([10.0, 4.0, 12.0], Walls::Tile));
    let mut frames = vec![Frame::from_mono(0.1); 5 * RATE];
    echo.add_to(&mut frames);
    assert!((frames[5 * RATE - 1].left - 0.1).abs() < 0.01, "{:?}", frames[5 * RATE - 1]);
}

#[test]
fn an_echo_that_ended_takes_no_work() {
    let (mut echo, _writer) = Echo::new();
    echo.wanted = Some(inside([5.0, 3.0, 5.0], Walls::Wood));
    echo.add_to(&mut [Frame::from_mono(0.5); 128]);
    echo.wanted = None;
    for _ in 0..10 * RATE / 128 {
        echo.add_to(&mut [Frame::ZERO; 128]);
    }
    assert!(echo.networks.iter().all(|network| network.room.is_none()));
}
