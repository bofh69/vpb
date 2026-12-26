//! The menus: main menu, devices, workout, pause and the day's summary.

use std::{
    path::PathBuf,
    sync::{Mutex, mpsc},
};

use bevy::{
    ecs::system::NonSendMarker,
    input::mouse::{AccumulatedMouseScroll, MouseScrollUnit},
    picking::events::{PointerClick, PointerMove},
    prelude::*,
    tasks::AsyncComputeTaskPool,
    window::{PrimaryWindow, WindowMode},
};

use crate::{
    Screen,
    controls::Controls,
    credits,
    game::{DAYS, Round, terrain, workout::Workout},
    sensors::{ConnectionState, Device, DeviceId, Sensors, Slot, ride::RideButtons},
    settings,
};

#[derive(Clone, Debug, PartialEq)]
enum Action {
    NewGame,
    NextDay,
    Resume,
    Devices,
    Workout,
    ChooseFile,
    /// Shows the list of recent workouts.
    Recent,
    Open(PathBuf),
    /// Back from that list.
    Hills,
    NoWorkout,
    Effort,
    Ftp,
    Dogs,
    Light,
    Mode,
    ErgPower,
    Credits,
    MainMenu,
    Quit,
    Select(Slot),
    Use(DeviceId),
    Release,
}

