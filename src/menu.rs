//! The menus: main menu, devices, pause and the day's summary.

use bevy::{
    picking::events::{PointerClick, PointerMove},
    prelude::*,
};

use crate::{
    Screen,
    game::{DAYS, Round},
    sensors::{ConnectionState, Device, DeviceId, Sensors, Slot},
};

#[derive(Clone, Debug, PartialEq)]
enum Action {
    NewGame,
    NextDay,
    Resume,
    Devices,
    Effort,
    MainMenu,
    Quit,
    Select(Slot),
    Use(DeviceId),
    Release,
}

#[derive(Message)]
struct Activate(Action);

/// A choice in a menu. They are numbered from the top.
#[derive(Component, Clone)]
struct Item {
    index: usize,
    action: Action,
}

#[derive(Resource, Default)]
struct Cursor(usize);

/// The slot being changed on the devices screen.
#[derive(Resource)]
struct Selected(Slot);

#[derive(Component)]
struct Menu;

/// Shows a slot's current value.
#[derive(Component)]
struct Live(Slot);

const BUTTON: Color = Color::srgb(0.13, 0.17, 0.23);
const HIGHLIGHT: Color = Color::srgb(0.8, 0.25, 0.15);
const CHOSEN: Color = Color::srgb(0.2, 0.32, 0.48);
const PANEL: Color = Color::srgba(0.04, 0.06, 0.09, 0.9);
const DIM: Color = Color::srgb(0.7, 0.75, 0.8);
const RED: Color = Color::srgb(1.0, 0.5, 0.45);

pub fn plugin(app: &mut App) {
    app.init_resource::<Cursor>()
        .insert_resource(Selected(Slot::Trainer))
        .add_message::<Activate>()
        .add_systems(OnEnter(Screen::Menu), (reset_cursor, main_menu).chain())
        .add_systems(OnEnter(Screen::Paused), (reset_cursor, pause_menu).chain())
        .add_systems(OnEnter(Screen::Summary), (reset_cursor, summary).chain())
        .add_systems(OnEnter(Screen::Devices), (reset_cursor, start_scan))
        .add_systems(OnExit(Screen::Devices), stop_scan)
        .add_systems(
            Update,
            (
                navigate,
                act,
                devices.run_if(in_state(Screen::Devices)),
                live_values.run_if(in_state(Screen::Devices)),
                highlight,
            )
                .chain(),
        )
        .add_observer(hover)
        .add_observer(click);
}

fn reset_cursor(mut cursor: ResMut<Cursor>) {
    cursor.0 = 0;
}

fn start_scan(mut sensors: ResMut<Sensors>) {
    sensors.problem = None;
    // Makes the devices screen draw itself.
    sensors.revision += 1;
    sensors.scan(true);
}

fn stop_scan(mut sensors: ResMut<Sensors>) {
    sensors.scan(false);
}

/// Builds a menu from the top down.
struct Builder<'a, 'w> {
    panel: &'a mut ChildSpawnerCommands<'w>,
    items: usize,
}

impl Builder<'_, '_> {
    fn text(&mut self, text: impl Into<String>, size: f32, color: Color) {
        self.panel.spawn((
            Text::new(text),
            TextFont {
                font_size: FontSize::Px(size),
                ..default()
            },
            TextColor(color),
        ));
    }

    fn item(&mut self, text: impl Into<String>, action: Action) {
        self.item_with(text, action, None);
    }

    fn item_with(&mut self, text: impl Into<String>, action: Action, live: Option<Slot>) {
        let index = self.items;
        self.items += 1;
        self.panel
            .spawn((
                Item { index, action },
                Node {
                    width: percent(100),
                    justify_content: JustifyContent::SpaceBetween,
                    column_gap: px(30),
                    padding: UiRect::axes(px(18), px(8)),
                    border_radius: BorderRadius::all(px(8)),
                    ..default()
                },
                BackgroundColor(BUTTON),
            ))
            .with_children(|row| {
                let font = TextFont {
                    font_size: FontSize::Px(22.0),
                    ..default()
                };
                row.spawn((Text::new(text), font.clone()));
                if let Some(slot) = live {
                    row.spawn((Live(slot), Text::default(), font));
                }
            });
    }
}

fn build(commands: &mut Commands, screen: Screen, width: f32, fill: impl FnOnce(&mut Builder)) {
    commands
        .spawn((
            Menu,
            DespawnOnExit(screen),
            Node {
                width: percent(100),
                height: percent(100),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            GlobalZIndex(1),
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    width: px(width),
                    max_width: percent(96),
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    row_gap: px(8),
                    padding: UiRect::all(px(24)),
                    border_radius: BorderRadius::all(px(16)),
                    ..default()
                },
                BackgroundColor(PANEL),
            ))
            .with_children(|panel| fill(&mut Builder { panel, items: 0 }));
        });
}

fn effort_text(round: &Round) -> String {
    format!("Trainer resistance: {} %", round.effort)
}

