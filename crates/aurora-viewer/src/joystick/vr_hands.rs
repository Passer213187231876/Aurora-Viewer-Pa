//! The headset's hand controllers played as a gamepad (Aurora's own:
//! Firestorm has no VR). The renderer reads Meta's Touch controllers
//! through OpenXR (`aurora_render::HandControllers`); here they become one
//! more gamepad device, so the gamepad's bindings, its VR camera modes and
//! its Preferences page work with them unchanged:
//!
//! | Touch | gamepad |
//! |---|---|
//! | left / right stick | left / right stick |
//! | left / right trigger | left / right trigger |
//! | left / right grip | left / right bumper |
//! | A, B, X, Y | South, East, West, North |
//! | stick clicks | stick clicks |
//! | menu (left hand) | Start |
//!
//! While the headset has them, they are the gamepad, whichever pad the
//! preferences chose, as long as the gamepad is on and Preferences ›
//! Gamepad › "Controls in VR" is "Touch controllers"; "Gamepad" there
//! leaves VR to the chosen pad.
use super::{Device, GamepadButton, GamepadStyle};
use aurora_render::{HandButton, HandControllers};

/// The device id of the hand controllers in the snapshot.
pub const ID: &str = "vr-hands";

/// Axis positions: the sticks (x right, y down, as the native gamepads
/// report them), then the triggers.
const LEFT_X: usize = 0;
const LEFT_Y: usize = 1;
const RIGHT_X: usize = 2;
const RIGHT_Y: usize = 3;
const LEFT_TRIGGER: usize = 4;
const RIGHT_TRIGGER: usize = 5;

/// Button positions, in `BUTTONS` order.
const BUTTONS: [GamepadButton; 9] = [
    GamepadButton::South,
    GamepadButton::East,
    GamepadButton::West,
    GamepadButton::North,
    GamepadButton::LeftBumper,
    GamepadButton::RightBumper,
    GamepadButton::LeftStick,
    GamepadButton::RightStick,
    GamepadButton::Start,
];

/// A grip is analog: it presses its bumper past `GRIP_PRESS` and lets it go
/// under `GRIP_RELEASE`, so a hand resting on it does not flicker.
const GRIP_PRESS: f32 = 0.6;
const GRIP_RELEASE: f32 = 0.4;

pub fn device() -> Device {
    Device::gamepad(
        ID.into(),
        "VR hand controllers".into(),
        6,
        [[Some(LEFT_X), Some(LEFT_Y)], [Some(RIGHT_X), Some(RIGHT_Y)]],
        [Some(LEFT_TRIGGER), Some(RIGHT_TRIGGER)],
        // A/B/X/Y in the Xbox places: the labels the preferences show
        GamepadStyle::Xbox,
        BUTTONS.to_vec(),
    )
}

/// This frame's hand controllers into `device` (made by [`device`]), its
/// presses counted like a native pad's.
pub fn apply(device: &mut Device, hands: &HandControllers) {
    device.axes[LEFT_X] = hands.sticks[0].x;
    // OpenXR's sticks report up positive, the native pads up negative
    device.axes[LEFT_Y] = -hands.sticks[0].y;
    device.axes[RIGHT_X] = hands.sticks[1].x;
    device.axes[RIGHT_Y] = -hands.sticks[1].y;
    device.axes[LEFT_TRIGGER] = hands.triggers[0];
    device.axes[RIGHT_TRIGGER] = hands.triggers[1];
    for (index, button) in BUTTONS.iter().enumerate() {
        let pressed = match button {
            GamepadButton::South => hands.pressed(HandButton::A),
            GamepadButton::East => hands.pressed(HandButton::B),
            GamepadButton::West => hands.pressed(HandButton::X),
            GamepadButton::North => hands.pressed(HandButton::Y),
            GamepadButton::LeftStick => hands.pressed(HandButton::LeftStick),
            GamepadButton::RightStick => hands.pressed(HandButton::RightStick),
            GamepadButton::Start => hands.pressed(HandButton::Menu),
            GamepadButton::LeftBumper | GamepadButton::RightBumper => {
                let grip = hands.grips[usize::from(*button == GamepadButton::RightBumper)];
                let held = device.buttons & (1 << index) != 0;
                grip > if held { GRIP_RELEASE } else { GRIP_PRESS }
            }
            _ => false,
        };
        device.button(index, pressed);
    }
}