impl Action {
    /// The text of a choice that shows a setting.
    fn setting(&self, round: &Round) -> Option<String> {
        match self {
            Self::Effort => Some(format!(
                "Trainer resistance: < {} % >",
                round.settings.effort
            )),
            Self::Ftp => Some(format!("Your FTP: < {} W >", round.settings.ftp)),
            Self::Dogs => Some(format!(
                "Dogs during the workout: < {} >",
                if round.settings.workout_dogs {
                    "on"
                } else {
                    "off"
                }
            )),
            Self::Light => Some(format!(
                "Light: < {} >",
                if round.settings.night { "night" } else { "day" }
            )),
            Self::Mode => Some(format!(
                "Trainer mode: < {} >",
                if round.settings.erg {
                    "ERG, steady power"
                } else {
                    "hills and gears"
                }
            )),
            Self::ErgPower => Some(format!(
                "ERG power without a workout: < {} W >",
                round.settings.erg_power
            )),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum How {
    /// Enter or a click.
    Choose,
    Less,
    More,
}

#[derive(Message)]
struct Activate(Action, How);

/// The dialog for choosing a workout file.
#[derive(Resource, Default)]
struct FileDialog {
    answer: Option<Mutex<mpsc::Receiver<Option<PathBuf>>>>,
    problem: Option<String>,
    redraw: bool,
    /// Shows the recent workouts instead.
    recent: bool,
}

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

/// The list on the credits screen.
#[derive(Component)]
struct Scroll {
    lines: Vec<String>,
    /// The first line shown.
    top: f32,
    /// How long up or down has been held, in seconds.
    held: f32,
}

/// Shows which lines are seen.
#[derive(Component)]
struct Place;

/// How many lines are shown at a time, and how many pass in a second.
const LINES: usize = 20;
const SCROLL_SPEED: f32 = 40.0;
/// How long to hold before it scrolls by itself, in seconds.
const HOLD: f32 = 0.35;

const BUTTON: Color = Color::srgb(0.13, 0.17, 0.23);
const HIGHLIGHT: Color = Color::srgb(0.8, 0.25, 0.15);
const CHOSEN: Color = Color::srgb(0.2, 0.32, 0.48);
const PANEL: Color = Color::srgba(0.04, 0.06, 0.09, 0.9);
const DIM: Color = Color::srgb(0.7, 0.75, 0.8);
const RED: Color = Color::srgb(1.0, 0.5, 0.45);

pub fn plugin(app: &mut App) {
    app.init_resource::<Cursor>()
        .insert_resource(Selected(Slot::Trainer))
        .init_resource::<FileDialog>()
        .add_message::<Activate>()
        .add_systems(Startup, reconnect)
        .add_systems(OnEnter(Screen::Menu), (reset_cursor, main_menu).chain())
        .add_systems(OnEnter(Screen::Paused), (reset_cursor, pause_menu).chain())
        .add_systems(OnEnter(Screen::Summary), (reset_cursor, summary).chain())
        .add_systems(OnEnter(Screen::Devices), (reset_cursor, start_scan))
        .add_systems(OnExit(Screen::Devices), stop_scan)
        .add_systems(OnEnter(Screen::Workout), reset_cursor)
        .add_systems(OnEnter(Screen::Credits), (reset_cursor, credits_screen))
        .add_systems(
            Update,
            (
                navigate,
                act,
                (redraw_main_menu, main_menu)
                    .chain()
                    .run_if(in_state(Screen::Menu))
                    .run_if(main_menu_changed),
                devices.run_if(in_state(Screen::Devices)),
                (take_file, workout_screen)
                    .chain()
                    .run_if(in_state(Screen::Workout)),
                live_values.run_if(in_state(Screen::Devices)),
                scroll.run_if(in_state(Screen::Credits)),
                make_room.run_if(resource_changed::<FileDialog>),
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

/// Uses the same trainer and sensors as last time.
fn reconnect(round: Res<Round>, mut sensors: ResMut<Sensors>) {
    sensors.expect(round.settings.sensors.clone());
}

fn start_scan(mut sensors: ResMut<Sensors>) {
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

    /// Draws a workout as bars, coloured by which way the road goes.
    fn chart(&mut self, workout: &Workout) {
        const BARS: usize = 100;
        self.panel
            .spawn(Node {
                width: percent(100),
                height: px(110),
                align_items: AlignItems::FlexEnd,
                column_gap: px(1),
                margin: UiRect::vertical(px(6)),
                ..default()
            })
            .with_children(|chart| {
                for i in 0..BARS {
                    let seconds = workout.seconds() * (i as f32 + 0.5) / BARS as f32;
                    let effort = workout.effort_at(seconds);
                    let grade = effort.map_or(0.0, terrain::grade_for);
                    let color = if grade > 0.01 {
                        Color::srgb(0.95, 0.45, 0.2)
                    } else if grade < -0.005 {
                        Color::srgb(0.3, 0.6, 0.95)
                    } else {
                        Color::srgb(0.4, 0.75, 0.45)
                    };
                    chart.spawn((
                        Node {
                            flex_grow: 1.0,
                            height: percent((effort.unwrap_or(0.5) * 65.0).min(100.0)),
                            ..default()
                        },
                        BackgroundColor(color),
                    ));
                }
            });
    }

    fn item(&mut self, text: impl Into<String>, action: Action) {
        self.item_with(text, action, None);
    }

    fn setting(&mut self, round: &Round, action: Action) {
        self.item(action.setting(round).unwrap_or_default(), action);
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

/// Whether the help should be about something else than it was, or a choice has
/// appeared or gone.
fn main_menu_changed(
    new: Query<(), Added<Gamepad>>,
    mut gone: RemovedComponents<Gamepad>,
    round: Res<Round>,
    sensors: Res<Sensors>,
    mut shown: Local<(bool, u32)>,
) -> bool {
    let now = (round.settings.erg, sensors.revision);
    std::mem::replace(&mut *shown, now) != now || gone.read().count() > 0 || !new.is_empty()
}

fn redraw_main_menu(mut commands: Commands, old: Query<Entity, With<Menu>>) {
    for menu in &old {
        commands.entity(menu).despawn();
    }
}

fn main_menu(
    mut commands: Commands,
    round: Res<Round>,
    sensors: Res<Sensors>,
    pads: Query<(), With<Gamepad>>,
) {
    let controller = !pads.is_empty();
    let zwift_ride = sensors.slot(Slot::Buttons).is_some();
    build(&mut commands, Screen::Menu, 620.0, |menu| {
        menu.text("VIRTUAL PAPER BOY", 46.0, Color::srgb(1.0, 0.85, 0.3));
        menu.text("Deliver to the houses with a red mat", 20.0, DIM);
        menu.item("Start the paper round", Action::NewGame);
        let devices = sensors.in_use();
        let missing: Vec<&str> = devices
            .iter()
            .filter(|(_, connected)| !connected)
            .map(|(chosen, _)| chosen.name.as_str())
            .collect();
        let count = if devices.is_empty() {
            String::new()
        } else {
            format!(
                ": {} of {} connected",
                devices.len() - missing.len(),
                devices.len()
            )
        };
        menu.item(format!("Trainer and sensors{count}"), Action::Devices);
        let hills = round
            .workout
            .as_ref()
            .map_or("flat", |workout| workout.name.as_str());
        menu.item(format!("Hills: {}", shorten(hills, 30)), Action::Workout);
        menu.setting(&round, Action::Mode);
        if round.settings.erg {
            menu.setting(&round, Action::ErgPower);
        }
        menu.setting(&round, Action::Effort);
        menu.setting(&round, Action::Light);
        menu.item("Credits", Action::Credits);
        menu.item("Quit", Action::Quit);
        if !missing.is_empty() {
            let names = shorten(&missing.join(", "), 42);
            menu.text(format!("Searching for {names}"), 18.0, DIM);
        }
        if !sensors.has_rider() {
            let how = if zwift_ride {
                "up and down set"
            } else if controller {
                "right stick sets"
            } else {
                "W and S set"
            };
            menu.text(
                format!("No trainer or sensor: {how} your cadence"),
                18.0,
                RED,
            );
        }
        let shift = if round.settings.erg {
            "change power"
        } else {
            "change gear"
        };
        let help: [String; 3] = if zwift_ride {
            [
                format!("Paddles out: steer      Shifters: {shift}"),
                "Z, bolts: throw      Y: throw hard, at windows".into(),
                "Paddles in: brake      B: pause".into(),
            ]
        } else if controller {
            [
                format!("Left stick: steer      LB/RB: {shift}"),
                "A: throw      X: throw hard, at windows".into(),
                "LT: brake      Start: pause".into(),
            ]
        } else {
            [
                format!("Left/Right: steer      Up/Down: {shift}"),
                "Space: throw      E: throw hard, at windows".into(),
                "Shift: brake      Esc: pause".into(),
            ]
        };
        for line in help {
            menu.text(line, 18.0, DIM);
        }
    });
}

fn credits_screen(mut commands: Commands) {
    build(&mut commands, Screen::Credits, 1120.0, |menu| {
        menu.text("CREDITS", 34.0, Color::srgb(1.0, 0.85, 0.3));
        let font = TextFont {
            font_size: FontSize::Px(17.0),
            ..default()
        };
        menu.panel.spawn((
            Scroll {
                lines: credits::lines(),
                top: 0.0,
                held: 0.0,
            },
            Text::default(),
            TextLayout::no_wrap(),
            font.clone(),
            Node {
                width: percent(100),
                ..default()
            },
        ));
        menu.panel
            .spawn((Place, Text::default(), font, TextColor(DIM)));
        menu.item("Back", Action::MainMenu);
    });
}

/// Up and down go one line, or many when held. Left and right turn the page.
fn scroll(
    time: Res<Time<Real>>,
    controls: Res<Controls>,
    wheel: Res<AccumulatedMouseScroll>,
    list: Single<(&mut Scroll, &mut Text)>,
    mut place: Single<&mut Text, (With<Place>, Without<Scroll>)>,
) {
    let (mut list, mut text) = list.into_inner();
    let press = |more: bool, less: bool| f32::from(more) - f32::from(less);
    let mut by = press(controls.down, controls.up);
    by += press(controls.right, controls.left) * LINES as f32;
    by -= match wheel.unit {
        MouseScrollUnit::Line => wheel.delta.y * 3.0,
        MouseScrollUnit::Pixel => wheel.delta.y / 20.0,
    };
    list.held = if controls.scroll == 0.0 {
        0.0
    } else {
        list.held + time.delta_secs()
    };
    if list.held > HOLD {
        by -= controls.scroll * SCROLL_SPEED * time.delta_secs();
    }
    let last = list.lines.len().saturating_sub(LINES);
    list.top = (list.top + by).clamp(0.0, last as f32);
    let top = list.top.round() as usize;
    let end = (top + LINES).min(list.lines.len());
    let shown = list.lines[top..end].join("\n");
    if text.0 != shown {
        text.0 = shown;
        place.0 = format!(
            "{} to {end} of {}      Up/Down: scroll      Left/Right: turn the page",
            top + 1,
            list.lines.len()
        );
    }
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
                None => match &sensors.chosen()[slot as usize] {
                    Some(chosen) => format!(
                        "{}: {} - searching...",
                        slot.label(),
                        shorten(&chosen.name, 24)
                    ),
                    None => format!("{}: none chosen", slot.label()),
                },
            };
            menu.item_with(text, Action::Select(slot), Some(slot));
        }

        let slot = selected.0;
        let used = sensors.chosen()[slot as usize]
            .as_ref()
            .map(|chosen| &chosen.id);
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
            let text = if sensors.slot(slot).is_some() {
                "Disconnect"
            } else {
                "Forget it"
            };
            menu.item(text, Action::Release);
        }
        if sensors.slot(slot).is_none() && !any {
            let how = match slot {
                Slot::Buttons => "Press a button on it",
                _ => "Pedal or put on the strap",
            };
            menu.text(format!("Searching... {how} to wake it up"), 20.0, DIM);
        }
        if let Some(problem) = &sensors.problem {
            menu.text(shorten(problem, 80), 18.0, RED);
        }
        menu.item("Back", Action::MainMenu);
        count = menu.items;
    });
    cursor.0 = cursor.0.min(count - 1);
}

fn live_values(
    sensors: Res<Sensors>,
    buttons: Res<RideButtons>,
    mut texts: Query<(&Live, &mut Text)>,
) {
    let show = |value: Option<f32>, unit: &str| {
        value.map_or_else(String::new, |value| format!("{value:.0} {unit}"))
    };
    for (live, mut text) in &mut texts {
        let new = match live.0 {
            Slot::Trainer => String::new(),
            Slot::Power => show(sensors.power(), "W"),
            Slot::Cadence => show(sensors.cadence(), "rpm"),
            Slot::HeartRate => show(sensors.heart_rate(), "bpm"),
            Slot::Buttons => buttons.names(),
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

/// Leaves full screen while the file dialog is open, as it could end up behind.
fn make_room(
    dialog: Res<FileDialog>,
    mut window: Single<&mut Window, With<PrimaryWindow>>,
    mut before: Local<Option<WindowMode>>,
) {
    if dialog.answer.is_some() {
        if before.is_none() && window.mode != WindowMode::Windowed {
            *before = Some(window.mode);
            window.mode = WindowMode::Windowed;
        }
    } else if let Some(mode) = before.take() {
        window.mode = mode;
    }
}

/// Opens the system's file dialog. Some systems need that done on the main
/// thread, which the marker ensures.
fn open_dialog(dialog: &mut FileDialog, start: Option<PathBuf>, _: &NonSendMarker) {
    if dialog.answer.is_some() {
        return;
    }
    let mut window = rfd::AsyncFileDialog::new()
        .set_title("Choose a Zwift workout")
        .add_filter("Zwift workouts", &["zwo", "ZWO"]);
    // Where Zwift keeps them, unless one was chosen elsewhere.
    let zwift = || Some(dirs::document_dir()?.join("Zwift").join("Workouts"));
    let folder = start.and_then(|file| Some(file.parent()?.to_owned()));
    if let Some(folder) = folder.or_else(zwift).filter(|folder| folder.is_dir()) {
        window = window.set_directory(folder);
    }
    let file = window.pick_file();
    let (sender, answer) = mpsc::channel();
    AsyncComputeTaskPool::get()
        .spawn(async move {
            let path = file.await.map(|file| file.path().to_owned());
            let _ = sender.send(path);
        })
        .detach();
    dialog.answer = Some(Mutex::new(answer));
}

/// Loads the file once it has been chosen in the dialog.
fn take_file(mut dialog: ResMut<FileDialog>, mut round: ResMut<Round>) {
    let Some(answer) = &mut dialog.answer else {
        return;
    };
    let path = match answer.get_mut().map(|answer| answer.try_recv()) {
        Ok(Err(mpsc::TryRecvError::Empty)) => return,
        Ok(Ok(path)) => path,
        _ => None,
    };
    dialog.answer = None;
    dialog.redraw = true;
    dialog.problem = None;
    // Without a path, the dialog was cancelled.
    if let Some(path) = path {
        dialog.problem = use_workout(&mut round, path).err();
    }
}

fn use_workout(round: &mut Round, path: PathBuf) -> Result<(), String> {
    round.workout = Some(Workout::open(&path)?);
    round.settings.use_workout(path);
    round.settings.save();
    Ok(())
}

/// The recent workouts that can be changed to. Files may have been removed.
fn other_workouts(round: &Round) -> Vec<(PathBuf, Workout)> {
    round
        .settings
        .recent
        .iter()
        .filter(|path| round.settings.workout.as_ref() != Some(*path))
        .filter_map(|path| Some((path.clone(), Workout::open(path).ok()?)))
        .collect()
}

fn workout_screen(
    mut commands: Commands,
    round: Res<Round>,
    mut dialog: ResMut<FileDialog>,
    old: Query<Entity, With<Menu>>,
    mut cursor: ResMut<Cursor>,
) {
    if !old.is_empty() && !dialog.redraw {
        return;
    }
    dialog.redraw = false;
    for menu in &old {
        commands.entity(menu).despawn();
    }
    let mut count = 0;
    let recent = other_workouts(&round);
    if dialog.recent {
        build(&mut commands, Screen::Workout, 760.0, |menu| {
            menu.text("RECENT WORKOUTS", 34.0, Color::srgb(1.0, 0.85, 0.3));
            for (path, workout) in recent {
                let minutes = workout.seconds() / 60.0;
                let name = shorten(&workout.name, 42);
                menu.item(format!("{name} ({minutes:.0} min)"), Action::Open(path));
            }
            menu.item("Back", Action::Hills);
            count = menu.items;
        });
        cursor.0 = cursor.0.min(count - 1);
        return;
    }
    build(&mut commands, Screen::Workout, 760.0, |menu| {
        menu.text("HILLS", 34.0, Color::srgb(1.0, 0.85, 0.3));
        if let Some(workout) = &round.workout {
            menu.text(shorten(&workout.name, 45), 24.0, Color::WHITE);
            menu.text(
                format!("{:.0} minutes, over the week", workout.seconds() / 60.0),
                20.0,
                DIM,
            );
            menu.chart(workout);
        } else {
            menu.text(
                "The road is flat. Choose a Zwift workout (.zwo) to get hills:",
                20.0,
                DIM,
            );
            menu.text(
                "uphill where it is hard, downhill where it is easy",
                20.0,
                DIM,
            );
        }
        if !recent.is_empty() {
            menu.item("Recent workouts...", Action::Recent);
        }
        menu.item("Choose a workout file...", Action::ChooseFile);
        if round.workout.is_some() {
            menu.item("No workout, flat road", Action::NoWorkout);
        }
        menu.setting(&round, Action::Ftp);
        menu.text(
            "The power you can hold for an hour. Left/Right changes it",
            18.0,
            DIM,
        );
        if round.workout.is_some() {
            menu.setting(&round, Action::Dogs);
        }
        if let Some(problem) = &dialog.problem {
            menu.text(shorten(problem, 65), 18.0, RED);
        }
        menu.item("Back", Action::MainMenu);
        count = menu.items;
    });
    cursor.0 = cursor.0.min(count - 1);
}

fn navigate(
    controls: Res<Controls>,
    screen: Res<State<Screen>>,
    round: Res<Round>,
    dialog: Res<FileDialog>,
    items: Query<&Item>,
    mut cursor: ResMut<Cursor>,
    mut activate: MessageWriter<Activate>,
) {
    let count = items.iter().count();
    if count == 0 {
        return;
    }
    if controls.down {
        cursor.0 = (cursor.0 + 1) % count;
    }
    if controls.up {
        cursor.0 = (cursor.0 + count - 1) % count;
    }
    if controls.choose
        && let Some(item) = items.iter().find(|item| item.index == cursor.0)
    {
        activate.write(Activate(item.action.clone(), How::Choose));
    }
    for (pressed, how) in [(controls.left, How::Less), (controls.right, How::More)] {
        if pressed
            && let Some(item) = items.iter().find(|item| item.index == cursor.0)
            && item.action.setting(&round).is_some()
        {
            activate.write(Activate(item.action.clone(), how));
        }
    }
    if controls.back {
        match screen.get() {
            Screen::Workout if dialog.recent => {
                activate.write(Activate(Action::Hills, How::Choose));
            }
            Screen::Devices | Screen::Workout | Screen::Credits => {
                activate.write(Activate(Action::MainMenu, How::Choose));
            }
            Screen::Paused => {
                activate.write(Activate(Action::Resume, How::Choose));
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
        activate.write(Activate(item.action.clone(), How::Choose));
    }
}

/// The next value of a setting. Choosing it steps up and starts over at the end.
fn step(value: u32, how: How, size: u32, range: std::ops::RangeInclusive<u32>) -> u32 {
    match how {
        How::Less => value.saturating_sub(size).max(*range.start()),
        How::Choose if value >= *range.end() => *range.start(),
        _ => (value + size).min(*range.end()),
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
    mut dialog: ResMut<FileDialog>,
    main_thread: NonSendMarker,
    items: Query<(&Item, &Children)>,
    mut exit: MessageWriter<AppExit>,
) {
    for Activate(action, how) in activations.read() {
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
            Action::Workout => {
                dialog.problem = None;
                dialog.recent = false;
                next.set(Screen::Workout);
            }
            Action::ChooseFile => {
                open_dialog(&mut dialog, round.settings.workout.clone(), &main_thread);
            }
            Action::Recent | Action::Hills | Action::Open(_) => {
                dialog.problem = match action {
                    Action::Open(path) => use_workout(&mut round, path.clone()).err(),
                    _ => None,
                };
                dialog.recent = *action == Action::Recent;
                dialog.redraw = true;
                cursor.0 = 0;
            }
            Action::NoWorkout => {
                round.workout = None;
                round.settings.workout = None;
                round.settings.save();
                dialog.redraw = true;
            }
            Action::Effort
            | Action::Ftp
            | Action::Dogs
            | Action::Light
            | Action::Mode
            | Action::ErgPower => {
                let settings = &mut round.settings;
                match action {
                    Action::Effort => {
                        settings.effort = step(settings.effort, *how, 25, settings::EFFORT);
                    }
                    Action::Ftp => settings.ftp = step(settings.ftp, *how, 5, settings::FTP),
                    Action::Mode => settings.erg = !settings.erg,
                    Action::ErgPower => {
                        settings.erg_power = step(settings.erg_power, *how, 5, settings::ERG_POWER);
                    }
                    Action::Light => settings.night = !settings.night,
                    _ => settings.workout_dogs = !settings.workout_dogs,
                }
                settings.save();
                for (item, children) in &items {
                    if item.action == *action
                        && let Some(text) = action.setting(&round)
                    {
                        commands.entity(children[0]).insert(Text::new(text));
                    }
                }
            }
            Action::Credits => next.set(Screen::Credits),
            Action::MainMenu => next.set(Screen::Menu),
            Action::Quit => {
                exit.write(AppExit::Success);
            }
            Action::Select(slot) => selected.0 = *slot,
            Action::Use(id) => {
                sensors.assign(selected.0, Some(id.clone()));
                remember(&mut round, &sensors);
                // Another Enter must not connect to the next device.
                cursor.0 = selected.0 as usize;
            }
            Action::Release => {
                sensors.assign(selected.0, None);
                remember(&mut round, &sensors);
            }
        }
    }
}

/// Saves which trainer and sensors to connect to next time.
fn remember(round: &mut Round, sensors: &Sensors) {
    round.settings.sensors = sensors.chosen().clone();
    round.settings.save();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_stay_in_range() {
        let range = || 50..=150;
        assert_eq!(step(100, How::More, 25, range()), 125);
        assert_eq!(step(150, How::More, 25, range()), 150);
        assert_eq!(step(150, How::Choose, 25, range()), 50);
        assert_eq!(step(50, How::Less, 25, range()), 50);
    }

    #[test]
    fn the_credits_scroll_to_both_ends() {
        use std::time::Duration;

        let mut app = App::new();
        app.init_resource::<Time<Real>>()
            .init_resource::<Controls>()
            .init_resource::<AccumulatedMouseScroll>()
            .add_systems(Startup, credits_screen)
            .add_systems(Update, scroll);
        let mut go = |controls: Controls, frames: usize| {
            app.insert_resource(controls);
            for _ in 0..frames {
                app.world_mut()
                    .resource_mut::<Time<Real>>()
                    .advance_by(Duration::from_millis(20));
                app.update();
            }
            let world = app.world_mut();
            let mut texts = world.query_filtered::<&Text, With<Scroll>>();
            texts.single(world).expect("one list").0.clone()
        };
        let nothing = Controls::default;
        let lines = credits::lines();
        let page = |top: usize| lines[top..top + LINES].join("\n");
        assert_eq!(go(nothing(), 1), page(0));
        let up = Controls {
            up: true,
            ..default()
        };
        assert_eq!(go(up, 1), page(0));
        let down = Controls {
            down: true,
            ..default()
        };
        assert_eq!(go(down, 1), page(1));
        let right = Controls {
            right: true,
            ..default()
        };
        assert_eq!(go(right, 1), page(1 + LINES));
        let hold = Controls {
            scroll: -1.0,
            ..default()
        };
        assert_eq!(go(hold, 2000), page(lines.len() - LINES));
        let hold = Controls {
            scroll: 1.0,
            ..default()
        };
        assert_eq!(go(hold, 2000), page(0));
    }

    #[test]
    fn long_texts_are_cut() {
        assert_eq!(shorten("short", 10), "short");
        assert_eq!(shorten("åäöåäöåäöåäö", 6), "åäö...");
    }
}