fn main_menu(mut commands: Commands, round: Res<Round>, sensors: Res<Sensors>) {
    build(&mut commands, Screen::Menu, 620.0, |menu| {
        menu.text("VIRTUAL PAPER BOY", 46.0, Color::srgb(1.0, 0.85, 0.3));
        menu.text("Deliver to the houses with a red mat", 20.0, DIM);
        menu.item("Start the paper round", Action::NewGame);
        menu.item("Trainer and sensors", Action::Devices);
        menu.item(effort_text(&round), Action::Effort);
        menu.item("Quit", Action::Quit);
        if !sensors.has_rider() {
            menu.text("No trainer or sensor: W and S set your cadence", 18.0, RED);
        }
        menu.text("Left/Right: steer      Up/Down: change gear", 18.0, DIM);
        menu.text("Space: throw      Shift: brake      Esc: pause", 18.0, DIM);
    });
}

fn pause_menu(mut commands: Commands) {
    build(&mut commands, Screen::Paused, 460.0, |menu| {
        menu.text("PAUSED", 40.0, Color::WHITE);
        menu.item("Continue", Action::Resume);
        menu.item("End the game", Action::MainMenu);
    });
}

fn summary(mut commands: Commands, round: Res<Round>) {
    let result = &round.result;
    let week_done = result.finished && round.day + 1 == DAYS.len();
    let nobody_left = result.finished && round.subscriber_count() == 0;
    let title = if !result.finished {
        "GAME OVER".to_owned()
    } else if week_done {
        "THE WEEK IS DONE!".to_owned()
    } else if nobody_left {
        "NO CUSTOMERS LEFT".to_owned()
    } else {
        format!("{} IS DONE", DAYS[round.day].to_uppercase())
    };
    build(&mut commands, Screen::Summary, 620.0, |menu| {
        menu.text(title, 40.0, Color::srgb(1.0, 0.85, 0.3));
        menu.text(
            format!(
                "Delivered to {} of {} customers",
                result.delivered, result.customers
            ),
            24.0,
            Color::WHITE,
        );
        if result.finished {
            menu.text(
                format!("Customers lost: {}   New: {}", result.lost, result.gained),
                22.0,
                DIM,
            );
            menu.text(format!("Bonus: {}", result.bonus), 22.0, DIM);
        }
        let mut averages = format!("Average {:.1} km/h", result.average_speed);
        if let Some(power) = result.average_power {
            averages += &format!("   {power:.0} W");
        }
        if let Some(heart_rate) = result.average_heart_rate {
            averages += &format!("   {heart_rate:.0} bpm");
        }
        menu.text(averages, 22.0, DIM);
        menu.text(format!("Score: {}", round.score), 30.0, Color::WHITE);
        if result.finished && !week_done && !nobody_left {
            menu.item(format!("Ride on {}", DAYS[round.day + 1]), Action::NextDay);
        }
        menu.item("Main menu", Action::MainMenu);
    });
}

fn state_text(device: &Device) -> String {
    match &device.state {
        ConnectionState::Disconnected => "not connected".into(),
        ConnectionState::Connecting => "connecting...".into(),
        ConnectionState::Connected => "connected".into(),
        ConnectionState::Failed(problem) => format!("failed, retrying ({})", shorten(problem, 40)),
    }
}

fn shorten(text: &str, length: usize) -> String {
    if text.chars().count() <= length {
        return text.to_owned();
    }
    text.chars().take(length - 3).chain("...".chars()).collect()
}

/// Draws the devices screen again whenever something on it has changed.
fn devices(
    mut commands: Commands,
    sensors: Res<Sensors>,
    selected: Res<Selected>,
    old: Query<Entity, With<Menu>>,
    mut cursor: ResMut<Cursor>,
    mut drawn: Local<Option<u32>>,
) {
    if !old.is_empty() && *drawn == Some(sensors.revision) && !selected.is_changed() {
        return;
    }
    *drawn = Some(sensors.revision);
    for menu in &old {
        commands.entity(menu).despawn();
    }
    let mut count = 0;
    build(&mut commands, Screen::Devices, 940.0, |menu| {
        menu.text("TRAINER AND SENSORS", 34.0, Color::srgb(1.0, 0.85, 0.3));
        for slot in Slot::ALL {
            let text = match sensors.slot(slot) {
                Some(device) => format!(
                    "{}: {} - {}",
                    slot.label(),
                    shorten(&device.info.name, 24),
                    state_text(device)
                ),
                None => format!("{}: none chosen", slot.label()),
            };
            menu.item_with(text, Action::Select(slot), Some(slot));
        }

        let slot = selected.0;
        let used = sensors.slot(slot).map(|device| &device.info.id);
        menu.text(format!("Choose for {}:", slot.label()), 22.0, Color::WHITE);
        let mut any = false;
        for device in sensors.devices.values() {
            if slot.fits(&device.info) && used != Some(&device.info.id) {
                any = true;
                menu.item(
                    format!(
                        "{} ({})",
                        shorten(&device.info.name, 40),
                        device.info.via.label()
                    ),
                    Action::Use(device.info.id.clone()),
                );
            }
        }
        if used.is_some() {
            menu.item("Disconnect", Action::Release);
        } else if !any {
            menu.text(
                "Searching... Pedal or put on the strap to wake it up",
                20.0,
                DIM,
            );
        }
        if let Some(problem) = &sensors.problem {
            menu.text(shorten(problem, 80), 18.0, RED);
        }
        menu.item("Back", Action::MainMenu);
        count = menu.items;
    });
    cursor.0 = cursor.0.min(count - 1);
}

