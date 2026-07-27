use bevy::prelude::*;
use bevy_egui::prelude::*;

use crate::{SETTINGS, theme::*};

pub struct ThemePlugin;
impl Plugin for ThemePlugin {
    fn build(&self, app: &mut App) {
        let theme = SETTINGS.theme();
        app.insert_resource(theme)
            .insert_resource(ClearColor(theme.colors().background))
            .add_systems(
                EguiPrimaryContextPass,
                (update_egui_theme.run_if(resource_changed::<Theme>),),
            );
        if theme.active == ActiveTheme::System {
            app.add_systems(Update, watch_system_theme);
        }
    }
}

fn update_egui_theme(
    mut contexts: EguiContexts,
    mut clear: ResMut<ClearColor>,
    theme: Res<Theme>,
) -> Result {
    let colors = theme.colors();
    clear.0 = colors.background;
    contexts.ctx_mut()?.set_theme(colors.egui.to_egui());
    Ok(())
}
fn watch_system_theme(mut theme: ResMut<Theme>, mut clear_color: ResMut<ClearColor>) {
    let next = match dark_light::detect().unwrap_or(dark_light::Mode::Light) {
        dark_light::Mode::Dark => RealTheme::Dark,
        _ => RealTheme::Light,
    };
    if theme.real != next {
        theme.real = next;
        clear_color.0 = theme.colors().background;
    }
}
