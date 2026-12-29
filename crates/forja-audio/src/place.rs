use forja_schema::{Camera, Fade, Projection};

/// A sound at one side is still heard a little by the other ear, as in a room.
pub(crate) const WIDEST_PAN: f32 = 0.8;

/// How a sound reaches the player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Placement {
    /// Change of volume caused by the distance, in decibels; minus infinity when it is not heard.
    pub volume_db: f32,
    /// -1 is left, 1 is right.
    pub pan: f32,
}

/// Places a sound that happens at `position` as `camera` shows it.
pub(crate) fn place(camera: &Camera, position: [f32; 3], fade: Option<Fade>) -> Placement {
    let from_ear = minus(position, ear_of(camera));
    let distance = dot(from_ear, from_ear).sqrt();
    let reach = match camera.projection {
        Projection::Perspective { .. } => distance,
        Projection::Orthographic { height } => height,
    };
    let to_the_right = dot(from_ear, right_of(camera)) / reach;
    let pan = if to_the_right.is_finite() { to_the_right.clamp(-1.0, 1.0) } else { 0.0 };
    let volume_db = fade.map_or(0.0, |fade| faded_db(fade, distance));
    Placement { volume_db, pan: pan * WIDEST_PAN }
}

/// Where the player hears from: the camera when far things look smaller, or what it looks at when they
/// do not.
pub(crate) fn ear_of(camera: &Camera) -> [f32; 3] {
    match camera.projection {
        Projection::Perspective { .. } => camera.position,
        Projection::Orthographic { .. } => camera.target,
    }
}

/// The strength falls with the square of the way left to `to`, which sounds even to the ear.
fn faded_db(fade: Fade, distance: f32) -> f32 {
    let left = ((fade.to - distance) / (fade.to - fade.from)).clamp(0.0, 1.0);
    // A place that is not a number is heard nowhere.
    if left > 0.0 { 40.0 * left.log10() } else { f32::NEG_INFINITY }
}

/// Direction of the right side of the screen; a camera is never vertical.
pub(crate) fn right_of(camera: &Camera) -> [f32; 3] {
    let [x, _, z] = minus(camera.target, camera.position);
    let length = (x * x + z * z).sqrt();
    [-z / length, 0.0, x / length]
}

pub(crate) fn minus([ax, ay, az]: [f32; 3], [bx, by, bz]: [f32; 3]) -> [f32; 3] {
    [ax - bx, ay - by, az - bz]
}

pub(crate) fn dot([ax, ay, az]: [f32; 3], [bx, by, bz]: [f32; 3]) -> f32 {
    ax * bx + ay * by + az * bz
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera(projection: Projection) -> Camera {
        Camera { position: [0.0, 10.0, 10.0], target: [0.0; 3], projection }
    }

    #[test]
    fn a_sound_comes_from_its_side_of_the_screen() {
        for projection in [
            Projection::Perspective { fov_degrees: 60.0 },
            Projection::Orthographic { height: 10.0 },
        ] {
            let mut camera = camera(projection);
            let pan = |camera: &Camera, x, z| place(camera, [x, 0.0, z], None).pan;
            assert!(pan(&camera, 5.0, 0.0) > 0.2);
            assert_eq!(pan(&camera, 5.0, 0.0), -pan(&camera, -5.0, 0.0));
            assert_eq!(pan(&camera, 0.0, -5.0), 0.0);
            assert!(pan(&camera, 1e5, 0.0) <= WIDEST_PAN);
            camera.position = [10.0, 10.0, 0.0];
            assert!(pan(&camera, 0.0, -5.0) > 0.2, "the right of a camera that looks to -x is -z");
        }
        let camera = camera(Projection::Perspective { fov_degrees: 60.0 });
        assert_eq!(place(&camera, camera.position, None).pan, 0.0);
    }

    #[test]
    fn a_sound_fades_between_its_two_distances() {
        let camera = camera(Projection::Orthographic { height: 10.0 });
        let volume =
            |x| place(&camera, [x, 0.0, 0.0], Some(Fade { from: 2.0, to: 12.0 })).volume_db;
        assert_eq!((volume(0.0), volume(2.0)), (0.0, 0.0));
        assert!((volume(7.0) + 12.04).abs() < 0.01);
        for far in [12.0, 1e5, f32::NAN] {
            assert_eq!(volume(far), f32::NEG_INFINITY);
        }
    }
}
