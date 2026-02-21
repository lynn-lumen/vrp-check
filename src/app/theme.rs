use bevy::prelude::*;
use bevy_egui::prelude::*;

use crate::{app::points::PointState, solution::SolutionState};

pub struct ThemePlugin;
impl Plugin for ThemePlugin {
    fn build(&self, app: &mut App) {
        let theme = match dark_light::detect().unwrap_or(dark_light::Mode::Light) {
            dark_light::Mode::Dark => Theme::Dark,
            _ => Theme::Light,
        };
        app.insert_resource(theme)
            .insert_resource(ClearColor(theme.colors().background))
            .add_systems(Update, detect_theme)
            .add_systems(
                EguiPrimaryContextPass,
                (update_egui_theme.run_if(resource_changed::<Theme>),),
            );
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Resource)]
pub enum Theme {
    Light,
    Dark,
}
impl Theme {
    const LIGHT_COLORS: ThemeColors = ThemeColors {
        depot: PointColor::from_color_with_alphas(Srgba::rgb(0.0, 0.47, 0.83), 0.8, 0.9, 1.0),
        node: PointColor::from_color_with_alphas(Srgba::BLACK, 0.4, 0.7, 1.0),
        background: Color::WHITE,

        depot_line: Color::Srgba(Srgba::new(0.0, 0.0, 0.0, 0.2)),
        line: Color::BLACK,

        valid: Color::Srgba(Srgba::rgb(0.0, 0.8, 0.415)),
        warning: Color::Srgba(Srgba::rgb(1.0, 0.726, 0.0)),
        error: Color::Srgba(Srgba::rgb(0.91, 0.067, 0.14)),
    };
    const DARK_COLORS: ThemeColors = ThemeColors {
        depot: PointColor::from_color_with_alphas(Srgba::rgb(0.25, 0.25, 1.0), 0.8, 0.9, 1.0),
        node: PointColor::from_color_with_alphas(Srgba::WHITE, 0.2, 0.7, 1.0),
        background: Color::BLACK,

        depot_line: Color::Srgba(Srgba::new(1.0, 1.0, 1.0, 0.2)),
        line: Color::WHITE,

        valid: Color::Srgba(Srgba::rgb(0.0, 0.8, 0.415)),
        warning: Color::Srgba(Srgba::rgb(1.0, 0.726, 0.0)),
        error: Color::Srgba(Srgba::rgb(0.91, 0.067, 0.14)),
    };
    pub const fn colors(&self) -> &'static ThemeColors {
        match self {
            Self::Light => &Self::LIGHT_COLORS,
            Self::Dark => &Self::DARK_COLORS,
        }
    }

    pub fn color_for(&self, state: &PointState, selected: bool) -> Color {
        let colors = if state.depot {
            self.colors().depot
        } else {
            self.colors().node
        };
        if selected {
            colors.selected
        } else if state.hovered {
            colors.hovered
        } else {
            colors.normal
        }
    }

    pub fn state_color(&self, state: &SolutionState) -> Color {
        match state {
            SolutionState::Valid => self.colors().valid,
            SolutionState::Warned => self.colors().warning,
            SolutionState::Invalid => self.colors().error,
            SolutionState::Unparsable => self.colors().error,
        }
    }
}
#[derive(Debug, Clone, Copy)]
pub struct PointColor {
    pub normal: Color,
    pub hovered: Color,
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
#[derive(Debug, Clone, Copy)]
pub struct ThemeColors {
    pub depot: PointColor,
    pub node: PointColor,
    pub background: Color,

    pub depot_line: Color,
    pub line: Color,

    pub valid: Color,
    pub warning: Color,
    pub error: Color,
}

fn detect_theme(mut theme: ResMut<Theme>, mut clear_color: ResMut<ClearColor>) {
    let next = match dark_light::detect().unwrap_or(dark_light::Mode::Light) {
        dark_light::Mode::Dark => Theme::Dark,
        _ => Theme::Light,
    };
    if next != *theme {
        *theme = next;
        clear_color.0 = theme.colors().background;
    }
}

fn update_egui_theme(mut contexts: EguiContexts, theme: Res<Theme>) -> Result {
    contexts.ctx_mut()?.set_theme(match *theme {
        Theme::Light => egui::Theme::Light,
        Theme::Dark => egui::Theme::Dark,
    });
    Ok(())
}
