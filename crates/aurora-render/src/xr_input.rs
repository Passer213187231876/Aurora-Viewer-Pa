//! The headset's hand controllers through OpenXR actions: Meta's Touch
//! controllers (`/interaction_profiles/oculus/touch_controller`, which the
//! runtimes also offer for the Touch Plus and Touch Pro), read once a frame
//! while the headset has the focus and handed to the viewer, which plays
//! them as a gamepad. The action set is the session's: attached when the
//! session is made, it cannot change afterwards.
use crate::vr_control::{HandButton, HandControllers};
use openxr as xr;
use std::sync::atomic::{AtomicU32, Ordering};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const TOUCH: &str = "/interaction_profiles/oculus/touch_controller";
/// Quest 3's controllers, with XR_META_touch_controller_plus: the same
/// inputs at the same paths.
const TOUCH_PLUS: &str = "/interaction_profiles/meta/touch_controller_plus";
const HANDS: [&str; 2] = ["left", "right"];
/// An action set's name is unique in its instance: a session made again
/// (after a refused start) gets a new one, the old set may still be alive.
static SETS: AtomicU32 = AtomicU32::new(0);

pub(crate) struct Hands {
    set: xr::ActionSet,
    hands: [xr::Path; 2],
    stick: xr::Action<xr::Vector2f>,
    trigger: xr::Action<f32>,
    grip: xr::Action<f32>,
    stick_click: xr::Action<bool>,
    /// The face and menu buttons, each on one hand only.
    buttons: Vec<(HandButton, xr::Action<bool>)>,
}

/// Where each face or menu button is on the Touch controllers.
const BUTTON_PATHS: [(HandButton, &str, &str, &str); 5] = [
    (HandButton::A, "button_a", "A", "/user/hand/right/input/a/click"),
    (HandButton::B, "button_b", "B", "/user/hand/right/input/b/click"),
    (HandButton::X, "button_x", "X", "/user/hand/left/input/x/click"),
    (HandButton::Y, "button_y", "Y", "/user/hand/left/input/y/click"),
    (HandButton::Menu, "menu", "Menu", "/user/hand/left/input/menu/click"),
];

impl Hands {
    /// The actions, the Touch bindings suggested to the runtime, and the
    /// set attached to `session`.
    pub fn new<G: xr::Graphics>(instance: &xr::Instance, session: &xr::Session<G>) -> Result<Self> {
        let n = SETS.fetch_add(1, Ordering::Relaxed);
        let set = instance.create_action_set(&format!("aurora_hands_{n}"), "Aurora hand controllers", 0)?;
        let path = |p: &str| instance.string_to_path(p);
        let hands = [path("/user/hand/left")?, path("/user/hand/right")?];
        let stick = set.create_action::<xr::Vector2f>("stick", "Thumbstick", &hands)?;
        let trigger = set.create_action::<f32>("trigger", "Trigger", &hands)?;
        let grip = set.create_action::<f32>("grip", "Grip", &hands)?;
        let stick_click = set.create_action::<bool>("stick_click", "Thumbstick click", &hands)?;
        let mut buttons = Vec::new();
        for (button, name, label, _) in BUTTON_PATHS {
            buttons.push((button, set.create_action::<bool>(name, label, &[])?));
        }
        let mut paths = Vec::new();
        for side in HANDS {
            for (input, kind) in [
                ("thumbstick", 0),
                ("trigger/value", 1),
                ("squeeze/value", 2),
                ("thumbstick/click", 3),
            ] {
                paths.push((kind, path(&format!("/user/hand/{side}/input/{input}"))?));
            }
        }
        let mut bindings = Vec::new();
        for &(kind, at) in &paths {
            bindings.push(match kind {
                0 => xr::Binding::new(&stick, at),
                1 => xr::Binding::new(&trigger, at),
                2 => xr::Binding::new(&grip, at),
                _ => xr::Binding::new(&stick_click, at),
            });
        }
        let button_paths = BUTTON_PATHS
            .iter()
            .map(|(_, _, _, at)| path(at))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        for ((_, action), at) in buttons.iter().zip(&button_paths) {
            bindings.push(xr::Binding::new(action, *at));
        }
        let mut profiles = vec![TOUCH];
        if instance.exts().meta_touch_controller_plus.is_some() {
            profiles.push(TOUCH_PLUS);
        }
        let mut suggested = Vec::new();
        for profile in profiles {
            // one profile refused leaves the others
            match instance.suggest_interaction_profile_bindings(path(profile)?, &bindings) {
                Ok(()) => suggested.push(profile),
                Err(e) => log::warn!("XR world: the runtime refused the bindings for {profile}: {e}"),
            }
        }
        if suggested.is_empty() {
            return Err("no controller profile accepted".into());
        }
        session.attach_action_sets(&[&set])?;
        log::info!("XR world: hand controllers bound for {}", suggested.join(", "));
        Ok(Self {
            set,
            hands,
            stick,
            trigger,
            grip,
            stick_click,
            buttons,
        })
    }

    /// The profile the runtime chose for each hand, for the log (it says
    /// which controllers it sees, or none).
    pub fn profiles<G>(&self, instance: &xr::Instance, session: &xr::Session<G>) -> String {
        let name = |hand: xr::Path| match session.current_interaction_profile(hand) {
            Ok(xr::Path::NULL) => "none".to_owned(),
            Ok(profile) => instance.path_to_string(profile).unwrap_or_else(|e| e.to_string()),
            Err(e) => e.to_string(),
        };
        format!("left {}, right {}", name(self.hands[0]), name(self.hands[1]))
    }

    /// This frame's inputs. Only while the session has the focus: the
    /// runtime gives the others none (XR_SESSION_NOT_FOCUSED).
    pub fn read<G>(&self, session: &xr::Session<G>) -> Result<HandControllers> {
        session.sync_actions(&[xr::ActiveActionSet::new(&self.set)])?;
        let mut out = HandControllers {
            sticks: [glam::Vec2::ZERO; 2],
            triggers: [0.0; 2],
            grips: [0.0; 2],
            buttons: 0,
            active: [false; 2],
            sampled: std::time::Instant::now(),
        };
        for (i, hand) in self.hands.iter().enumerate() {
            let stick = self.stick.state(session, *hand)?;
            let trigger = self.trigger.state(session, *hand)?;
            let grip = self.grip.state(session, *hand)?;
            let click = self.stick_click.state(session, *hand)?;
            out.active[i] = stick.is_active || trigger.is_active || grip.is_active;
            if stick.is_active {
                out.sticks[i] = glam::Vec2::new(stick.current_state.x, stick.current_state.y);
            }
            if trigger.is_active {
                out.triggers[i] = trigger.current_state;
            }
            if grip.is_active {
                out.grips[i] = grip.current_state;
            }
            if click.is_active && click.current_state {
                out.buttons |= [HandButton::LeftStick, HandButton::RightStick][i].bit();
            }
        }
        for (button, action) in &self.buttons {
            let state = action.state(session, xr::Path::NULL)?;
            if state.is_active && state.current_state {
                out.buttons |= button.bit();
            }
        }
        Ok(out)
    }
}
