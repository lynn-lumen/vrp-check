use std::ops::Deref;

use crate::{
    app::{
        gui::GuiPlugin,
        points::PointsPlugin,
        theme::{ThemeColors, ThemePlugin},
    },
    child::ChildProcessWatcher,
    solution::{SolutionCollection, SolutionContent, SolutionState},
    vrp::Vrp,
};
use bevy::{camera::visibility::RenderLayers, prelude::*};
use bevy_egui::{EguiGlobalSettings, PrimaryEguiContext};
use bevy_pancam::{PanCam, PanCamPlugin};

mod gui;
mod points;
mod theme;

pub fn run_app(vrp: Vrp, solutions: SolutionCollection, process: ChildProcessWatcher) {
    App::new()
        .add_plugins((
            DefaultPlugins,
            PanCamPlugin,
            ThemePlugin,
            GuiPlugin,
            PointsPlugin,
        ))
        .insert_resource(vrp)
        .insert_resource(solutions)
        .insert_non_send_resource(process)
        .init_resource::<VisibleSolution>()
        .add_systems(Startup, setup)
        .add_systems(PreUpdate, update_child_process)
        .add_systems(
            Update,
            draw_gizmos.run_if(selected_solution_changed.or(resource_changed::<ThemeColors>)),
        )
        .add_systems(PostUpdate, copy_cam)
        .run();
}

#[derive(Debug, Clone, Resource)]
enum Selection {
    Point(u32),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Resource)]
enum VisibleSolution {
    #[default]
    Latest,
    Fixed(usize),
}

#[derive(Debug, Clone, Copy, Component)]
struct CopyCam;
#[derive(Debug, Clone, Copy, Component)]
struct MainCam;

fn setup(mut commands: Commands, mut egui_settings: ResMut<EguiGlobalSettings>, vrp: Res<Vrp>) {
    egui_settings.auto_create_primary_context = false;

    let viewport_height = 100.0;
    let scale = vrp.bounding_radius as f32 * 2.0 / viewport_height;

    commands.spawn((
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: bevy::camera::ScalingMode::FixedVertical { viewport_height },
            scale,
            ..OrthographicProjection::default_2d()
        }),
        Camera2d,
        Camera {
            clear_color: ClearColorConfig::None,
            order: 1,
            ..Default::default()
        },
        RenderLayers::layer(0),
        PanCam {
            min_scale: 0.1,
            max_scale: 2.0 * scale,
            ..Default::default()
        },
        MainCam,
        PrimaryEguiContext,
    ));
    commands.spawn((
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: bevy::camera::ScalingMode::FixedVertical { viewport_height },
            scale,
            ..OrthographicProjection::default_2d()
        }),
        Camera2d,
        Camera {
            order: 0,
            ..Default::default()
        },
        RenderLayers::layer(1),
        CopyCam,
    ));
}

#[allow(clippy::type_complexity)]
fn copy_cam(
    mut copy_cam: Single<(&mut Projection, &mut Transform), With<CopyCam>>,
    main_cam: Single<(&Projection, &Transform), (Without<CopyCam>, With<MainCam>)>,
) {
    let (main_proj, main_transform) = *main_cam;

    *copy_cam.0 = main_proj.clone();
    *copy_cam.1 = *main_transform;
}

fn update_child_process(
    vrp: Res<Vrp>,
    mut process: NonSendMut<ChildProcessWatcher>,
    mut solutions: ResMut<SolutionCollection>,
) {
    process.add_lines_to(&mut solutions, &vrp);
    // solutions.add_many(process.read_solutions(&vrp), true);
}

#[allow(clippy::too_many_arguments)]
fn draw_gizmos(
    mut commands: Commands,
    mut gizmos: ResMut<Assets<GizmoAsset>>,
    vrp: Res<Vrp>,
    visible: Res<VisibleSolution>,
    solutions: Res<SolutionCollection>,
    theme: Res<ThemeColors>,
    mut depot_handle: Local<Option<Handle<GizmoAsset>>>,
    mut line_handle: Local<Option<Handle<GizmoAsset>>>,
) {
    const LINE_Z: f32 = -1.0;
    const DEPOT_Z: f32 = 1.0;

    let mut depot_gizmo = GizmoAsset::default();
    let mut line_gizmo = GizmoAsset::default();
    let routes = {
        let solution = match *visible {
            VisibleSolution::Latest => solutions
                .iter()
                .rfind(|s| s.state() != SolutionState::Unparsable),
            VisibleSolution::Fixed(i) => solutions
                .get(i)
                .filter(|s| s.state() != SolutionState::Unparsable),
        };
        if let Some(SolutionContent::Parsed { routes, .. }) = solution.map(|s| &s.content) {
            Some(routes)
        } else {
            None
        }
    };

    let route_count = routes.map(|r| r.len()).unwrap_or_default();
    for (i, r) in routes.into_iter().flatten().enumerate() {
        let base_color = Hsva::hsv(360.0 * i as f32 / route_count as f32, 1.0, 1.0);
        for [a, b] in r.indices.array_windows() {
            let (gizmo, color, z) = if **a == vrp.depot || **b == vrp.depot {
                (
                    &mut depot_gizmo,
                    base_color.with_alpha(theme.depot_line_alpha),
                    DEPOT_Z,
                )
            } else {
                (
                    &mut line_gizmo,
                    base_color.with_alpha(theme.line_alpha),
                    LINE_Z,
                )
            };
            gizmo.line(
                vrp.display_coord(**a).extend(z),
                vrp.display_coord(**b).extend(z),
                color,
            );
        }
    }
    if let Some(asset_id) = depot_handle.deref() {
        let _ = gizmos.insert(asset_id.id(), depot_gizmo);
    } else {
        *depot_handle = Some(gizmos.add(depot_gizmo));
        commands.spawn((
            Gizmo {
                handle: depot_handle.clone().unwrap(),
                depth_bias: 1.0,
                ..Default::default()
            },
            RenderLayers::layer(1),
        ));
    }
    if let Some(asset_id) = line_handle.deref() {
        let _ = gizmos.insert(asset_id.id(), line_gizmo);
    } else {
        *line_handle = Some(gizmos.add(line_gizmo));
        commands.spawn((
            Gizmo {
                handle: line_handle.clone().unwrap(),
                depth_bias: -1.0,
                ..Default::default()
            },
            RenderLayers::layer(1),
        ));
    }
}

fn selected_solution_changed(
    visible: Res<VisibleSolution>,
    solutions: Res<SolutionCollection>,
    mut solution_count: Local<usize>,
) -> bool {
    let changed = visible.is_changed() || solutions.iter().len() != *solution_count;
    *solution_count = solutions.iter().len();
    changed
}
