//! What stands along the street. It is built a bit ahead of the rider and
//! removed again behind, as a long workout makes for a very long street.

use std::{collections::VecDeque, f32::consts::FRAC_PI_2};

use bevy::{light::NotShadowCaster, prelude::*};
use rand::RngExt;

use super::{
    Rider, Round, Solid, cat, dog,
    night::Lamps,
    street::{self, Kind, Thing},
    terrain::{TILE, Terrain},
};

pub const GRASS: Color = Color::srgb(0.5, 0.8, 0.6);

/// How far from the rider the street reaches. More than can be seen.
pub const AHEAD: f32 = 85.0;
const BEHIND: f32 = 60.0;
const FIRST_TILE: i32 = -7;
/// Tiles after the finish.
const AFTER: i32 = 11;

/// The mat or mailbox flag that shows whether a house has its paper.
#[derive(Component)]
pub struct Marker(pub usize);

/// Removed when the next day starts.
#[derive(Component)]
pub struct OfTheDay;

#[derive(Resource)]
pub struct Art {
    pub houses: Vec<Handle<WorldAsset>>,
    pub cars: Vec<Handle<WorldAsset>>,
    pub trees: Vec<Handle<WorldAsset>>,
    pub road: Handle<WorldAsset>,
    pub lamp: Handle<WorldAsset>,
    pub bush: Handle<WorldAsset>,
    pub hydrant: Handle<WorldAsset>,
    pub bench: Handle<WorldAsset>,
    pub dumpster: Handle<WorldAsset>,
    pub bundle: Handle<WorldAsset>,
    pub cube: Handle<Mesh>,
    pub paper: Handle<Mesh>,
    pub grass: Handle<StandardMaterial>,
    pub lawn: Handle<StandardMaterial>,
    pub pavement: Handle<StandardMaterial>,
    pub white: Handle<StandardMaterial>,
    pub waiting: Handle<StandardMaterial>,
    pub done: Handle<StandardMaterial>,
    pub broken: Handle<StandardMaterial>,
    pub finish: Handle<StandardMaterial>,
    pub throw: Handle<AudioSource>,
    pub shift: Handle<AudioSource>,
    pub pickup: Handle<AudioSource>,
    pub smash: Handle<AudioSource>,
    pub bark: Handle<AudioSource>,
}

/// What is still to be built.
#[derive(Resource)]
pub struct Plan {
    next_tile: i32,
    things: VecDeque<Thing>,
}

