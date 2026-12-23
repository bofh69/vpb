//! Remembers the rider's choices between games.

use std::{fs, io, path::PathBuf};

use bevy::log::warn;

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
}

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
        }
    }
}

pub const FTP: std::ops::RangeInclusive<u32> = 50..=500;
pub const ERG_POWER: std::ops::RangeInclusive<u32> = 50..=400;
pub const EFFORT: std::ops::RangeInclusive<u32> = 50..=150;

fn file() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("vpb").join("settings.txt"))
}

impl Settings {
    /// Falls back to the defaults for anything missing or unreadable.
    pub fn load() -> Self {
        file()
            .and_then(|file| fs::read_to_string(file).ok())
            .map(|text| Self::parse(&text))
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let write = |file: PathBuf| -> io::Result<()> {
            if let Some(folder) = file.parent() {
                fs::create_dir_all(folder)?;
            }
            fs::write(file, self.to_text())
        };
        if let Some(Err(error)) = file().map(write) {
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
                _ => {}
            }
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
        };
        assert_eq!(Settings::parse(&settings.to_text()), settings);
    }

    #[test]
    fn nonsense_gives_defaults() {
        assert_eq!(
            Settings::parse("ftp=9999\neffort=lots\nwhat\n"),
            Settings::default()
        );
    }
}