/// The controllers went away (focus lost, headset off): everything let go.
pub fn release(device: &mut Device) {
    device.axes = [0.0; super::AXES];
    for index in 0..BUTTONS.len() {
        device.button(index, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::joystick::{AUTO_EAST, AUTO_RIGHT_BUMPER, Controller, Settings, resolve_binding};

    fn hands() -> HandControllers {
        HandControllers {
            sticks: [glam::Vec2::ZERO; 2],
            triggers: [0.0; 2],
            grips: [0.0; 2],
            buttons: 0,
            active: [true; 2],
            sampled: std::time::Instant::now(),
        }
    }

    fn enabled() -> Settings {
        Settings {
            enabled: true,
            ..Settings::gamepad_defaults()
        }
    }

    #[test]
    fn the_left_stick_walks_forward_and_the_right_stick_turns_like_a_gamepad() {
        let settings = enabled();
        let mut device = device();
        let mut controller = Controller::default();
        let mut touch = hands();
        // seen at rest first: a stick held when a pad appears does nothing
        apply(&mut device, &touch);
        controller.sample_device(Some(&device), &settings, false, false, 0.1);
        // pushed forward and to the right
        touch.sticks = [glam::Vec2::new(0.0, 1.0), glam::Vec2::new(1.0, 0.0)];
        apply(&mut device, &touch);
        let mut motion = controller.sample_device(Some(&device), &settings, false, false, 0.1);
        for _ in 0..20 {
            motion = controller.sample_device(Some(&device), &settings, false, false, 0.1);
        }
        let mut walk = crate::agent::MoveInput::default();
        motion.apply_avatar(&mut walk);
        assert!(
            walk.forward && !walk.back,
            "the left stick forward walks forward: {:?}",
            motion.axes
        );
        let mut pad = super::super::Device::gamepad(
            "pad".into(),
            "Pad".into(),
            6,
            [[Some(0), Some(1)], [Some(2), Some(3)]],
            [Some(4), Some(5)],
            GamepadStyle::Xbox,
            BUTTONS.to_vec(),
        );
        // a native pad's stick pushed right turns the same way
        let mut native = Controller::default();
        native.sample_device(Some(&pad), &settings, false, false, 0.1);
        pad.axes[2] = 1.0;
        let mut expected = native.sample_device(Some(&pad), &settings, false, false, 0.1);
        for _ in 0..20 {
            expected = native.sample_device(Some(&pad), &settings, false, false, 0.1);
        }
        assert!(motion.axes[5] != 0.0 && motion.axes[5].signum() == expected.axes[5].signum());
    }

    #[test]
    fn face_buttons_and_grips_take_the_gamepad_places() {
        let mut device = device();
        let mut touch = hands();
        touch.buttons = HandButton::B.bit();
        touch.grips = [0.0, 0.7];
        apply(&mut device, &touch);
        let east = resolve_binding(&device, AUTO_EAST) as usize;
        let bumper = resolve_binding(&device, AUTO_RIGHT_BUMPER) as usize;
        assert!(device.buttons & (1 << east) != 0, "B is East (jump by default)");
        assert!(device.buttons & (1 << bumper) != 0, "the right grip is the right bumper");
        assert_eq!(device.presses[east], 1);
        // a grip resting between the thresholds stays held, then lets go
        touch.grips = [0.0, 0.5];
        apply(&mut device, &touch);
        assert!(device.buttons & (1 << bumper) != 0);
        touch.grips = [0.0, 0.3];
        touch.buttons = 0;
        apply(&mut device, &touch);
        assert_eq!(device.buttons, 0);
        assert_eq!(device.presses[bumper], 1, "one press, no flicker");
        release(&mut device);
        assert_eq!(device.axes, [0.0; super::super::AXES]);
    }
}
