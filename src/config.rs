//! Settings, stored as a small `key=value` text file.

use crate::art::{self, Colour, Image};

pub const LEAGUE: &str = "League of Legends.exe";

/// The cursor that the game overlay shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Point,
    Attack,
    Target,
}

impl Shape {
    pub const ALL: [Self; 3] = [Self::Point, Self::Attack, Self::Target];

    pub fn name(self) -> &'static str {
        match self {
            Self::Point => "Point",
            Self::Attack => "Attack",
            Self::Target => "Target",
        }
    }

    pub fn image(self) -> &'static Image {
        match self {
            Self::Point => &art::POINT,
            Self::Attack => &art::ATTACK,
            Self::Target => &art::TARGET,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub enabled: bool,
    pub colour: Colour,
    pub shape: Shape,
    /// Whether to show runes and game statistics for League.
    pub companion: bool,
    /// File names of the games that get the overlay.
    pub games: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
            colour: Colour::Pink,
            shape: Shape::Point,
            companion: false,
            games: vec![LEAGUE.to_owned()],
        }
    }
}

impl Config {
    /// Reads settings. Anything missing or unknown keeps its default.
    pub fn parse(text: &str) -> Self {
        let mut config = Self {
            games: Vec::new(),
            ..Self::default()
        };
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            let value = value.trim();
            match key.trim() {
                "enabled" => config.enabled = value != "false",
                "colour" => {
                    if let Some(colour) = Colour::ALL.into_iter().find(|c| c.name() == value) {
                        config.colour = colour;
                    }
                }
                "shape" => {
                    if let Some(shape) = Shape::ALL.into_iter().find(|s| s.name() == value) {
                        config.shape = shape;
                    }
                }
                "companion" => config.companion = value == "true",
                "game" if !value.is_empty() && !config.has_game(value) => {
                    config.games.push(value.to_owned());
                }
                _ => {}
            }
        }
        config
    }

    pub fn to_text(&self) -> String {
        let mut text = format!(
            "enabled={}\ncolour={}\nshape={}\ncompanion={}\n",
            self.enabled,
            self.colour.name(),
            self.shape.name(),
            self.companion
        );
        for game in &self.games {
            text.push_str(&format!("game={game}\n"));
        }
        text
    }

    pub fn has_game(&self, exe: &str) -> bool {
        self.games.iter().any(|game| same_file(game, exe))
    }

    pub fn toggle_game(&mut self, exe: &str) {
        if self.has_game(exe) {
            self.games.retain(|game| !same_file(game, exe));
        } else {
            self.games.push(exe.to_owned());
        }
    }
}

/// Windows file names ignore case.
fn same_file(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_a_round_trip() {
        let config = Config {
            enabled: false,
            colour: Colour::Blue,
            shape: Shape::Target,
            companion: true,
            games: vec![LEAGUE.to_owned(), "Döta=2.exe".to_owned()],
        };
        assert_eq!(Config::parse(&config.to_text()), config);
    }

    #[test]
    fn removing_every_game_is_remembered() {
        let mut config = Config::default();
        config.toggle_game("LEAGUE OF LEGENDS.EXE");
        assert!(config.games.is_empty());
        assert!(Config::parse(&config.to_text()).games.is_empty());
    }

    #[test]
    fn unknown_values_keep_the_defaults() {
        let config = Config::parse("colour=Mauve\nshape=\nnonsense\nfuture=1\ngame=\n");
        assert_eq!(config.colour, Colour::Pink);
        assert_eq!(config.shape, Shape::Point);
        assert!(config.enabled && !config.companion && config.games.is_empty());
    }
}
