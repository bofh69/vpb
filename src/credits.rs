//! Who made what the game is built from, and the licences.

/// Made by `scripts/licenses.sh`.
const LIBRARIES: &str = include_str!("licenses.tsv");

/// What is not a library: what it is, by whom, and its licence.
const ASSETS: [(&str, &str); 4] = [
    ("KayKit City Builder Bits, by Kay Lousberg", "CC0-1.0"),
    ("Starter Kit City Builder, by Kenney", "CC0-1.0"),
    ("Starter Kit Racing, by Kenney", "CC0-1.0"),
    ("Fira Mono, by Mozilla and others", "OFL-1.1"),
];

/// The width of the first column, in letters.
const COLUMN: usize = 46;

/// The whole list, as lines for a font where all letters are equally wide.
pub fn lines() -> Vec<String> {
    let row = |name: &str, license: &str| format!("{name:COLUMN$}{license}");
    let mut lines = vec![
        row("Virtual Paper Boy", env!("CARGO_PKG_LICENSE")),
        String::new(),
        "GRAPHICS, SOUNDS AND FONT".into(),
    ];
    lines.extend(ASSETS.map(|(name, license)| row(name, license)));
    lines.push(String::new());
    lines.push(format!("{} LIBRARIES", LIBRARIES.lines().count()));
    lines.extend(
        LIBRARIES
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .map(|(name, license)| row(name, license)),
    );
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_libraries_are_listed() {
        let field = |package: &str, name: &str| {
            package
                .lines()
                .find_map(|line| line.strip_prefix(name)?.strip_prefix(" = \""))
                .map(|value| value.trim_end_matches('"').to_owned())
        };
        let mut used: Vec<String> = include_str!("../Cargo.lock")
            .split("[[package]]")
            .filter(|package| field(package, "source").is_some())
            .filter_map(|package| {
                Some(format!(
                    "{} {}",
                    field(package, "name")?,
                    field(package, "version")?
                ))
            })
            .collect();
        let mut listed: Vec<&str> = LIBRARIES
            .lines()
            .map(|line| {
                let (name, license) = line.split_once('\t').expect("two columns");
                assert!(!license.is_empty(), "{name}");
                name
            })
            .collect();
        used.sort();
        listed.sort();
        assert!(used.len() > 100);
        assert_eq!(listed, used, "run scripts/licenses.sh");
    }

    #[test]
    fn the_columns_fit() {
        for line in lines() {
            assert!(line.chars().count() <= 104, "{line}");
        }
        for line in LIBRARIES.lines() {
            assert!(line.find('\t').expect("two columns") < COLUMN, "{line}");
        }
    }
}
