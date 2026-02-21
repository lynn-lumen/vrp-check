use std::ops::Deref;

use crate::{
    app::{
        gui::GuiPlugin,
        points::PointsPlugin,
        theme::{Theme, ThemePlugin},
    },
    child::ChildProcessWatcher,
    solution::{Solution, SolutionContent, SolutionState},
    vrp::Vrp,
};
use bevy::{
    math::bounding::{Aabb2d, BoundingVolume},
    platform::collections::HashMap,
    prelude::*,
};
use bevy_pancam::{PanCam, PanCamPlugin};

mod gui;
mod points;
mod theme;

pub fn run_app(vrp: Vrp, solutions: Solutions, process: ChildProcessWatcher) {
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
        .add_systems(Startup, setup)
        .add_systems(PreUpdate, update_child_process)
        .add_systems(
            Update,
            draw_gizmos.run_if(resource_changed::<Solutions>.or(resource_changed::<Theme>)),
        )
        .run();
}

#[derive(Debug, Clone, Default, Resource)]
pub struct Solutions {
    solutions: Vec<Solution>,
    optimum: Option<u64>,
}
impl Solutions {
    pub fn add_many(&mut self, solutions: Vec<Solution>) {
        for s in solutions {
            self.add(s);
        }
    }
    pub fn add(&mut self, solution: Solution) {
        solution.print_diagnostics().unwrap();
        if let Some(obj) = solution.objective()
            && solution.state().is_ok()
        {
            self.optimum = Some(self.optimum.unwrap_or(obj).min(obj));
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
fn setup(mut commands: Commands, vrp: Res<Vrp>) {
    let mut min = UVec2::MAX;
    let mut max = UVec2::MIN;
    for n in &vrp.node_coords {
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
        PanCam {
            min_scale: 0.05,
            max_scale: 10.0,
            ..Default::default()
        },
        // PanCamera::default(),
        Transform::from_translation(bounds.center().extend(0.0)),
    ));
}

fn update_child_process(
    vrp: Res<Vrp>,
    mut process: NonSendMut<ChildProcessWatcher>,
    mut solutions: ResMut<Solutions>,
) {
    solutions.add_many(process.read_solutions(&vrp));
}

fn draw_gizmos(
    mut commands: Commands,
    mut gizmos: ResMut<Assets<GizmoAsset>>,
    vrp: Res<Vrp>,
    solutions: Res<Solutions>,
    theme: Res<Theme>,
    mut asset_id: Local<Option<Handle<GizmoAsset>>>,
) {
    let mut gizmo = GizmoAsset::default();
    let Some(SolutionContent::Parsed { routes, .. }) = solutions
        .solutions
        .iter()
        .rfind(|s| s.state() != SolutionState::Unparsable)
        .map(|s| &s.content)
    else {
        return;
    };
    for r in routes {
        for [a, b] in r.indices.array_windows() {
            let color = if **a == vrp.depot || **b == vrp.depot {
                theme.colors().depot_line
            } else {
                theme.colors().line
            };
            gizmo.line_2d(vrp.node_coord(**a), vrp.node_coord(**b), color);
        }
    }
    if let Some(asset_id) = asset_id.deref() {
        let _ = gizmos.insert(asset_id.id(), gizmo);
    } else {
        *asset_id = Some(gizmos.add(gizmo));
        commands.spawn(Gizmo {
            handle: asset_id.clone().unwrap(),
            depth_bias: 1.0,
            ..Default::default()
        });
    }
}
