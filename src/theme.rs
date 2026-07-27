use bevy::prelude::*;
use bevy_egui::egui;
use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};

use crate::solution::SolutionState;

mod color_serde {
    use bevy::prelude::*;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(color: &Color, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&color.to_srgba().to_hex())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Color, D::Error> {
        let s = String::deserialize(deserializer)?;
        Srgba::hex(s)
            .map(Color::from)
            .map_err(serde::de::Error::custom)
    }
}

fn merge_toml(base: &mut toml::Value, patch: toml::Value) {
    match (base, patch) {
        (toml::Value::Table(base_table), toml::Value::Table(patch_table)) => {
            for (key, patch_val) in patch_table {
                match base_table.get_mut(&key) {
                    Some(base_val) => merge_toml(base_val, patch_val),
                    None => {
                        base_table.insert(key, patch_val);
                    }
                }
            }
        }
        (base_slot, patch_val) => {
            *base_slot = patch_val;
        }
    }
}

fn deserialize_partial_theme<'de, D, T>(deserializer: D, base: T) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Serialize + DeserializeOwned,
{
    let patch = toml::Value::deserialize(deserializer)?;
    let mut merged = toml::Value::try_from(&base).map_err(serde::de::Error::custom)?;

    merge_toml(&mut merged, patch);

    merged.try_into().map_err(serde::de::Error::custom)
}

fn deserialize_light_theme<'de, D: Deserializer<'de>>(d: D) -> Result<ThemeColors, D::Error> {
    deserialize_partial_theme(d, ThemeColors::LIGHT_COLORS)
}

fn deserialize_dark_theme<'de, D: Deserializer<'de>>(d: D) -> Result<ThemeColors, D::Error> {
    deserialize_partial_theme(d, ThemeColors::DARK_COLORS)
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct PointColor {
    #[serde(with = "color_serde")]
    pub normal: Color,
    #[serde(with = "color_serde")]
    pub hovered: Color,
    #[serde(with = "color_serde")]
    pub selected: Color,
}
impl PointColor {
    pub const fn from_color_with_alphas(
        color: Srgba,
        normal: f32,
        hovered: f32,
        selected: f32,
    ) -> Self {
        const fn with_alpha(mut color: Srgba, alpha: f32) -> Color {
            color.alpha = alpha;
            Color::Srgba(color)
        }
        Self {
            normal: with_alpha(color, normal),
            hovered: with_alpha(color, hovered),
            selected: with_alpha(color, selected),
        }
    }
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ThemeColors {
    pub depot: PointColor,
    pub node: PointColor,
    #[serde(with = "color_serde")]
    pub background: Color,

    pub depot_line_alpha: f32,
    pub line_alpha: f32,

    #[serde(with = "color_serde")]
    pub node_data_low: Color,
    #[serde(with = "color_serde")]
    pub node_data_high: Color,

    #[serde(with = "color_serde")]
    pub valid: Color,
    #[serde(with = "color_serde")]
    pub warning: Color,
    #[serde(with = "color_serde")]
    pub error: Color,

    pub egui: RealTheme,
}
impl ThemeColors {
    const LIGHT_COLORS: ThemeColors = ThemeColors {
        depot: PointColor::from_color_with_alphas(Srgba::rgb(0.0, 0.47, 0.83), 0.8, 0.9, 1.0),
        node: PointColor::from_color_with_alphas(Srgba::BLACK, 0.4, 0.7, 1.0),
        background: Color::WHITE,

        depot_line_alpha: 0.4,
        line_alpha: 1.0,

        node_data_low: Color::Hsva(Hsva::hsv(240.0, 0.8, 0.8)),
        node_data_high: Color::Hsva(Hsva::hsv(0.0, 0.8, 0.8)),

        valid: Color::Srgba(Srgba::rgb(0.0, 0.8, 0.415)),
        warning: Color::Srgba(Srgba::rgb(1.0, 0.726, 0.0)),
        error: Color::Srgba(Srgba::rgb(0.91, 0.067, 0.14)),

        egui: RealTheme::Light,
    };
    const DARK_COLORS: ThemeColors = ThemeColors {
        depot: PointColor::from_color_with_alphas(Srgba::rgb(0.25, 0.25, 1.0), 0.8, 0.9, 1.0),
        node: PointColor::from_color_with_alphas(Srgba::WHITE, 0.2, 0.7, 1.0),
        background: Color::BLACK,

        depot_line_alpha: 0.15,
        line_alpha: 1.0,

        node_data_low: Color::Hsva(Hsva::hsv(240.0, 0.8, 0.8)),
        node_data_high: Color::Hsva(Hsva::hsv(0.0, 0.8, 0.8)),

        valid: Color::Srgba(Srgba::rgb(0.0, 0.8, 0.415)),
        warning: Color::Srgba(Srgba::rgb(1.0, 0.726, 0.0)),
        error: Color::Srgba(Srgba::rgb(0.91, 0.067, 0.14)),

        egui: RealTheme::Dark,
    };

    pub fn state_color(&self, state: &SolutionState) -> Color {
        match state {
            SolutionState::Valid => self.valid,
            SolutionState::Warned => self.warning,
            SolutionState::Invalid => self.error,
            SolutionState::Unparsable => self.error,
        }
    }
}

#[derive(Debug, Clone, Copy, Resource, Deserialize)]
#[serde(default)]
pub struct Theme {
    pub active: ActiveTheme,
    #[serde(skip, default)]
    pub real: RealTheme,

    #[serde(deserialize_with = "deserialize_light_theme")]
    light: ThemeColors,
    #[serde(deserialize_with = "deserialize_dark_theme")]
    dark: ThemeColors,

    pub depot_scale: f32,
    pub node_scale: f32,
}
impl Theme {
    pub fn realized(mut self) -> Self {
        let real = match self.active {
            ActiveTheme::System => match dark_light::detect().unwrap_or(dark_light::Mode::Light) {
                dark_light::Mode::Dark => RealTheme::Dark,
                _ => RealTheme::Light,
            },
            ActiveTheme::Light => RealTheme::Light,
            ActiveTheme::Dark => RealTheme::Dark,
        };
        self.real = real;
        self
    }

    pub fn colors(&self) -> &ThemeColors {
        match self.real {
            RealTheme::Light => &self.light,
            RealTheme::Dark => &self.dark,
        }
    }
    pub fn colors_mut(&mut self) -> &mut ThemeColors {
        match self.real {
            RealTheme::Light => &mut self.light,
            RealTheme::Dark => &mut self.dark,
        }
    }
}
impl Default for Theme {
    fn default() -> Self {
        Self {
            light: ThemeColors::LIGHT_COLORS,
            dark: ThemeColors::DARK_COLORS,
            active: ActiveTheme::System,
            real: RealTheme::Light,

            depot_scale: 5.0,
            node_scale: 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub enum ActiveTheme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RealTheme {
    #[default]
    Light,
    Dark,
}
impl RealTheme {
    pub fn to_egui(self) -> egui::Theme {
        match self {
            Self::Light => egui::Theme::Light,
            Self::Dark => egui::Theme::Dark,
        }
    }
}
