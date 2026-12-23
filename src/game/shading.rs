//! Light that is quick to draw.

use bevy::{prelude::*, shader::Shader};

const BUILT_IN: &str = "embedded://bevy_pbr/render/pbr.wesl";

/// Replaces the shader of every `StandardMaterial`, also those of the models,
/// as soon as Bevy has loaded its own.
pub fn replace(
    server: Res<AssetServer>,
    mut shaders: ResMut<Assets<Shader>>,
    mut handle: Local<Option<Handle<Shader>>>,
    mut done: Local<bool>,
) {
    if *done {
        return;
    }
    let handle = handle.get_or_insert_with(|| server.load(BUILT_IN));
    if shaders.contains(&*handle) {
        let shader = Shader::from_wesl(include_str!("shading.wesl"), BUILT_IN);
        *done = shaders.insert(handle.id(), shader).is_ok();
    }
}
