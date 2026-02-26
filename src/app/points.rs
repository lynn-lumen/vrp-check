use bevy::{math::bounding::Aabb2d, platform::collections::HashMap, prelude::*};
use bevy_egui::{EguiPlugin, input::EguiWantsInput};

use crate::{
    app::{EntityMap, Selection, theme::Theme},
    vrp::Vrp,
};

pub struct PointsPlugin;
impl Plugin for PointsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(EguiPlugin::default())
            .add_systems(
                Update,
                (
                    send_state_changed_redraw_events,
                    send_theme_changed_redraw_events.run_if(resource_changed::<Theme>),
                    spawn_points.run_if(resource_changed::<Vrp>),
                ),
            )
            .add_observer(observe_hover_start)
            .add_observer(observe_hover_end)
            .add_observer(observe_click)
            .add_observer(observe_redraw);
    }
}

#[derive(Debug, Clone, Copy, EntityEvent)]
struct RedrawSpriteEvent(Entity);
#[derive(Debug, Clone, Copy, Component)]
pub struct PointNumber(u32);
#[derive(Debug, Clone, Copy, Default, Component)]
pub struct PointState {
    pub depot: bool,
    pub hovered: bool,
}

fn spawn_points(
    mut commands: Commands,
    vrp: Res<Vrp>,
    theme: Res<Theme>,
    assets: ResMut<AssetServer>,
) {
    let mut min = UVec2::MAX;
    let mut max = UVec2::MIN;
    for n in vrp.node_coords.values() {
        let n = UVec2::new(n.x, n.y);
        min = min.min(n);
        max = max.max(n);
    }
    let bounds = Aabb2d {
        min: min.as_vec2(),
        max: max.as_vec2(),
    };
    let radius = bounds.bounding_circle().radius();
    let node_size = Vec2::splat(radius * 0.002);

    let mut id_to_entity = HashMap::new();
    for n in vrp.node_coords.values() {
        let sprite = if vrp.depot == n.kunden_nummer {
            Sprite {
                color: theme.colors().depot.normal,
                custom_size: Some(4.0 * node_size),
                image: assets.load("depot.png"),
                ..Default::default()
            }
        } else {
            Sprite::from_color(theme.colors().node.normal, node_size)
        };
        let entity = commands
            .spawn((
                sprite,
                PointNumber(n.kunden_nummer),
                PointState {
                    depot: vrp.depot == n.kunden_nummer,
                    hovered: false,
                },
                Transform::from_xyz(n.x as f32, n.y as f32, 0.0),
                Pickable::default(),
            ))
            .id();
        id_to_entity.insert(n.kunden_nummer, entity);
    }
    commands.insert_resource(EntityMap { id_to_entity });
}

fn send_state_changed_redraw_events(
    mut commands: Commands,
    query: Query<Entity, Changed<PointState>>,
) {
    for e in query {
        commands.entity(e).trigger(RedrawSpriteEvent);
    }
}
fn send_theme_changed_redraw_events(
    mut commands: Commands,
    query: Query<Entity, With<PointState>>,
) {
    for e in query {
        commands.entity(e).trigger(RedrawSpriteEvent);
    }
}

fn observe_hover_start(
    event: On<Pointer<Over>>,
    mut query: Query<&mut PointState>,
    egui_wants_input: Res<EguiWantsInput>,
) {
    if egui_wants_input.wants_any_pointer_input() {
        return;
    }
    if let Ok(mut state) = query.get_mut(event.event_target()) {
        state.hovered = true;
    }
}
fn observe_hover_end(
    event: On<Pointer<Out>>,
    mut query: Query<&mut PointState>,
    egui_wants_input: Res<EguiWantsInput>,
) {
    if egui_wants_input.wants_any_pointer_input() {
        return;
    }
    if let Ok(mut state) = query.get_mut(event.event_target()) {
        state.hovered = false;
    }
}
fn observe_click(
    mut event: On<Pointer<Click>>,
    mut query: Query<&PointNumber>,
    mut commands: Commands,
    selection: Option<Res<Selection>>,
    entity_map: Res<EntityMap>,
    egui_wants_input: Res<EguiWantsInput>,
) {
    if egui_wants_input.wants_any_pointer_input() || event.button != PointerButton::Primary {
        return;
    }

    if let Ok(point) = query.get_mut(event.event_target()) {
        commands.insert_resource(Selection::Point(point.0));
        if let Some(entity) = entity_map.id_to_entity.get(&point.0) {
            commands.entity(*entity).trigger(RedrawSpriteEvent);
        }
        event.propagate(false);
    } else {
        commands.remove_resource::<Selection>();
    }
    if let Some(selection) = selection {
        match *selection {
            Selection::Point(p) => {
                if let Some(entity) = entity_map.id_to_entity.get(&p) {
                    commands.entity(*entity).trigger(RedrawSpriteEvent);
                }
            }
        }
    }
}
fn observe_redraw(
    event: On<RedrawSpriteEvent>,
    mut query: Query<(&mut Sprite, &PointState)>,
    theme: Res<Theme>,
    selection: Option<Res<Selection>>,
    entity_map: Res<EntityMap>,
) {
    if let Ok((mut sprite, state)) = query.get_mut(event.event_target()) {
        let selected = selection
            .and_then(|s| match *s {
                Selection::Point(p) => entity_map.id_to_entity.get(&p),
            })
            .copied()
            == Some(event.event_target());
        sprite.color = theme.color_for(state, selected);
    }
}
