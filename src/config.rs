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

/// The small panels beside the League client and in the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Runes,
    Numbers,
    Timers,
    Skills,
    Build,
    Notes,
}

impl Panel {
    pub const ALL: [Self; 6] = [
        Self::Runes,
        Self::Numbers,
        Self::Timers,
        Self::Skills,
        Self::Build,
        Self::Notes,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Runes => "runes",
            Self::Numbers => "numbers",
            Self::Timers => "timers",
            Self::Skills => "skills",
            Self::Build => "build",
            Self::Notes => "notes",
        }
    }
}

/// How large a panel can be, in percent.
pub const SIZES: [i32; 4] = [80, 100, 125, 150];
/// How solid a panel can be, in percent.
pub const SOLIDS: [i32; 4] = [95, 80, 65, 50];

/// What a hotkey in the game does. Each works together with Ctrl and Alt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hotkey {
    /// Hides or shows every panel.
    Panels,
    /// Hides or shows the notes.
    Notes,
}

impl Hotkey {
    pub const ALL: [Self; 2] = [Self::Panels, Self::Notes];

    pub fn name(self) -> &'static str {
        match self {
            Self::Panels => "panels",
            Self::Notes => "notes",
        }
    }
}

/// Ctrl+Alt+P switches the cursor, so P is not free.
pub fn usable_key(key: char) -> bool {
    (key.is_ascii_uppercase() && key != 'P') || key.is_ascii_digit()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PanelChoice {
    pub shown: bool,
    /// Where the user put it, in thousandths of the free space on the screen. That fits any
    /// resolution. `None` for the usual place.
    pub place: Option<(i32, i32)>,
    /// One of `SIZES`.
    pub size: i32,
    /// One of `SOLIDS`.
    pub solid: i32,
}

impl Default for PanelChoice {
    fn default() -> Self {
        Self {
            shown: true,
            place: None,
            size: 100,
            solid: 95,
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
    /// Whether to ask GitHub for a newer version once a day.
    pub updates: bool,
    /// Whether the separate program counts win rates while Pinkpoint runs.
    pub counting: bool,
    /// In the order of `Panel::ALL`.
    pub panels: [PanelChoice; Panel::ALL.len()],
    /// In the order of `Hotkey::ALL`. `None` if there is no key for it.
    pub hotkeys: [Option<char>; Hotkey::ALL.len()],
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
            updates: true,
            counting: false,
            panels: [PanelChoice::default(); Panel::ALL.len()],
            hotkeys: [Some('H'), Some('N')],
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
                "updates" => config.updates = value != "false",
                "counting" => config.counting = value == "true",
                key if key.starts_with("panel.") => {
                    if let Some(index) = Panel::ALL.iter().position(|p| p.name() == &key[6..]) {
                        config.panels[index].shown = value != "false";
                    }
                }
                key if key.starts_with("place.") => {
                    if let Some(index) = Panel::ALL.iter().position(|p| p.name() == &key[6..]) {
                        config.panels[index].place = value.split_once(',').and_then(|(x, y)| {
                            let read = |text: &str| Some(text.parse::<i32>().ok()?.clamp(0, 1000));
                            Some((read(x)?, read(y)?))
                        });
                    }
                }
                key if key.starts_with("size.") => {
                    if let Some(index) = Panel::ALL.iter().position(|p| p.name() == &key[5..])
                        && let Some(size) = SIZES.into_iter().find(|s| s.to_string() == value)
                    {
                        config.panels[index].size = size;
                    }
                }
                key if key.starts_with("solid.") => {
                    if let Some(index) = Panel::ALL.iter().position(|p| p.name() == &key[6..])
                        && let Some(solid) = SOLIDS.into_iter().find(|s| s.to_string() == value)
                    {
                        config.panels[index].solid = solid;
                    }
                }
                key if key.starts_with("hotkey.") => {
                    if let Some(index) = Hotkey::ALL.iter().position(|k| k.name() == &key[7..]) {
                        let mut letters = value.chars();
                        let key = letters
                            .next()
                            .filter(|&key| usable_key(key) && letters.next().is_none());
                        config.set_hotkey(index, key);
                    }
                }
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
            "enabled={}\ncolour={}\nshape={}\ncompanion={}\nupdates={}\ncounting={}\n",
            self.enabled,
            self.colour.name(),
            self.shape.name(),
            self.companion,
            self.updates,
            self.counting
        );
        for (panel, choice) in Panel::ALL.iter().zip(&self.panels) {
            text.push_str(&format!("panel.{}={}\n", panel.name(), choice.shown));
            if let Some((x, y)) = choice.place {
                text.push_str(&format!("place.{}={x},{y}\n", panel.name()));
            }
            text.push_str(&format!("size.{}={}\n", panel.name(), choice.size));
            text.push_str(&format!("solid.{}={}\n", panel.name(), choice.solid));
        }
        for (hotkey, key) in Hotkey::ALL.iter().zip(self.hotkeys) {
            let key = key.map(String::from).unwrap_or_default();
            text.push_str(&format!("hotkey.{}={key}\n", hotkey.name()));
        }
        for game in &self.games {
            text.push_str(&format!("game={game}\n"));
        }
        text
    }

    /// A key does one thing, so another action loses it.
    pub fn set_hotkey(&mut self, index: usize, key: Option<char>) {
        for other in &mut self.hotkeys {
            if *other == key {
                *other = None;
            }
        }
        self.hotkeys[index] = key;
    }

    pub fn panel(&self, panel: Panel) -> PanelChoice {
        self.panels[panel as usize]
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
        let mut config = Config::default();
        config.panels[1] = PanelChoice {
            shown: false,
            place: Some((0, 1000)),
            size: 125,
            solid: 50,
        };
        config.hotkeys = [None, Some('7')];
        let config = Config {
            enabled: false,
            colour: Colour::Blue,
            shape: Shape::Target,
            companion: true,
            updates: false,
            counting: true,
            games: vec![LEAGUE.to_owned(), "Döta=2.exe".to_owned()],
            ..config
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
        let config = Config::parse(
            "colour=Mauve\nshape=\nnonsense\nfuture=1\ngame=\npanel.x=false\nplace.runes=5\nplace.timers=9999,-4\nsize.notes=7\nsolid.notes=x\nhotkey.notes=P\nhotkey.x=A\n",
        );
        assert_eq!(config.colour, Colour::Pink);
        assert_eq!(config.shape, Shape::Point);
        assert_eq!(config.panel(Panel::Runes), Config::default().panels[0]);
        assert_eq!(config.panel(Panel::Timers).place, Some((1000, 0)));
        assert_eq!(config.panel(Panel::Notes), PanelChoice::default());
        assert_eq!(config.hotkeys, [Some('H'), None]);
        let twice = Config::parse("hotkey.panels=N\nhotkey.notes=N\n");
        assert_eq!(twice.hotkeys, [None, Some('N')]);
        let swapped = Config::parse("hotkey.panels=N\nhotkey.notes=H\n");
        assert_eq!(swapped.hotkeys, [Some('N'), Some('H')]);
        assert!(config.enabled && config.updates && !config.companion && config.games.is_empty());
    }
}