impl Default for Plan {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl Plan {
    pub fn new(mut things: Vec<Thing>) -> Self {
        things.sort_by(|a, b| b.z.total_cmp(&a.z));
        Self {
            next_tile: FIRST_TILE,
            things: things.into(),
        }
    }
}

pub fn load(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let model = |path: String| assets.load(GltfAssetLabel::Scene(0).from_asset(path));
    let kaykit = |name: &str| model(format!("kaykit/{name}.gltf"));
    let mut paint = |red, green, blue| {
        materials.add(StandardMaterial {
            base_color: Color::srgb(red, green, blue),
            perceptual_roughness: 0.95,
            reflectance: 0.1,
            ..default()
        })
    };
    commands.insert_resource(Art {
        houses: ["A", "B", "C", "D", "E", "F", "G", "H"]
            .iter()
            .map(|name| kaykit(&format!("building_{name}_withoutBase")))
            .collect(),
        cars: ["hatchback", "police", "sedan", "stationwagon", "taxi"]
            .iter()
            .map(|name| kaykit(&format!("car_{name}")))
            .collect(),
        trees: ["grass-trees", "grass-trees-tall"]
            .iter()
            .map(|name| model(format!("kenney/{name}.glb")))
            .collect(),
        road: kaykit("road_straight"),
        lamp: kaykit("streetlight"),
        bush: kaykit("bush"),
        hydrant: kaykit("firehydrant"),
        bench: kaykit("bench"),
        dumpster: kaykit("dumpster"),
        bundle: kaykit("box_A"),
        cube: meshes.add(Cuboid::default()),
        paper: meshes.add(Cylinder::new(0.09, 0.5)),
        grass: paint(0.40, 0.72, 0.50),
        lawn: paint(0.52, 0.82, 0.42),
        pavement: paint(0.62, 0.62, 0.64),
        white: paint(0.95, 0.95, 0.92),
        waiting: paint(0.9, 0.15, 0.1),
        done: paint(0.1, 0.55, 0.95),
        broken: paint(0.1, 0.1, 0.1),
        finish: paint(0.98, 0.8, 0.1),
        throw: assets.load("sounds/placement-a.ogg"),
        shift: assets.load("sounds/toggle.ogg"),
        pickup: assets.load("sounds/removal-a.ogg"),
        smash: assets.load("sounds/impact.ogg"),
        bark: assets.load("sounds/bark.ogg"),
    });
}

pub fn car(terrain: &Terrain, x: f32, z: f32) -> Transform {
    terrain.lying(x, z, 0.35).with_scale(Vec3::splat(5.0))
}

/// Builds the street in front of the rider and clears it behind.
pub fn build(
    mut commands: Commands,
    art: Res<Art>,
    lamps: Res<Lamps>,
    cats: Res<cat::CatArt>,
    dogs: Res<dog::Dogs>,
    round: Res<Round>,
    terrain: Res<Terrain>,
    mut plan: ResMut<Plan>,
    rider: Single<&Transform, With<Rider>>,
    built: Query<(Entity, &Transform), (With<OfTheDay>, Without<Rider>)>,
) {
    let here = rider.translation.z;
    for (entity, transform) in &built {
        if transform.translation.z > here + BEHIND {
            commands.entity(entity).despawn();
        }
    }
    let mut builder = Builder {
        commands: &mut commands,
        art: &art,
        lamps: &lamps,
        terrain: &terrain,
    };
    let horizon = here - AHEAD;
    let houses = round.subscribers.len();
    let last = Terrain::tiles_per_day(houses) as i32 + AFTER;
    while plan.next_tile <= last && Terrain::middle(plan.next_tile) > horizon {
        let number = plan.next_tile;
        plan.next_tile += 1;
        builder.tile(number);
        let z = Terrain::middle(number);
        if number == Terrain::tiles_per_day(houses) as i32 {
            builder.slab(&art.finish, (-1.2, 13.0), (z, 1.0), 0.05, None);
        }
        if number % 2 == 0 {
            builder.greenery(z);
        } else if let Some(lot) = street::lot_at(z, houses) {
            builder.lot(lot, round.subscribers[lot], round.houses[lot]);
            // They do not get along.
            if !dogs.live_at(lot) {
                let front = &street::FRONTS[round.houses[lot]];
                cat::maybe_spawn(builder.commands, &cats, &terrain, lot, front);
            }
        }
    }
    while plan.things.front().is_some_and(|thing| thing.z > horizon) {
        if let Some(thing) = plan.things.pop_front() {
            builder.thing(thing);
        }
    }
}

struct Builder<'a, 'w, 's> {
    commands: &'a mut Commands<'w, 's>,
    art: &'a Art,
    lamps: &'a Lamps,
    terrain: &'a Terrain,
}

