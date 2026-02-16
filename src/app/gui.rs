use bevy::{prelude::*, reflect::TypeRegistry};
use bevy_egui::{
    egui::{
        Align, Color32, Image, Label, Layout, RichText, ScrollArea, Sense, Ui,
        collapsing_header::CollapsingState,
    },
    prelude::*,
};
use bevy_inspector_egui::{DefaultInspectorConfigPlugin, reflect_inspector::ui_for_value_readonly};
use egui_plot::{Bar, BarChart, HLine, Plot, PlotPoint};

use crate::{
    app::{Selection, Solutions, theme::Theme},
    check::SolutionDiagnostics,
    child::{ChildProcessStatus, ChildProcessWatcher},
    parse::Loc,
    solution::{
        ParseSolutionError, Route2, Solution, Solution2, SolutionCheck, SolutionContent, State,
    },
    vrp::Vrp,
};

pub struct GuiPlugin;
impl Plugin for GuiPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((EguiPlugin::default(), DefaultInspectorConfigPlugin))
            .add_systems(EguiPrimaryContextPass, draw_egui);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_egui(
    mut contexts: EguiContexts,
    vrp: Res<Vrp>,
    solutions: Res<Solutions>,
    selection: Option<Res<Selection>>,
    type_registry: Res<AppTypeRegistry>,
    process: NonSend<ChildProcessWatcher>,
    theme: Res<Theme>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    egui_extras::install_image_loaders(ctx);
    egui::SidePanel::right("vrp-solutions-panel")
        .min_width(300.0)
        .show(ctx, |ui| {
            ScrollArea::vertical().show(ui, |ui| {
                ui.heading(RichText::new(&vrp.meta.name).strong());
                ui.label(&vrp.meta.comment);
                ui.label(format!("Edge-weight-type: {}", vrp.edge_weight_type));
                ui.label(format!("Capacity: {}", vrp.capacity));
                ui.separator();
                show_solutions(ui, &solutions, &theme);
                ui.separator();
                if let Some(selection) = selection {
                    match &*selection {
                        Selection::Point(id) => {
                            let node = vrp
                                .node_coords
                                .iter()
                                .find(|n| n.kunden_nummer == *id)
                                .unwrap();
                            ui_for_value_readonly(node, ui, &type_registry.0.read());
                        }
                    }
                }
            });
        });
    egui::TopBottomPanel::bottom("status-panel").show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let status = process.status();
                match status {
                    ChildProcessStatus::Receiving | ChildProcessStatus::Waiting => {
                        ui.spinner();
                    }
                    ChildProcessStatus::Completed(s) if s.success() => {
                        ui.add(
                            Image::new(egui::include_image!("../../assets/ok.png"))
                                .tint(color_to_egui(theme.state_color(&State::Valid)))
                                .max_size(egui::Vec2::new(20.0, 20.0)),
                        );
                    }
                    ChildProcessStatus::Completed(s) if !s.success() => {
                        ui.add(
                            Image::new(egui::include_image!("../../assets/error.png"))
                                .tint(color_to_egui(theme.state_color(&State::Invalid)))
                                .max_size(egui::Vec2::new(20.0, 20.0)),
                        );
                    }
                    _ => (),
                }
                ui.label(status.to_string());
            });

            if let Some(command) = process.command() {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(Label::new(RichText::new(command).code()));
                });
            }
        });
    });
    Ok(())
}

