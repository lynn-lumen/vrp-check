use crate::{
    app::{
        MainCam, Selection,
        points::render::{PointInstance, PointInstances, PointRenderPlugin, PointsUniform},
        theme::{PointColor, ThemeColors},
    },
    solution::SolutionCollection,
    vrp::Vrp,
};
use bevy::{prelude::*, window::PrimaryWindow};
use bevy_egui::{EguiPlugin, input::EguiWantsInput};
use rstar::{RTree, primitives::GeomWithData};

mod render;
pub struct PointsPlugin;
impl Plugin for PointsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((EguiPlugin::default(), PointRenderPlugin))
            .init_resource::<PointStateManagement>()
            .init_resource::<PointerData>()
            .add_systems(Update, spawn_points.run_if(resource_changed::<Vrp>))
            .add_systems(Update, highlight_selection)
            .add_systems(
                Update,
                (
                    update_hovered.run_if(resource_exists::<PointIndex>),
                    update_point_colors.run_if(
                        resource_changed::<ThemeColors>
                            .or(resource_changed::<PointStateManagement>),
                    ),
                ),
            )
            .add_systems(
                Last,
                (
                    update_points_uniform.after(update_pointer_data),
                    update_pointer_data,
                ),
            )
            .add_observer(observe_click);
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointColorSource {
    pub node_data_index: usize,
    pub node_data_column: usize,
    pub range_min: f32,
    pub range_max: f32,
}

#[derive(Debug, Clone, Copy, Resource, PartialEq)]
pub struct PointStateManagement {
    pub hovered: Option<u32>,
    pub selected: Option<u32>,
    pub color_source: Option<PointColorSource>,
    pub depot_scale: f32,
    pub node_scale: f32,
}
impl Default for PointStateManagement {
    fn default() -> Self {
        Self {
            hovered: None,
            selected: None,
            color_source: None,
            depot_scale: 5.0,
            node_scale: 5.0,
        }
    }
}

#[derive(Debug, Clone, Copy, Resource)]
struct PointerData {
    world_pos: Vec2,
    cam_zoom: f32,
}
impl Default for PointerData {
    fn default() -> Self {
        Self {
            world_pos: Vec2::ZERO,
            cam_zoom: 1.0,
        }
    }
}
impl PointerData {
    fn node_size(&self) -> f32 {
        1.0 + 3.5 * self.cam_zoom.sqrt()
    }
    fn highlight_size(&self) -> f32 {
        (1.0 + 2.0 * self.cam_zoom).max(self.node_size())
    }
}

#[derive(Debug, Clone, Deref, Resource)]
struct PointIndex(RTree<GeomWithData<[f32; 2], u32>>);

