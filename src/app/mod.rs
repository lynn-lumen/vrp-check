use std::ops::Deref;

use crate::{
    SETTINGS,
    app::{
        gui::GuiPlugin,
        points::PointsPlugin,
        theme::{Theme, ThemePlugin},
    },
    child::ChildProcessWatcher,
    solution::{Solution, SolutionCollection, SolutionContent, SolutionState},
    vrp::Vrp,
};
use bevy::{
    camera::visibility::RenderLayers,
    math::bounding::{Aabb2d, BoundingVolume},
    platform::collections::HashMap,
    prelude::*,
};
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
            draw_gizmos.run_if(
                resource_changed::<SolutionCollection>
                    .or(resource_changed::<VisibleSolution>)
                    .or(resource_changed::<Theme>),
            ),
        )
        .add_systems(PostUpdate, copy_cam)
        .run();
}

#[derive(Debug, Clone, Default, Resource)]
pub struct Solutions {
    vrp_id: u64,
    pub solutions: Vec<Solution>,
    optimum: Option<u64>,
}
impl Solutions {
    pub fn new_for(vrp: &Vrp) -> Self {
        Self {
            vrp_id: vrp.hashed_id(),
            solutions: vec![],
            optimum: SETTINGS.get_bks(vrp.hashed_id()),
        }
    }

    pub fn from_cached(vrp: &Vrp) -> Option<Self> {
        let vrp_hash = vrp.hashed_id();

        let solutions_path = SETTINGS
            .cache_dir()
            .ok()?
            .join(format!("{vrp_hash}.vrpsol"));
        let source = std::fs::read_to_string(&solutions_path).ok()?;
        let mut sol = Solutions::new_for(vrp);

        let mut buffer = String::new();
        let mut start_line = None;
        for (i, line) in source.lines().enumerate() {
            if line.trim().is_empty() {
                if line.trim().is_empty() {
                    sol.add(
                        Solution::parse_with_offset(
                            buffer.clone(),
                            vrp,
                            start_line.unwrap_or_default(),
                        ),
                        true,
                    );
                    buffer.clear();
                    start_line = None;
                } else {
                    buffer.push_str(line);
                    buffer.push('\n');
                    if start_line.is_none() {
                        start_line = Some(i);
                    }
                }
            }
        }

        Some(sol)
    }

    pub fn add_many(&mut self, solutions: Vec<Solution>, print: bool) {
        for s in solutions {
            self.add(s, print);
        }
    }
    pub fn add(&mut self, solution: Solution, print: bool) {
        if print {
            solution.print_diagnostics(todo!()).unwrap();
            solution.print_summary(None);
        }
        if let Some(obj) = solution.objective()
            && solution.state().is_ok()
        {
            self.optimum = Some(SETTINGS.update_bks(self.vrp_id, obj));
            let _ = SETTINGS.save_bks();
        }
        self.solutions.push(solution);
    }
    pub fn state(&self) -> SolutionState {
        let mut state = SolutionState::Valid;
        for s in &self.solutions {
            state = state.max(s.state());
        }
        state
    }
}

#[derive(Debug, Clone, Resource)]
struct EntityMap {
    id_to_entity: HashMap<u32, Entity>,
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

    commands.spawn((
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: bevy::camera::ScalingMode::FixedVertical {
                viewport_height: radius,
            },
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
            min_scale: 0.05,
            max_scale: 10.0,
            ..Default::default()
        },
        MainCam,
        PrimaryEguiContext,
        Transform::from_translation(bounds.center().extend(0.0)),
    ));
    commands.spawn((
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: bevy::camera::ScalingMode::FixedVertical {
                viewport_height: radius,
            },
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
    process.add_lines_to(&mut solutions, &vrp, true);
    // solutions.add_many(process.read_solutions(&vrp), true);
}

#[allow(clippy::too_many_arguments)]
fn draw_gizmos(
    mut commands: Commands,
    mut gizmos: ResMut<Assets<GizmoAsset>>,
    vrp: Res<Vrp>,
    visible: Res<VisibleSolution>,
    solutions: Res<SolutionCollection>,
    theme: Res<Theme>,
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
    for r in routes.into_iter().flatten() {
        for [a, b] in r.indices.array_windows() {
            let (gizmo, color, z) = if **a == vrp.depot || **b == vrp.depot {
                (&mut depot_gizmo, theme.colors().depot_line, DEPOT_Z)
            } else {
                (&mut line_gizmo, theme.colors().line, LINE_Z)
            };
            gizmo.line(
                vrp.node_coord(**a).extend(z),
                vrp.node_coord(**b).extend(z),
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