fn show_solutions(ui: &mut Ui, solutions: &Solutions, theme: &Theme) {
    if solutions.solutions.is_empty() {
        ui.label("No solutions yet");
    } else {
        for (i, solution) in solutions.solutions.iter().enumerate() {
            show_solution(solution, i, ui, theme);
        }
        show_solutions_bar_chart(ui, solutions, theme);
    }
}
fn show_solutions_bar_chart(ui: &mut Ui, solutions: &Solutions, theme: &Theme) {
    let mut objectives: Vec<_> = solutions
        .solutions
        .iter()
        .flat_map(|s| s.objective())
        .collect();
    objectives.sort();
    if objectives.is_empty() {
        objectives.push(100);
    }
    let min = objectives[0].min(solutions.optimum.unwrap_or(u64::MAX)) as f64 * 0.8;
    let max =
        objectives[objectives.len() - 1].max(solutions.optimum.unwrap_or(u64::MIN)) as f64 * 1.1;

    let bars = solutions
        .solutions
        .iter()
        .enumerate()
        .flat_map(|(i, s)| s.objective().map(|objective| (i, (objective, s.state()))))
        .map(|(i, (objective, state))| {
            Bar::new(i as f64, objective as f64)
                .fill(color_to_egui(theme.state_color(&state)))
                .name(format!("Solution {i} ({state})"))
        })
        .collect();
    let chart = BarChart::new("Solution objectives", bars);
    Plot::new("solutions")
        .height(150.0)
        .default_y_bounds(min, max)
        .allow_zoom(false)
        .allow_scroll(false)
        .allow_boxed_zoom(false)
        .allow_drag(false)
        .allow_axis_zoom_drag(false)
        .show(ui, |plot_ui| {
            plot_ui.add(chart);
            for i in 0..solutions.solutions.len() {
                if solutions.solutions[i].objective().is_none() {
                    plot_ui.add(
                        egui_plot::Text::new(
                            format!("Solution {i} (unparsable)"),
                            PlotPoint::new(0, (max + min) / 2.0),
                            RichText::new("?").size(40.0),
                        )
                        .color(color_to_egui(theme.state_color(&State::Unparsable))),
                    );
                }
            }
            if let Some(optimum) = solutions.optimum {
                plot_ui.hline(HLine::new("Known optimum", optimum as f64));
            }
        });
}
fn show_solution_details(
    ui: &mut Ui,
    solution: &Solution,
    check: &SolutionCheck,
    theme: &Theme,
    type_registry: &TypeRegistry,
) {
    if let Some(objective) = check.objective {
        show_error_box(
            ui,
            |ui| {
                ui.label(format!(
                    "The objective given in the solution {} is incorrect and should be {}.",
                    solution.objective, objective
                ));
            },
            theme,
        );
    };
    if !check.unknown_nodes.is_empty() {
        show_error_box(
            ui,
            |ui| {
                ui.label(format!(
                    "{} nodes not present in the VRP-problem were referenced by the solution.",
                    check.unknown_nodes.len(),
                ));
                for (route, node) in &check.unknown_nodes {
                    ui.label(format!("Node {node} referenced by route {route}"));
                }
            },
            theme,
        );
    }
    if !check.unvisited.is_empty() {
        show_error_box(
            ui,
            |ui| {
                ui.label(format!(
                    "{} nodes were not visited by the solution.",
                    check.unvisited.len(),
                ));
                for node in &check.unvisited {
                    ui.label(format!("Node {node} was not visited."));
                }
            },
            theme,
        );
    }
    if !check.routes_over_capacity.is_empty() {
        show_error_box(
            ui,
            |ui| {
                ui.label(format!(
                    "{} routes exceeded the capacity.",
                    check.routes_over_capacity.len(),
                ));
                for (route, load) in &check.routes_over_capacity {
                    ui.label(format!("Route {route} has a load of {load}."));
                }
            },
            theme,
        );
    }
    if !check.routes_with_duplicate_nodes.is_empty() {
        show_warning_box(
            ui,
            |ui| {
                ui.label(format!(
                    "{} routes revisit a node after having already traversed through it before.",
                    check.routes_with_duplicate_nodes.len(),
                ));
                for (route, load) in &check.routes_with_duplicate_nodes {
                    ui.label(format!(
                        "Route {route} visits the nodes {} more than once.",
                        String::from_iter(
                            load.iter()
                                .map(u32::to_string)
                                .intersperse_with(|| String::from(", "))
                        )
                    ));
                }
            },
            theme,
        );
    }
    if !check.visited_by_many.is_empty() {
        show_warning_box(
            ui,
            |ui| {
                ui.label(format!(
                    "{} nodes were visited by more than one route.",
                    check.visited_by_many.len(),
                ));
                for (node, routes) in &check.visited_by_many {
                    ui.label(format!(
                        "Node {node} was visited by the routes {}.",
                        String::from_iter(
                            routes
                                .iter()
                                .map(u32::to_string)
                                .intersperse_with(|| String::from(", "))
                        )
                    ));
                }
            },
            theme,
        );
    }
    ui_for_value_readonly(solution, ui, type_registry);
}

