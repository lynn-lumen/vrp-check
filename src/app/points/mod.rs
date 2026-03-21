use crate::{
    app::{
        MainCam, Selection,
        points::render::{PointInstance, PointInstances, PointRenderPlugin, PointsUniform},
        theme::{PointColor, Theme},
    },
    vrp::Vrp,
};
use bevy::prelude::*;
use bevy_egui::{EguiPlugin, input::EguiWantsInput};
use rstar::{RTree, primitives::GeomWithData};

mod render;
pub struct PointsPlugin;
impl Plugin for PointsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((EguiPlugin::default(), PointRenderPlugin))
            .init_resource::<PointStateManagement>()
            .add_systems(Update, spawn_points.run_if(resource_changed::<Vrp>))
            .add_systems(Update, highlight_selection)
            .add_systems(
                Update,
                update_point_colors
                    .run_if(resource_changed::<Theme>.or(resource_changed::<PointStateManagement>)),
            )
            .add_systems(Last, update_point_size)
            .add_observer(observe_click)
            .add_observer(observe_pointer_move);
    }
}

#[derive(Debug, Clone, Copy, Default, Resource, Hash, PartialEq, Eq)]
struct PointStateManagement {
    hovered: Option<u32>,
    selected: Option<u32>,
}

#[derive(Debug, Clone, Deref, Resource)]
struct PointIndex(RTree<GeomWithData<[i32; 2], u32>>);

fn spawn_points(
    mut commands: Commands,
    mut points: ResMut<PointInstances>,
    vrp: Res<Vrp>,
    theme: Res<Theme>,
) {
    *points = PointInstances::new(vrp.node_coords.values().map(|n| {
        let mut point = PointInstance::new(
            Vec2::new(n.x as f32, n.y as f32),
            theme.colors().node.normal,
        );
        if n.kunden_nummer == vrp.depot {
            point.color = theme.colors().depot.normal.into();
            point.scale = 5.0;
        }
        point
    }));

    let mut index = rstar::RTree::new();
    for n in vrp.node_coords.values() {
        index.insert(GeomWithData::new([n.x, n.y], n.kunden_nummer));
    }
    commands.insert_resource(PointIndex(index));
}
fn update_point_colors(
    mut points: ResMut<PointInstances>,
    vrp: Res<Vrp>,
    selection: Res<PointStateManagement>,
    theme: Res<Theme>,
) {
    println!("{:?}", selection);
    fn choose_color(
        palette: &PointColor,
        id: u32,
        selected: Option<u32>,
        hovered: Option<u32>,
    ) -> Color {
        if selected.is_some_and(|s| s == id) {
            palette.selected
        } else if hovered.is_some_and(|h| h == id) {
            palette.hovered
        } else {
            palette.normal
        }
    }

    *points = PointInstances::new(vrp.node_coords.values().map(|n| {
        let mut point = PointInstance::new(
            Vec2::new(n.x as f32, n.y as f32),
            choose_color(
                &theme.colors().node,
                n.kunden_nummer,
                selection.selected,
                selection.hovered,
            ),
        );
        if n.kunden_nummer == vrp.depot {
            point.color = choose_color(
                &theme.colors().depot,
                n.kunden_nummer,
                selection.selected,
                selection.hovered,
            )
            .into();
            point.scale = 5.0;
        }
        point
    }));
}

fn update_point_size(
    proj: Single<&Projection, With<MainCam>>,
    mut points_uniform: ResMut<PointsUniform>,
) {
    let Projection::Orthographic(proj) = &*proj else {
        return;
    };
    points_uniform.size = 1.0 + 3.5 * proj.scale.sqrt();
}

fn observe_pointer_move(
    event: On<Pointer<Move>>,
    egui_wants_input: Res<EguiWantsInput>,
    camera: Single<(&Camera, &GlobalTransform), With<MainCam>>,
    index: Res<PointIndex>,
    points_uniform: Res<PointsUniform>,
    mut point_states: ResMut<PointStateManagement>,
) {
    if egui_wants_input.wants_any_pointer_input() {
        return;
    }

    let Ok(query_point) = camera
        .0
        .viewport_to_world_2d(camera.1, event.pointer_location.position)
        .map(|p| p.as_ivec2().to_array())
    else {
        return;
    };
    let Some(closest) = index.nearest_neighbor(&query_point) else {
        return;
    };
    if points_uniform.size
        < (query_point[0] as f32 - closest.geom()[0] as f32)
            .hypot(query_point[1] as f32 - closest.geom()[1] as f32)
    {
        point_states.set_if_neq(PointStateManagement {
            hovered: None,
            selected: point_states.selected,
        });
    } else {
        point_states.set_if_neq(PointStateManagement {
            hovered: Some(closest.data),
            selected: point_states.selected,
        });
    }
}

fn observe_click(
    event: On<Pointer<Click>>,
    mut commands: Commands,
    egui_wants_input: Res<EguiWantsInput>,
    mut point_states: ResMut<PointStateManagement>,
) {
    if egui_wants_input.wants_any_pointer_input() || event.button != PointerButton::Primary {
        return;
    }

    point_states.selected = point_states.hovered;
    if let Some(id) = point_states.selected {
        commands.insert_resource(Selection::Point(id));
    } else {
        commands.remove_resource::<Selection>();
    }
}

fn highlight_selection(
    mut gizmos: Gizmos,
    selection: Res<PointStateManagement>,
    points_uniform: Res<PointsUniform>,
    vrp: Res<Vrp>,
) {
    if let Some(hovered) = selection.hovered {
        gizmos.circle_2d(
            vrp.node_coord(hovered),
            points_uniform.size,
            Srgba::gray(0.5),
        );
    }
    if let Some(selected) = selection.selected {
        gizmos.circle_2d(vrp.node_coord(selected), points_uniform.size, Srgba::RED);
    }
}
