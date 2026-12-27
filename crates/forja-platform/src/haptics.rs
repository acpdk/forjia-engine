#![allow(unsafe_code)]

use forja_schema::Forces;
use sdl3::HapticSubsystem;
use sdl3::haptic::Haptic;
use sdl3::joystick::Joystick;
use sdl3_sys::haptic::{
    SDL_CreateHapticEffect, SDL_GetHapticFeatures, SDL_HAPTIC_AUTOCENTER, SDL_HAPTIC_CONSTANT,
    SDL_HAPTIC_DAMPER, SDL_HAPTIC_FRICTION, SDL_HAPTIC_GAIN, SDL_HAPTIC_SPRING,
    SDL_HAPTIC_STEERING_AXIS, SDL_HapticCondition, SDL_HapticConstant, SDL_HapticDirection,
    SDL_HapticEffect, SDL_HapticEffectID, SDL_HapticEffectType, SDL_OpenHapticFromJoystick,
    SDL_RunHapticEffect, SDL_SetHapticAutocenter, SDL_SetHapticGain, SDL_StopHapticEffect,
    SDL_UpdateHapticEffect,
};

use crate::pulse::{LENGTH_MS, Order, Pulse};

const FULL_LEVEL: f32 = i16::MAX as f32;
const FULL_GAIN: i32 = 100;

/// The motor of a wheel, with one effect for each force it can do.
pub(crate) struct Haptics {
    haptic: Haptic,
    effects: Vec<Effect>,
}

struct Effect {
    kind: Kind,
    id: SDL_HapticEffectID,
    pulse: Pulse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Push,
    Spring,
    Damper,
    Friction,
}

impl Haptics {
    /// Nothing when the device has no motor, or the system does not let this program use it.
    pub(crate) fn open(subsystem: &HapticSubsystem, joystick: &Joystick) -> Option<Self> {
        // SAFETY: the joystick is open during the call; SDL returns null when it has no motor.
        let raw = unsafe { SDL_OpenHapticFromJoystick(joystick.raw()) };
        if raw.is_null() {
            return None;
        }
        // SAFETY: `raw` is not null, and the reference SDL just gave has no other owner.
        let haptic = unsafe { Haptic::from_raw(raw, subsystem.clone()) };
        // SAFETY: `haptic` is open.
        let features = unsafe { SDL_GetHapticFeatures(haptic.raw()) };
        let has = |feature: SDL_HapticEffectType| features & u32::from(feature.0) != 0;
        // A device that refuses either setting still works, so their results do not matter.
        if has(SDL_HAPTIC_GAIN) {
            // SAFETY: as above.
            unsafe { SDL_SetHapticGain(haptic.raw(), FULL_GAIN) };
        }
        if has(SDL_HAPTIC_AUTOCENTER) {
            // SAFETY: as above. The spring of the game replaces the device's own.
            unsafe { SDL_SetHapticAutocenter(haptic.raw(), 0) };
        }
        let kinds = [Kind::Push, Kind::Spring, Kind::Damper, Kind::Friction];
        let kinds = kinds.into_iter().filter(|kind| has(kind.sdl_type()));
        let effects = kinds.filter_map(|kind| Effect::new(&haptic, kind)).collect();
        Some(Self { haptic, effects })
    }

    /// Names of the forces it can do, as in [`Forces`].
    pub(crate) fn names(&self) -> impl Iterator<Item = &'static str> {
        self.effects.iter().map(|effect| effect.kind.name())
    }

    pub(crate) fn feel(&mut self, forces: &Forces, now_ms: u64) {
        for effect in &mut self.effects {
            effect.play(&self.haptic, effect.kind.level(forces), now_ms);
        }
    }
}

impl Effect {
    fn new(haptic: &Haptic, kind: Kind) -> Option<Self> {
        // SAFETY: `haptic` is open, and SDL copies the description before it returns.
        let id = unsafe { SDL_CreateHapticEffect(haptic.raw(), &kind.description(0)) };
        (id.0 >= 0).then_some(Self { kind, id, pulse: Pulse::default() })
    }

    /// A device that refuses an order is asked again when the force is renewed.
    fn play(&mut self, haptic: &Haptic, level: i16, now_ms: u64) {
        let order = self.pulse.set(level.into(), now_ms);
        if matches!(order, Order::Change | Order::Start) {
            let description = self.kind.description(level);
            // SAFETY: `haptic` is open, `id` is one of its effects and keeps its type, and SDL
            // copies the description before it returns.
            unsafe { SDL_UpdateHapticEffect(haptic.raw(), self.id, &description) };
        }
        match order {
            // SAFETY: `haptic` is open and `id` is one of its effects.
            Order::Start => _ = unsafe { SDL_RunHapticEffect(haptic.raw(), self.id, 1) },
            // SAFETY: as above.
            Order::Stop => _ = unsafe { SDL_StopHapticEffect(haptic.raw(), self.id) },
            Order::Change | Order::Nothing => {}
        }
    }
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Push => "push",
            Self::Spring => "spring",
            Self::Damper => "damper",
            Self::Friction => "friction",
        }
    }

    fn sdl_type(self) -> SDL_HapticEffectType {
        match self {
            Self::Push => SDL_HAPTIC_CONSTANT,
            Self::Spring => SDL_HAPTIC_SPRING,
            Self::Damper => SDL_HAPTIC_DAMPER,
            Self::Friction => SDL_HAPTIC_FRICTION,
        }
    }

    fn level(self, forces: &Forces) -> i16 {
        let force = match self {
            // SDL names a force by the side it comes from, so a positive one turns to the left.
            Self::Push => -forces.push,
            Self::Spring => forces.spring,
            Self::Damper => forces.damper,
            Self::Friction => forces.friction,
        };
        (force * FULL_LEVEL) as i16
    }

    fn description(self, level: i16) -> SDL_HapticEffect {
        let direction = SDL_HapticDirection { r#type: SDL_HAPTIC_STEERING_AXIS, dir: [0; 3] };
        let r#type = self.sdl_type();
        if self == Self::Push {
            let length = LENGTH_MS;
            let constant =
                SDL_HapticConstant { r#type, direction, length, level, ..Default::default() };
            return SDL_HapticEffect { constant };
        }
        // The most force the device may use, on each side; the level says how soon it gets there.
        let saturation = level.unsigned_abs().saturating_mul(2);
        let condition = SDL_HapticCondition {
            r#type,
            direction,
            length: LENGTH_MS,
            right_sat: [saturation, 0, 0],
            left_sat: [saturation, 0, 0],
            right_coeff: [level, 0, 0],
            left_coeff: [level, 0, 0],
            ..Default::default()
        };
        SDL_HapticEffect { condition }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_force_has_its_own_level_and_a_push_to_the_right_comes_from_the_left() {
        let forces = Forces { push: 1.0, spring: 0.5, damper: 0.25, friction: 1.0, rumble: 0.0 };
        let levels = [Kind::Push, Kind::Spring, Kind::Damper, Kind::Friction];
        assert_eq!(levels.map(|kind| kind.level(&forces)), [-32767, 16383, 8191, 32767]);
        assert_eq!(Kind::Push.level(&Forces { push: -1.0, ..forces }), 32767);
    }
}