fn color_to_egui(color: Color) -> Color32 {
    let c = color.to_srgba().to_u8_array();
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

fn show_error_box<R>(ui: &mut Ui, content: impl Fn(&mut Ui) -> R, theme: &Theme) {
    let img = Image::new(egui::include_image!("../../assets/error.png"))
        .tint(color_to_egui(theme.state_color(&State::Invalid)))
        .max_size(egui::Vec2::new(20.0, 20.0));
    show_msg_box(ui, img, content);
}
fn show_warning_box<R>(ui: &mut Ui, content: impl Fn(&mut Ui) -> R, theme: &Theme) {
    let img = Image::new(egui::include_image!("../../assets/warning.png"))
        .tint(color_to_egui(theme.state_color(&State::Warned)))
        .max_size(egui::Vec2::new(20.0, 20.0));
    show_msg_box(ui, img, content);
}
fn show_msg_box<R>(ui: &mut Ui, img: Image<'_>, content: impl Fn(&mut Ui) -> R) {
    ui.horizontal_top(|ui| {
        ui.add(img);
        ui.vertical(content);
    });
}

pub fn show_solution(solution: &Solution2, solution_number: usize, ui: &mut Ui, theme: &Theme) {
    let header_collapsing_id = ui.make_persistent_id(solution_number);
    let should_taggle = ui
        .memory_mut(|m| m.data.get_temp(header_collapsing_id))
        .unwrap_or_default();
    let mut state = CollapsingState::load_with_default_open(ui.ctx(), header_collapsing_id, false);
    if should_taggle {
        state.toggle(ui);

        ui.memory_mut(|m| {
            let should_toggle = m.data.get_temp_mut_or_default::<bool>(header_collapsing_id);
            *should_toggle = false;
        });
    }
    state
        .show_header(ui, |ui| {
            let response = ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Solution {solution_number}")).strong());
                    let image = match solution.state() {
                        State::Valid => {
                            egui::Image::new(egui::include_image!("../../assets/ok.png"))
                        }
                        State::Warned => {
                            egui::Image::new(egui::include_image!("../../assets/warning.png"))
                        }
                        State::Invalid | State::Unparsable => {
                            egui::Image::new(egui::include_image!("../../assets/error.png"))
                        }
                    }
                    .tint(color_to_egui(theme.state_color(&solution.state())))
                    .max_size(egui::Vec2::new(20.0, 20.0));
                    ui.add(image);
                });
                ui.separator();
            });
            let id = ui.make_persistent_id(usize::MAX - solution_number);
            if ui
                .interact(response.response.rect, id, Sense::click())
                .clicked()
            {
                ui.memory_mut(|m| {
                    let should_toggle =
                        m.data.get_temp_mut_or_default::<bool>(header_collapsing_id);
                    *should_toggle = true;
                });
            }
        })
        .body(|ui| {
            solution_details(solution, ui, theme);
        });
}

fn solution_details(solution: &Solution2, ui: &mut Ui, theme: &Theme) {
    match &solution.content {
        SolutionContent::Parsed {
            objective,
            routes,
            diagnostics,
        } => {
            parsed_solution(objective, routes, diagnostics, ui, theme);
        }
        SolutionContent::Unparsable { errors } => {
            solution_parse_errors(errors, ui, theme);
        }
    }
}
fn parsed_solution(
    objective: &Loc<u64>,
    routes: &[Loc<Route2>],
    diagnostics: &SolutionDiagnostics,
    ui: &mut Ui,
    theme: &Theme,
) {
    ui.label("Solution");
}
fn solution_parse_errors(errors: &[Loc<ParseSolutionError>], ui: &mut Ui, theme: &Theme) {
    for err in errors {
        show_error_box(ui, |ui| ui.label(err.to_string()), theme);
    }
}