impl Builder<'_, '_, '_> {
    fn model(&mut self, scene: &Handle<WorldAsset>, transform: Transform) -> EntityCommands<'_> {
        self.commands
            .spawn((OfTheDay, WorldAssetRoot(scene.clone()), transform))
    }

    fn cube(
        &mut self,
        material: &Handle<StandardMaterial>,
        transform: Transform,
        marker: Option<usize>,
    ) -> EntityCommands<'_> {
        let mut entity = self.commands.spawn((
            OfTheDay,
            Mesh3d(self.art.cube.clone()),
            MeshMaterial3d(material.clone()),
            transform,
        ));
        if let Some(lot) = marker {
            entity.insert(Marker(lot));
        }
        entity
    }

    /// Covers a part of the ground, given as middle and size along x and z, up
    /// to `top` above the road. It must stay within a tile.
    fn slab(
        &mut self,
        material: &Handle<StandardMaterial>,
        (x, width): (f32, f32),
        (z, length): (f32, f32),
        top: f32,
        marker: Option<usize>,
    ) {
        const THICKNESS: f32 = 0.4;
        let transform = self
            .terrain
            .lying(x, z, top - THICKNESS / 2.0)
            .with_scale(Vec3::new(
                width,
                THICKNESS,
                length * self.terrain.stretch(z),
            ));
        // Nothing is below the ground.
        self.cube(material, transform, marker)
            .insert(NotShadowCaster);
    }

    /// The road and the ground on both sides.
    fn tile(&mut self, number: i32) {
        let art = self.art;
        let z = Terrain::middle(number);
        // The model is 2 long and wide, with the road surface at 0.1.
        let road = self.terrain.lying(0.0, z, -0.5).with_scale(Vec3::new(
            5.0,
            5.0,
            TILE / 2.0 * self.terrain.stretch(z),
        ));
        self.model(&art.road, road);
        self.slab(&art.pavement, (-6.4, 3.0), (z, TILE), 0.0, None);
        self.slab(&art.grass, (-39.0, 62.2), (z, TILE), -0.02, None);
        self.slab(&art.grass, (35.0, 60.0), (z, TILE), 0.0, None);
    }

    fn greenery(&mut self, z: f32) {
        let art = self.art;
        let mut random = rand::rng();
        for x in [12.0, 20.0] {
            let z = z + random.random_range(-4.0..4.0);
            let turn = Quat::from_rotation_y(random.random_range(0.0..6.0));
            let mut transform = self.terrain.lying(x, z, -0.2);
            transform.rotation *= turn;
            transform.scale = Vec3::splat(random.random_range(5.0..7.0));
            self.model(
                &art.trees[random.random_range(0..art.trees.len())],
                transform,
            );
        }
        if random.random_bool(0.5) {
            let transform = self.terrain.lying(-25.0, z, -0.2);
            self.model(
                &art.trees[random.random_range(0..art.trees.len())],
                transform.with_scale(Vec3::splat(7.0)),
            );
        }
        let lamp = self.terrain.standing(5.4, z, 0.0);
        let lamps = self.lamps;
        lamps.street(self.model(&art.lamp, lamp.with_scale(Vec3::splat(5.0))));
    }

    fn lot(&mut self, lot: usize, subscribes: bool, house: usize) {
        let art = self.art;
        let mut random = rand::rng();
        let z = street::lot_z(lot);
        // The models face positive z, and have a base that is left out.
        let place = self
            .terrain
            .standing(street::HOUSE_X, z, -0.5)
            .with_rotation(Quat::from_rotation_y(FRAC_PI_2))
            .with_scale(Vec3::splat(5.0));
        self.model(&art.houses[house], place);
        // On a slope, one end of the house would hang in the air without this.
        let foundation = self
            .terrain
            .standing(street::HOUSE_X, z, -1.98)
            .with_scale(Vec3::new(6.4, 4.0, 9.6));
        self.cube(&art.pavement, foundation, None);
        for side in [-1.0, 1.0] {
            if random.random_bool(0.6) {
                let z = z + side * random.random_range(3.6..5.0);
                let bush = self.terrain.standing(-12.6, z, 0.0);
                self.model(&art.bush, bush.with_scale(Vec3::splat(3.5)));
            }
        }

        let lawn = if subscribes { &art.lawn } else { &art.grass };
        for piece in Terrain::pieces(z + 7.75, z - 7.75) {
            self.slab(lawn, (-12.0, 8.2), piece, 0.01, None);
        }
        self.slab(&art.pavement, (-10.6, 5.6), (z, 1.6), 0.03, None);
        if !subscribes {
            return;
        }
        let light = self.terrain.standing(street::HOUSE_FRONT + 1.8, z, 3.0);
        self.commands.spawn((OfTheDay, self.lamps.porch(), light));
        let porch = (
            (street::HOUSE_FRONT + street::PORCH_EDGE) / 2.0,
            street::PORCH_EDGE - street::HOUSE_FRONT,
        );
        let mat = (z, street::PORCH_HALF_WIDTH * 2.0);
        self.slab(&art.waiting, porch, mat, 0.06, Some(lot));
        for (material, height, size, marker) in [
            (&art.white, 0.55, Vec3::new(0.12, 1.1, 0.12), None),
            (&art.white, 1.3, Vec3::new(0.75, 0.5, 0.5), None),
            (&art.waiting, 1.72, Vec3::new(0.7, 0.34, 0.12), Some(lot)),
        ] {
            let part = self
                .terrain
                .standing(street::MAILBOX_X, z + street::MAILBOX_Z, height);
            self.cube(material, part.with_scale(size), marker);
        }
    }

    fn thing(&mut self, thing: Thing) {
        let art = self.art;
        let (scene, scale, turn) = match thing.kind {
            Kind::Hydrant => (&art.hydrant, 5.0, 0.0),
            Kind::Bench => (&art.bench, 5.0, 1.0),
            Kind::Dumpster => (&art.dumpster, 3.2, 1.0),
            Kind::Car => (
                &art.cars[rand::rng().random_range(0..art.cars.len())],
                5.0,
                2.0,
            ),
            Kind::Bundle => (&art.bundle, 4.0, 0.0),
        };
        let mut transform = match thing.kind {
            Kind::Car => car(self.terrain, thing.x, thing.z),
            _ => self.terrain.lying(thing.x, thing.z, 0.0),
        };
        transform.rotation *= Quat::from_rotation_y(turn * FRAC_PI_2);
        transform.scale = Vec3::splat(scale);
        self.model(scene, transform).insert(Solid(thing.kind));
    }
}
