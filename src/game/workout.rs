//! Reads Zwift workout files (`.zwo`).

use std::{fs, path::Path};

use roxmltree::Node;

/// Anything longer is a broken file.
const LONGEST: f32 = 12.0 * 3600.0;
/// The hardest effort that makes sense, as a share of FTP.
const HARDEST: f32 = 2.5;
const ALL_OUT: f32 = 1.5;

/// A part of a workout, with the effort going evenly from one level to another.
/// The levels are shares of FTP.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub seconds: f32,
    /// `None` when the rider may do as they like.
    pub effort: Option<(f32, f32)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Workout {
    pub name: String,
    pub parts: Vec<Part>,
}

impl Workout {
    pub fn open(path: &Path) -> Result<Self, String> {
        let bytes = fs::read(path).map_err(|error| error.to_string())?;
        let fallback = path
            .file_stem()
            .map_or_else(|| "Workout".into(), |name| name.to_string_lossy());
        Self::parse(&String::from_utf8_lossy(&bytes), &fallback)
    }

    /// `fallback` is the name to use when the file has none.
    pub fn parse(text: &str, fallback: &str) -> Result<Self, String> {
        let document = roxmltree::Document::parse(text.trim_start_matches('\u{feff}'))
            .map_err(|error| format!("not a workout file: {error}"))?;
        let root = document.root_element();
        let child = |name: &str| {
            root.children()
                .find(|node| node.tag_name().name().eq_ignore_ascii_case(name))
        };
        let name = child("name")
            .and_then(|node| node.text())
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or(fallback)
            .to_owned();
        let steps = child("workout").ok_or("not a workout file: it has no workout in it")?;

        let mut parts = Vec::new();
        let mut total = 0.0;
        for step in steps.children().filter(Node::is_element) {
            for part in read_step(&step) {
                total += part.seconds;
                if total > LONGEST {
                    return Err("the workout is too long".into());
                }
                parts.push(part);
            }
        }
        if parts.is_empty() {
            return Err("the workout is empty".into());
        }
        Ok(Self { name, parts })
    }

    pub fn seconds(&self) -> f32 {
        self.parts.iter().map(|part| part.seconds).sum()
    }

    /// How much is left at a time of the part it is in, in seconds.
    pub fn left_at(&self, seconds: f32) -> Option<f32> {
        let mut end = 0.0;
        self.parts.iter().find_map(|part| {
            end += part.seconds;
            (seconds < end).then_some(end - seconds)
        })
    }

    /// The effort at a time, or `None` in free parts and after the end.
    pub fn effort_at(&self, seconds: f32) -> Option<f32> {
        let mut start = 0.0;
        for part in &self.parts {
            if seconds < start + part.seconds {
                let (from, to) = part.effort?;
                return Some(from + (to - from) * (seconds - start) / part.seconds);
            }
            start += part.seconds;
        }
        None
    }
}

fn number(step: &Node, name: &str) -> Option<f32> {
    step.attributes()
        .find(|attribute| attribute.name().eq_ignore_ascii_case(name))
        .and_then(|attribute| attribute.value().trim().parse().ok())
        .filter(|value: &f32| value.is_finite() && *value >= 0.0)
}

fn part(seconds: Option<f32>, effort: Option<(f32, f32)>) -> Option<Part> {
    let seconds = seconds.filter(|seconds| *seconds > 0.0)?;
    let effort = effort.map(|(from, to)| (from.min(HARDEST), to.min(HARDEST)));
    Some(Part { seconds, effort })
}