fn spawn_points(
    mut commands: Commands,
    mut points: ResMut<PointInstances>,
    point_state: Res<PointStateManagement>,
    vrp: Res<Vrp>,
    theme: Res<ThemeColors>,
) {
    *points = PointInstances::new(vrp.node_coords.values().map(|n| {
        let mut point = PointInstance::new(vrp.display_coord(n.kunden_nummer), theme.node.normal);
        point.scale = point_state.node_scale;
        if n.kunden_nummer == vrp.depot {
            point.color = theme.depot.normal.into();
            point.scale = point_state.depot_scale;
        }
        point
    }));

    let mut index = rstar::RTree::new();
    for n in vrp.node_coords.values() {
        index.insert(GeomWithData::new(
            vrp.display_coord(n.kunden_nummer).to_array(),
            n.kunden_nummer,
        ));
    }
    commands.insert_resource(PointIndex(index));
}
fn update_point_colors(
    mut points: ResMut<PointInstances>,
    vrp: Res<Vrp>,
    solution: Res<SolutionCollection>,
    point_state: Res<PointStateManagement>,
    theme: Res<ThemeColors>,
) {
    println!("Updating point colors");
    fn lerp_hsv(from: Color, to: Color, v: f32, min: f32, max: f32) -> Color {
        if min == max {
            from
        } else {
            let factor = (v - min) / (max - min);
            let n_factor = 1.0 - factor;
            let from = Hsva::from(from);
            let to = Hsva::from(to);
            Hsva {
                hue: from.hue * n_factor + to.hue * factor,
                saturation: from.saturation * n_factor + to.saturation * factor,
                value: from.value * n_factor + to.value * factor,
                alpha: from.alpha * n_factor + to.alpha * factor,
            }
            .into()
        }
    }
    fn choose_palette_color(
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
    let choose_color =
        |palette: &PointColor, id: u32, selected: Option<u32>, hovered: Option<u32>| -> Color {
            const LOWER: Color = Color::Hsva(Hsva::hsv(240.0, 0.8, 0.8));
            const UPPER: Color = Color::Hsva(Hsva::hsv(0.0, 0.8, 0.8));
            if let Some(source) = &point_state.color_source {
                if let Some(value) =
                    solution.get_node_data(source.node_data_index, source.node_data_column, id)
                {
                    lerp_hsv(LOWER, UPPER, value, source.range_min, source.range_max)
                } else {
                    Color::Srgba(Srgba::new(1.0, 0.0, 1.0, 1.0))
                }
            } else {
                choose_palette_color(palette, id, selected, hovered)
            }
        };

    *points = PointInstances::new(vrp.node_coords.values().map(|n| {
        let mut point = PointInstance::new(
            vrp.display_coord(n.kunden_nummer),
            choose_color(
                &theme.node,
                n.kunden_nummer,
                point_state.selected,
                point_state.hovered,
            ),
        );
        point.scale = point_state.node_scale;
        if n.kunden_nummer == vrp.depot {
            point.color = choose_color(
                &theme.depot,
                n.kunden_nummer,
                point_state.selected,
                point_state.hovered,
            )
            .into();
            point.scale = point_state.depot_scale;
        }
        point
    }));
}

fn update_points_uniform(pointer: Res<PointerData>, mut points_uniform: ResMut<PointsUniform>) {
    points_uniform.size = pointer.node_size();
}

fn update_pointer_data(
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &Projection, &GlobalTransform), With<MainCam>>,
    mut pointer: ResMut<PointerData>,
) {
    let (camera, proj, transform) = *camera;

    let Projection::Orthographic(proj) = proj else {
        return;
    };
    pointer.cam_zoom = proj.scale;

    if let Some(query_point) = window
        .cursor_position()
        .and_then(|p| camera.viewport_to_world_2d(transform, p).ok())
    {
        pointer.world_pos = query_point;
    };
}

fn update_hovered(
    pointer: Res<PointerData>,
    egui_wants_input: Res<EguiWantsInput>,
    index: Res<PointIndex>,
    mut point_states: ResMut<PointStateManagement>,
) {
    if egui_wants_input.wants_any_pointer_input() {
        return;
    }

    if let Some(p) = index.nearest_neighbor(&pointer.world_pos.to_array())
        && pointer.cam_zoom < 10.0
        && Vec2::from_array(*p.geom()).distance(pointer.world_pos) <= pointer.node_size()
    {
        // point_states.hovered = Some(p.data);
    } else {
        // point_states.hovered = None;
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

    // point_states.selected = point_states.hovered;
    if let Some(id) = point_states.selected {
        // commands.insert_resource(Selection::Point(id));
    } else {
        // commands.remove_resource::<Selection>();
    }
}

fn highlight_selection(
    mut gizmos: Gizmos,
    selection: Res<PointStateManagement>,
    pointer: Res<PointerData>,
    theme: Res<ThemeColors>,
    vrp: Res<Vrp>,
) {
    let r = pointer.highlight_size();

    if let Some(hovered) = selection.hovered {
        let color = theme.node.selected;
        let p = vrp.display_coord(hovered);
        gizmos.circle_2d(p, r, color);
        gizmos.cross_2d(Isometry2d::new(p, Rot2::FRAC_PI_4), r * 1.5, color);
    }
    if let Some(selected) = selection.selected {
        let color = theme.depot.selected;
        let p = vrp.display_coord(selected);
        gizmos.circle_2d(p, r, color);
        gizmos.cross_2d(Isometry2d::new(p, Rot2::FRAC_PI_4), r * 1.5, color);
    }
}