fn live_values(sensors: Res<Sensors>, mut texts: Query<(&Live, &mut Text)>) {
    let show = |value: Option<f32>, unit: &str| {
        value.map_or_else(String::new, |value| format!("{value:.0} {unit}"))
    };
    for (live, mut text) in &mut texts {
        let new = match live.0 {
            Slot::Trainer => String::new(),
            Slot::Power => show(sensors.power(), "W"),
            Slot::Cadence => show(sensors.cadence(), "rpm"),
            Slot::HeartRate => show(sensors.heart_rate(), "bpm"),
        };
        let new = if new.is_empty() || sensors.slot(live.0).is_some() {
            new
        } else {
            format!("{new}, from another device")
        };
        if text.0 != new {
            text.0 = new;
        }
    }
}

fn navigate(
    keys: Res<ButtonInput<KeyCode>>,
    screen: Res<State<Screen>>,
    items: Query<&Item>,
    mut cursor: ResMut<Cursor>,
    mut activate: MessageWriter<Activate>,
) {
    let count = items.iter().count();
    if count == 0 {
        return;
    }
    if keys.just_pressed(KeyCode::ArrowDown) {
        cursor.0 = (cursor.0 + 1) % count;
    }
    if keys.just_pressed(KeyCode::ArrowUp) {
        cursor.0 = (cursor.0 + count - 1) % count;
    }
    if keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter])
        && let Some(item) = items.iter().find(|item| item.index == cursor.0)
    {
        activate.write(Activate(item.action.clone()));
    }
    if keys.just_pressed(KeyCode::Escape) {
        match screen.get() {
            Screen::Devices => {
                activate.write(Activate(Action::MainMenu));
            }
            Screen::Paused => {
                activate.write(Activate(Action::Resume));
            }
            _ => {}
        }
    }
}

/// Only a moving mouse takes over from the arrow keys.
fn hover(event: On<PointerMove>, items: Query<&Item>, mut cursor: ResMut<Cursor>) {
    if let Ok(item) = items.get(event.entity) {
        cursor.0 = item.index;
    }
}

fn click(event: On<PointerClick>, items: Query<&Item>, mut activate: MessageWriter<Activate>) {
    if let Ok(item) = items.get(event.entity) {
        activate.write(Activate(item.action.clone()));
    }
}

fn act(
    mut activations: MessageReader<Activate>,
    mut commands: Commands,
    mut round: ResMut<Round>,
    mut sensors: ResMut<Sensors>,
    mut selected: ResMut<Selected>,
    mut cursor: ResMut<Cursor>,
    mut next: ResMut<NextState<Screen>>,
    items: Query<(&Item, &Children)>,
    mut exit: MessageWriter<AppExit>,
) {
    for Activate(action) in activations.read() {
        match action {
            Action::NewGame => {
                round.restart();
                next.set(Screen::NewDay);
            }
            Action::NextDay => {
                round.day += 1;
                next.set(Screen::NewDay);
            }
            Action::Resume => next.set(Screen::Riding),
            Action::Devices => next.set(Screen::Devices),
            Action::Effort => {
                round.effort = match round.effort {
                    150.. => 50,
                    effort => effort + 25,
                };
                for (item, children) in &items {
                    if item.action == Action::Effort {
                        commands
                            .entity(children[0])
                            .insert(Text::new(effort_text(&round)));
                    }
                }
            }
            Action::MainMenu => next.set(Screen::Menu),
            Action::Quit => {
                exit.write(AppExit::Success);
            }
            Action::Select(slot) => selected.0 = *slot,
            Action::Use(id) => {
                sensors.assign(selected.0, Some(id.clone()));
                // Another Enter must not connect to the next device.
                cursor.0 = selected.0 as usize;
            }
            Action::Release => sensors.assign(selected.0, None),
        }
    }
}

fn highlight(
    cursor: Res<Cursor>,
    selected: Res<Selected>,
    mut items: Query<(&Item, &mut BackgroundColor)>,
) {
    for (item, mut color) in &mut items {
        color.set_if_neq(BackgroundColor(if item.index == cursor.0 {
            HIGHLIGHT
        } else if item.action == Action::Select(selected.0) {
            CHOSEN
        } else {
            BUTTON
        }));
    }
}
