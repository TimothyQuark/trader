//! Keyboard input helpers for headless system tests.

use bevy::{
    input::{keyboard::Key, ButtonInput},
    prelude::{App, KeyCode},
};

/// Simulates a physical key tap on an app with `ButtonInput<KeyCode>`.
pub(crate) fn tap(app: &mut App, key: KeyCode) {
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(key);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset(key);
    app.update(); // Apply the state requested on the keypress.
}

/// Simulates a logical character tap on an app with `ButtonInput<Key>`.
pub(crate) fn tap_character(app: &mut App, character: &str) {
    let key = Key::Character(character.into());
    app.world_mut()
        .resource_mut::<ButtonInput<Key>>()
        .press(key.clone());
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<Key>>()
        .reset(key);
    app.update();
}
