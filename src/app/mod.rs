use crate::{
    app::{gui::GuiPlugin, points::PointsPlugin, theme::ThemePlugin},
    child::ChildProcessWatcher,
    solution::{Solution, SolutionCheck},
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
        .run();
}

#[derive(Debug, Clone, Default, Resource)]
pub struct Solutions {
    solutions: Vec<(Solution, SolutionCheck)>,
    optimum: Option<u64>,
}
impl Solutions {
    pub fn add(&mut self, solution: Solution, check: SolutionCheck) {
        self.optimum = Some(
            self.optimum
                .unwrap_or(solution.objective)
                .min(solution.objective),
        );
        self.solutions.push((solution, check));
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
    for solution in process.read_solutions(&vrp) {
        if let Ok((solution, check)) = solution {
            solutions.add(solution, check);
        } else {
            eprintln!("Invalid solution: {solution:?}");
        }
    }
}
