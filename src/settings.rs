//! Remembers the rider's choices between games.

use std::{fs, io, path::PathBuf};

use bevy::log::warn;

use crate::sensors::{Chosen, DeviceId, Slot};

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// The power the rider can hold for an hour, in watts.
    pub ftp: u32,
    /// Scales the trainer's load, in percent.
    pub effort: u32,
    pub workout: Option<PathBuf>,
    /// Whether dogs give chase during a workout too.
    pub workout_dogs: bool,
    pub night: bool,
    /// Whether the trainer holds a steady power, whatever the gear and cadence.
    pub erg: bool,
    /// The power for that where no workout decides it, in watts.
    pub erg_power: u32,
    /// What to connect to, in the order of `Slot::ALL`.
    pub sensors: [Option<Chosen>; Slot::ALL.len()],
    /// The latest workouts, with the last one first.
    pub recent: Vec<PathBuf>,
    /// Where to save. Settings that were not loaded are never saved.
    file: Option<PathBuf>,
}

/// How many workouts to remember.
const RECENT: usize = 9;

impl Default for Settings {
    fn default() -> Self {
        Self {
            ftp: 200,
            effort: 100,
            workout: None,
            workout_dogs: true,
            night: false,
            erg: false,
            erg_power: 120,
            sensors: Default::default(),
            recent: Vec::new(),
            file: None,
        }
    }
}

pub const FTP: std::ops::RangeInclusive<u32> = 50..=500;
pub const ERG_POWER: std::ops::RangeInclusive<u32> = 50..=400;
pub const EFFORT: std::ops::RangeInclusive<u32> = 50..=150;

/// The name of a slot in the file.
fn slot_key(slot: Slot) -> &'static str {
    match slot {
        Slot::Trainer => "sensor_trainer",
        Slot::Power => "sensor_power",
        Slot::Cadence => "sensor_cadence",
        Slot::HeartRate => "sensor_heart_rate",
        Slot::Buttons => "sensor_buttons",
    }
}

impl Settings {
    /// Falls back to the defaults for anything missing or unreadable.
    pub fn load() -> Self {
        dirs::config_dir()
            .map(|folder| Self::load_from(folder.join("vpb").join("settings.txt")))
            .unwrap_or_default()
    }

    pub fn load_from(file: PathBuf) -> Self {
        let text = fs::read_to_string(&file).unwrap_or_default();
        Self {
            file: Some(file),
            ..Self::parse(&text)
        }
    }

    /// Uses a workout, and puts it first among the recent ones.
    pub fn use_workout(&mut self, workout: PathBuf) {
        self.recent.retain(|recent| *recent != workout);
        self.recent.insert(0, workout.clone());
        self.recent.truncate(RECENT);
        self.workout = Some(workout);
    }

    pub fn save(&self) {
        let write = |file: &PathBuf| -> io::Result<()> {
            if let Some(folder) = file.parent() {
                fs::create_dir_all(folder)?;
            }
            fs::write(file, self.to_text())
        };
        if let Some(Err(error)) = self.file.as_ref().map(write) {
            warn!("could not save the settings: {error}");
        }
    }

    fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            let number = || value.trim().parse::<u32>().ok();
            match key.trim() {
                "ftp" => settings.ftp = number().filter(|ftp| FTP.contains(ftp)).unwrap_or(200),
                "effort" => {
                    settings.effort = number()
                        .filter(|effort| EFFORT.contains(effort))
                        .unwrap_or(100);
                }
                "workout_dogs" => settings.workout_dogs = value.trim() != "off",
                "light" => settings.night = value.trim() == "night",
                "trainer_mode" => settings.erg = value.trim() == "erg",
                "erg_power" => {
                    settings.erg_power = number()
                        .filter(|power| ERG_POWER.contains(power))
                        .unwrap_or(120);
                }
                "workout" => settings.workout = Some(value.into()),
                "recent" if settings.recent.len() < RECENT => settings.recent.push(value.into()),
                other => {
                    let slot = Slot::ALL.into_iter().find(|slot| slot_key(*slot) == other);
                    if let Some(slot) = slot
                        && let Some((id, name)) = value.split_once('\t')
                    {
                        settings.sensors[slot as usize] = Some(Chosen {
                            id: DeviceId(id.into()),
                            name: name.into(),
                        });
                    }
                }
            }
        }
        // Older versions only remembered the one in use.
        if let Some(workout) = &settings.workout
            && !settings.recent.contains(workout)
        {
            settings.use_workout(workout.clone());
        }
        settings
    }

    fn to_text(&self) -> String {
        let mut text = format!(
            "ftp={}\neffort={}\nworkout_dogs={}\nlight={}\ntrainer_mode={}\nerg_power={}\n",
            self.ftp,
            self.effort,
            if self.workout_dogs { "on" } else { "off" },
            if self.night { "night" } else { "day" },
            if self.erg { "erg" } else { "road" },
            self.erg_power
        );
        if let Some(workout) = &self.workout {
            text += &format!("workout={}\n", workout.display());
        }
        for workout in &self.recent {
            text += &format!("recent={}\n", workout.display());
        }
        for slot in Slot::ALL {
            if let Some(Chosen { id, name }) = &self.sensors[slot as usize] {
                // Devices choose their names themselves.
                let name = name.replace(char::is_control, " ");
                text += &format!("{}={}\t{name}\n", slot_key(slot), id.0);
            }
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let settings = Settings {
            ftp: 245,
            effort: 75,
            workout: Some("/some folder/a=b.zwo".into()),
            workout_dogs: false,
            night: true,
            erg: true,
            erg_power: 175,
            sensors: [
                Some(Chosen {
                    id: DeviceId("net:A=B._tcp.local.".into()),
                    name: "A=B".into(),
                }),
                None,
                None,
                Some(Chosen {
                    id: DeviceId("ble:hci0/dev_01".into()),
                    name: "Strap 1".into(),
                }),
                None,
            ],
            recent: vec!["/some folder/a=b.zwo".into(), "/other.zwo".into()],
            file: None,
        };
        assert_eq!(Settings::parse(&settings.to_text()), settings);
    }

    #[test]
    fn recent_workouts() {
        let mut settings = Settings::parse("workout=/old.zwo\n");
        assert_eq!(settings.recent, [PathBuf::from("/old.zwo")]);
        for i in 0..20 {
            settings.use_workout(format!("/{i}.zwo").into());
        }
        assert_eq!(settings.recent.len(), RECENT);
        settings.use_workout("/15.zwo".into());
        assert_eq!(settings.recent.len(), RECENT);
        assert_eq!(settings.recent[0], PathBuf::from("/15.zwo"));
        assert_eq!(settings.recent[1], PathBuf::from("/19.zwo"));
    }

    #[test]
    fn nonsense_gives_defaults() {
        assert_eq!(
            Settings::parse("ftp=9999\neffort=lots\nwhat\n"),
            Settings::default()
        );
    }
}