fn read_step(step: &Node) -> Vec<Part> {
    let get = |name: &str| number(step, name);
    let low = get("PowerLow");
    let high = get("PowerHigh");
    // Some steps give one level, others a range.
    let range = low.or(high).zip(high.or(low));
    let level = get("Power").or(range.map(|(low, high)| (low + high) / 2.0));
    let steady = level.map(|level| (level, level));
    let one = |effort| Vec::from_iter(part(get("Duration"), effort));

    match step.tag_name().name().to_ascii_lowercase().as_str() {
        "intervalst" => {
            let level = |name: &str| {
                let low = get(&format!("Power{name}Low"));
                let high = get(&format!("Power{name}High"));
                get(&format!("{name}Power"))
                    .or(low
                        .or(high)
                        .zip(high.or(low))
                        .map(|(low, high)| (low + high) / 2.0))
                    .map(|level| (level, level))
            };
            let on = part(get("OnDuration"), level("On"));
            let off = part(get("OffDuration"), level("Off"));
            let repeat = get("Repeat").unwrap_or(1.0).min(1000.0) as usize;
            (0..repeat)
                .flat_map(|_| on.into_iter().chain(off))
                .collect()
        }
        // Programs differ in which end they call low when it goes down.
        "warmup" => one(range.map(|(a, b)| (a.min(b), a.max(b))).or(steady)),
        "cooldown" => one(range.map(|(a, b)| (a.max(b), a.min(b))).or(steady)),
        "ramp" => one(range.or(steady)),
        "maxeffort" => one(Some((ALL_OUT, ALL_OUT))),
        "freeride" => one(None),
        _ => one(steady),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(steps: &str) -> Result<Workout, String> {
        let text =
            format!("<workout_file><name> Test </name><workout>{steps}</workout></workout_file>");
        Workout::parse(&text, "fallback")
    }

    fn steady(seconds: f32, level: f32) -> Part {
        Part {
            seconds,
            effort: Some((level, level)),
        }
    }

    #[test]
    fn all_kinds_of_steps() {
        let workout = parse(
            r#"<Warmup Duration="300" PowerLow="0.4" PowerHigh="0.75" pace="0"/>
            <SteadyState Duration="60" Power="0.9"><textevent timeoffset="5" message="Hi"/></SteadyState>
            <IntervalsT Repeat="2" OnDuration="30" OffDuration="15" OnPower="1.2" OffPower="0.5"/>
            <Ramp Duration="100" PowerLow="1.0" PowerHigh="0.5"/>
            <FreeRide Duration="50" FlatRoad="1"/>
            <MaxEffort Duration="10"/>
            <Cooldown Duration="200" PowerLow="0.3" PowerHigh="0.6"/>"#,
        )
        .unwrap();
        assert_eq!(workout.name, "Test");
        assert_eq!(
            workout.parts,
            [
                Part {
                    seconds: 300.0,
                    effort: Some((0.4, 0.75))
                },
                steady(60.0, 0.9),
                steady(30.0, 1.2),
                steady(15.0, 0.5),
                steady(30.0, 1.2),
                steady(15.0, 0.5),
                Part {
                    seconds: 100.0,
                    effort: Some((1.0, 0.5))
                },
                Part {
                    seconds: 50.0,
                    effort: None
                },
                steady(10.0, ALL_OUT),
                Part {
                    seconds: 200.0,
                    effort: Some((0.6, 0.3))
                },
            ]
        );
        assert_eq!(workout.seconds(), 810.0);
    }

    #[test]
    fn older_attribute_names() {
        let workout = parse(
            r#"<SteadyState Duration="60" PowerLow="0.8" PowerHigh="1.0"/>
            <IntervalsT Repeat="1" OnDuration="30" OffDuration="15" PowerOnLow="1.0" PowerOnHigh="1.2" PowerOffLow="0.5"/>"#,
        )
        .unwrap();
        let levels: Vec<f32> = workout
            .parts
            .iter()
            .map(|part| (part.effort.unwrap().0 * 100.0).round())
            .collect();
        assert_eq!(levels, [90.0, 110.0, 50.0]);
    }

    #[test]
    fn effort_over_time() {
        let workout = parse(
            r#"<Ramp Duration="100" PowerLow="0.5" PowerHigh="1.0"/><FreeRide Duration="50"/>
            <SteadyState Duration="60" Power="0.7"/>"#,
        )
        .unwrap();
        assert_eq!(workout.effort_at(50.0), Some(0.75));
        assert_eq!(workout.effort_at(120.0), None);
        assert_eq!(workout.effort_at(150.0), Some(0.7));
        assert_eq!(workout.effort_at(500.0), None);
    }

    #[test]
    fn bad_files() {
        assert!(Workout::parse("hello", "x").is_err());
        assert!(Workout::parse("<gpx/>", "x").is_err());
        assert!(parse("").is_err());
        assert!(parse(r#"<SteadyState Duration="NaN" Power="1"/>"#).is_err());
        assert!(parse(r#"<SteadyState Duration="-5" Power="1"/>"#).is_err());
        assert!(parse(r#"<SteadyState Duration="1e30" Power="1"/>"#).is_err());
        assert!(parse(r#"<IntervalsT Repeat="1e30" OnDuration="1000" OffDuration="1"/>"#).is_err());
    }

    #[test]
    fn missing_name() {
        let text =
            "\u{feff}<workout_file><workout><FreeRide Duration='5'/></workout></workout_file>";
        assert_eq!(Workout::parse(text, "file").unwrap().name, "file");
    }
}
