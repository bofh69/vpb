//! Day and night: the sun or the moon, and the lamps that are lit at night.

use std::f32::consts::FRAC_PI_2;

use bevy::prelude::*;

use super::{Round, scenery::Art};

const DAY_SKY: Color = super::scenery::GRASS;
/// What the grass looks like in moonlight, as it is seen past the ground's edge.
const NIGHT_SKY: Color = Color::srgb(0.07, 0.15, 0.17);

/// The sun, which is the moon at night.
#[derive(Component)]
pub struct Sun;

/// Something that is only there at night.
#[derive(Component)]
#[require(Visibility::Hidden)]
pub struct AtNight;

#[derive(Resource)]
pub struct Lamps {
    bulb: Handle<Mesh>,
    warm: Handle<StandardMaterial>,
    white: Handle<StandardMaterial>,
}

pub fn load(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut shining = |color: Color| {
        materials.add(StandardMaterial {
            base_color: color,
            unlit: true,
            ..default()
        })
    };
    commands.insert_resource(Lamps {
        bulb: meshes.add(Sphere::new(1.0)),
        warm: shining(Color::srgb(1.0, 0.88, 0.6)),
        white: shining(Color::srgb(1.0, 1.0, 0.92)),
    });
}

impl Lamps {
    fn bulb(&self, material: &Handle<StandardMaterial>, at: Vec3, size: Vec3) -> impl Bundle {
        (
            AtNight,
            Mesh3d(self.bulb.clone()),
            MeshMaterial3d(material.clone()),
            Transform::from_translation(at).with_scale(size),
        )
    }

    /// Lights a street lamp, in the measures of its model.
    pub fn street(&self, mut lamp: EntityCommands) {
        let head = Vec3::new(-0.2, 0.89, 0.0);
        lamp.with_children(|lamp| {
            lamp.spawn(self.bulb(&self.warm, head, Vec3::new(0.035, 0.015, 0.025)));
            lamp.spawn((
                AtNight,
                SpotLight {
                    color: Color::srgb(1.0, 0.82, 0.55),
                    intensity: 900_000.0,
                    range: 14.0,
                    inner_angle: 0.5,
                    outer_angle: 1.15,
                    ..default()
                },
                Transform::from_translation(head).with_rotation(Quat::from_rotation_x(-FRAC_PI_2)),
            ));
        });
    }

    /// The light by the door of a customer.
    pub fn porch(&self) -> impl Bundle {
        (
            AtNight,
            PointLight {
                color: Color::srgb(1.0, 0.8, 0.5),
                intensity: 260_000.0,
                range: 9.0,
                ..default()
            },
        )
    }

    /// The headlights of an oncoming car, in the measures of its model.
    pub fn car(&self, mut car: EntityCommands) {
        car.with_children(|car| {
            for side in [-1.0, 1.0] {
                let at = Vec3::new(side * 0.14, 0.1, 0.46);
                car.spawn(self.bulb(&self.white, at, Vec3::new(0.03, 0.022, 0.012)));
            }
            car.spawn((
                headlight(1_200_000.0, 16.0),
                Transform::from_xyz(0.0, 0.12, 0.46)
                    .looking_to(Vec3::new(0.0, -0.15, 1.0), Vec3::Y),
            ));
        });
    }

    /// The bike's headlight, in the measures of the bike.
    pub fn bike(&self, mut bike: EntityCommands) {
        let at = Vec3::new(0.0, 0.93, -0.5);
        bike.with_children(|bike| {
            bike.spawn(self.bulb(&self.white, at, Vec3::splat(0.05)));
            bike.spawn((
                headlight(1_200_000.0, 16.0),
                Transform::from_translation(at + Vec3::NEG_Z * 0.06)
                    .looking_to(Vec3::new(0.0, -0.18, -1.0), Vec3::Y),
            ));
        });
    }
}

fn headlight(intensity: f32, range: f32) -> impl Bundle {
    (
        AtNight,
        SpotLight {
            color: Color::srgb(1.0, 0.97, 0.88),
            intensity,
            range,
            inner_angle: 0.2,
            outer_angle: 0.5,
            ..default()
        },
    )
}

/// Changes the light when the player chooses day or night.
pub fn change(
    round: Res<Round>,
    art: Res<Art>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut sky: ResMut<ClearColor>,
    mut ambient: ResMut<GlobalAmbientLight>,
    sun: Single<&mut DirectionalLight, With<Sun>>,
    mut shown: Local<Option<bool>>,
) {
    let night = round.settings.night;
    if shown.replace(night) == Some(night) {
        return;
    }
    let mut sun = sun.into_inner();
    if night {
        sky.0 = NIGHT_SKY;
        ambient.brightness = 130.0;
        ambient.color = Color::srgb(0.55, 0.7, 1.0);
        sun.illuminance = 700.0;
        sun.color = Color::srgb(0.6, 0.75, 1.0);
    } else {
        sky.0 = DAY_SKY;
        ambient.brightness = 550.0;
        ambient.color = Color::srgb(0.85, 0.92, 1.0);
        sun.illuminance = 9_000.0;
        sun.color = Color::WHITE;
    }
    // What the player has to find shines a bit by itself.
    for (handle, share) in [
        (&art.waiting, 0.45),
        (&art.done, 0.3),
        (&art.white, 0.25),
        (&art.finish, 0.3),
    ] {
        if let Some(mut material) = materials.get_mut(handle) {
            material.emissive = if night {
                material.base_color.to_linear() * share
            } else {
                LinearRgba::BLACK
            };
        }
    }
}

/// Turns the lamps on or off, also those that were just built.
pub fn switch(round: Res<Round>, mut lamps: Query<&mut Visibility, With<AtNight>>) {
    let wanted = if round.settings.night {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut lamp in &mut lamps {
        lamp.set_if_neq(wanted);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lamps_follow_the_choice() {
        let mut app = App::new();
        app.init_resource::<Round>().add_systems(Update, switch);
        let lamp = app.world_mut().spawn(AtNight).id();
        for (night, wanted) in [
            (false, Visibility::Hidden),
            (true, Visibility::Inherited),
            (false, Visibility::Hidden),
        ] {
            app.world_mut().resource_mut::<Round>().settings.night = night;
            app.update();
            assert_eq!(app.world().get::<Visibility>(lamp), Some(&wanted));
        }
    }
}
