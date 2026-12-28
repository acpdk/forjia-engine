//! The motor of a wheel that Linux simulates. `scripts/wheel_motor.py` creates the wheel, runs
//! this test and checks the orders that reached it.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

use std::time::Duration;

use forja_platform::{DeviceKind, Platform};
use forja_schema::Forces;

#[test]
#[ignore = "needs a wheel simulated by scripts/wheel_motor.py"]
fn a_wheel_is_recognised_steers_and_receives_every_force() {
    let mut platform = Platform::new().unwrap();
    let devices = platform.devices();
    let wheel = devices.iter().find(|device| device.name.contains("Simulated wheel")).unwrap();
    assert_eq!(wheel.kind, DeviceKind::Wheel, "{wheel:?}");
    assert_eq!(wheel.forces, ["push", "spring", "damper", "friction"], "{wheel:?}");
    assert!(wheel.controls.contains(&"wheel:axis_2".to_string()), "{wheel:?}");

    let forces = Forces { push: 1.0, spring: 0.5, damper: 0.25, friction: 0.125, rumble: 0.0 };
    for _ in 0..100 {
        platform.feel(&forces);
        pollster::block_on(platform.wait(Duration::from_millis(10)));
    }
    assert!(platform.controls().moved().contains_key("wheel:axis_0"));
    platform.feel(&Forces::default());
    // Closing the wheel stops it too; the script tells one from the other by this pause.
    pollster::block_on(platform.wait(Duration::from_millis(300)));
    std::thread::sleep(Duration::from_millis(300));
}
