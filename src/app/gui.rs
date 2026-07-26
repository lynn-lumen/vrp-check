use std::ops::Deref;

use bevy::prelude::*;
use bevy_egui::{
    egui::{
        Align, CollapsingHeader, Color32, Image, ImageSource, Label, Layout, RichText, ScrollArea,
        Ui, collapsing_header::CollapsingState,
    },
    prelude::*,
};
use egui_plot::{Bar, BarChart, HLine, Plot, PlotPoint};

use crate::{
    SETTINGS,
    app::{
        Selection, VisibleSolution,
        points::{PointColorSource, PointStateManagement},
        theme::ThemeColors,
    },
    check::SolutionDiagnostics,
    child::{ChildProcessStatus, ChildProcessWatcher},
    diagnostics::Severity,
    parsing::{Line, Loc},
    solution::{
        ParseSolutionError, Route, Solution, SolutionCollection, SolutionContent, SolutionState,
    },
    vrp::Vrp,
};

const OK_IMG: ImageSource = egui::include_image!("../../assets/ok.png");
const WARNING_IMG: ImageSource = egui::include_image!("../../assets/warning.png");
const ERROR_IMG: ImageSource = egui::include_image!("../../assets/error.png");

pub struct GuiPlugin;
impl Plugin for GuiPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(EguiPrimaryContextPass, draw_egui);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_egui(
    mut contexts: EguiContexts,
    mut visible_solution: ResMut<VisibleSolution>,
    vrp: Res<Vrp>,
    solutions: Res<SolutionCollection>,
    selection: Option<Res<Selection>>,
    process: NonSend<ChildProcessWatcher>,
    mut theme: ResMut<ThemeColors>,
    mut point_state: ResMut<PointStateManagement>,
    mut show_source: Local<bool>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    egui_extras::install_image_loaders(ctx);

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
                            Image::new(OK_IMG)
                                .tint(color_to_egui(theme.state_color(&SolutionState::Valid)))
                                .max_size(egui::Vec2::new(20.0, 20.0)),
                        );
                    }
                    ChildProcessStatus::Completed(s) if !s.success() => {
                        ui.add(
                            Image::new(ERROR_IMG)
                                .tint(color_to_egui(theme.state_color(&SolutionState::Invalid)))
                                .max_size(egui::Vec2::new(20.0, 20.0)),
                        );
                    }
                    _ => (),
                }
                ui.toggle_value(&mut show_source, status.to_string());
            });

            if let Some(command) = process.command() {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(Label::new(RichText::new(command).code()));
                });
            }
        });
    });

    egui::SidePanel::right("vrp-solutions-panel")
        .min_width(300.0)
        .show(ctx, |ui| {
            ScrollArea::vertical().show(ui, |ui| {
                show_instance(ui, &vrp);
                ui.separator();
                show_node_data(ui, &solutions, point_state.reborrow());
                ui.separator();
                show_solutions(ui, &vrp.vrp_name, &solutions, &mut visible_solution, &theme);
                ui.separator();
                if let Some(selection) = selection {
                    match &*selection {
                        Selection::Point(id) => {
                            fn row<T: ToString>(name: &str, value: &T, ui: &mut Ui) {
                                ui.with_layout(egui::Layout::right_to_left(Align::Min), |ui| {
                                    ui.label(name);
                                });
                                ui.vertical_centered_justified(|ui| {
                                    ui_number(value, ui);
                                });
                                ui.end_row();
                            }
                            let node = vrp.node_coords.get(id).unwrap();
                            egui::Grid::new("solution-data")
                                .num_columns(2)
                                .show(ui, |ui| {
                                    row("customer id", &node.kunden_nummer, ui);
                                    row("demand", &node.demand, ui);
                                    row("x", &node.x, ui);
                                    row("y", &node.y, ui);
                                });
                            // ui_for_value_readonly(node, ui, &type_registry.0.read()); // TODO without bevy-inspector-egui
                        }
                    }
                }
            });
        });
    egui::SidePanel::left("source-panel")
        .min_width(300.0)
        .show_animated(ctx, *show_source, |ui| {
            let row_height = ui.text_style_height(&egui::TextStyle::Monospace);
            egui::ScrollArea::vertical()
                .stick_to_bottom(true)
                .show_rows(
                    ui,
                    row_height,
                    solutions.source().total_line_count(),
                    |ui, lines| {
                        for line in lines {
                            ui.label(
                                egui::RichText::new(
                                    solutions
                                        .source()
                                        .get_line(Line::from(line))
                                        .unwrap_or_default(),
                                )
                                .monospace(),
                            );
                        }
                    },
                );
        });
    egui::Window::new("theme settings")
        .collapsible(true)
        .show(ctx, |ui| {
            theme_settings(theme.reborrow(), point_state.reborrow(), ui)
        });

    println!(
        "theme changed: {}, points changed: {}",
        theme.is_changed(),
        point_state.changed_by()
    );

    Ok(())
}

fn show_node_data(
    ui: &mut Ui,
    solutions: &SolutionCollection,
    mut point_state: Mut<PointStateManagement>,
) {
    println!("points modified before node: {}", point_state.is_changed());

    let point_state_raw = point_state.bypass_change_detection();
    let mut point_state_changed = false;

    let selected_index = point_state_raw
        .color_source
        .map(|s| s.node_data_index)
        .unwrap_or(usize::MAX);
    let selected_column = point_state_raw
        .color_source
        .map(|s| s.node_data_column)
        .unwrap_or(usize::MAX);

    for (i, node_data) in solutions.iter_node_data().iter().enumerate() {
        let header_collapsing_id = ui.make_persistent_id(format!("{i}-node-data"));
        let should_toggle = ui
            .memory_mut(|m| m.data.get_temp(header_collapsing_id))
            .unwrap_or_default();
        let mut state =
            CollapsingState::load_with_default_open(ui.ctx(), header_collapsing_id, false);
        if should_toggle {
            state.toggle(ui);

            ui.memory_mut(|m| {
                let should_toggle = m.data.get_temp_mut_or_default::<bool>(header_collapsing_id);
                *should_toggle = false;
            });
        }
        state
            .show_header(ui, |ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("Node data {}", node_data.name)).strong());

                        let mut checked = i == selected_index;
                        ui.disable();
                        ui.add_enabled(false, egui::Checkbox::new(&mut checked, ""));
                    });
                    ui.separator();
                });
            })
            .body(|ui| {
                egui::Grid::new("node-data-columns")
                    .num_columns(2)
                    .show(ui, |ui| {
                        for (col, name) in node_data.column_names.iter().enumerate() {
                            ui.label(name);
                            let mut checked = i == selected_index && col == selected_column;
                            if ui.checkbox(&mut checked, "").clicked() {
                                if checked {
                                    point_state_raw.color_source = Some(PointColorSource {
                                        node_data_column: col,
                                        node_data_index: i,
                                        range_min: node_data.mins[col],
                                        range_max: node_data.maxs[col],
                                    });
                                } else {
                                    point_state_raw.color_source = None;
                                }
                                point_state_changed = true;
                            }
                            ui.end_row();
                        }
                    });
            });
    }

    if point_state_changed {
        point_state.set_changed();
    }
}
fn show_instance(ui: &mut Ui, vrp: &Vrp) {
    ui.heading(RichText::new(&vrp.meta.name).strong());
    ui.label(&vrp.meta.comment);
    egui::Grid::new("instance-details")
        .num_columns(2)
        .show(ui, |ui| {
            ui.label("Node count");
            ui_number(&vrp.node_coords.len(), ui);
            ui.end_row();
            ui.label("Edge-weight-type");
            ui_number(&vrp.edge_weight_type, ui);
            ui.end_row();
            ui.label("Capacity");
            ui_number(&vrp.capacity, ui);
            ui.end_row();
        });
}

fn show_solutions(
    ui: &mut Ui,
    vrp_name: &str,
    solutions: &SolutionCollection,
    visible: &mut VisibleSolution,
    theme: &ThemeColors,
) {
    if solutions.is_empty() {
        ui.label("No solutions yet");
    } else {
        show_solutions_bar_chart(ui, vrp_name, solutions, theme);
        ui.separator();
        for (i, solution) in solutions.iter().enumerate() {
            show_solution(solution, i, visible, ui, theme);
        }
    }
}
fn show_solutions_bar_chart(
    ui: &mut Ui,
    vrp_name: &str,
    solutions: &SolutionCollection,
    theme: &ThemeColors,
) {
    let mut objectives: Vec<_> = solutions.iter().flat_map(|s| s.objective()).collect();
    objectives.sort();
    if objectives.is_empty() {
        objectives.push(100);
    }
    let min = objectives[0].min(SETTINGS.get_bks(vrp_name).unwrap_or(u64::MAX)) as f64 * 0.8;
    let max = objectives[objectives.len() - 1].max(SETTINGS.get_bks(vrp_name).unwrap_or(u64::MIN))
        as f64
        * 1.1
        + 1.0;

    let bars = solutions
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
            for (i, s) in solutions.iter().enumerate() {
                if s.objective().is_none() {
                    plot_ui.add(
                        egui_plot::Text::new(
                            format!("Solution {i} (unparsable)"),
                            PlotPoint::new(0, (max + min) / 2.0),
                            RichText::new("?").size(40.0),
                        )
                        .color(color_to_egui(theme.state_color(&SolutionState::Unparsable))),
                    );
                }
            }
            // println!("BKS for {vrp_name}: {:?}", SETTINGS.get_bks(vrp_name));
            if let Some(optimum) = SETTINGS.get_bks(vrp_name) {
                plot_ui.hline(HLine::new("Best known solution", optimum as f64));
            }
        });
}

fn color_to_egui(color: Color) -> Color32 {
    let c = color.to_srgba().to_u8_array();
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

fn show_error_box<R>(ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R, theme: &ThemeColors) {
    let img = Image::new(ERROR_IMG)
        .tint(color_to_egui(theme.state_color(&SolutionState::Invalid)))
        .max_size(egui::Vec2::new(20.0, 20.0));
    show_msg_box(ui, img, content);
}
fn show_warning_box<R>(ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R, theme: &ThemeColors) {
    let img = Image::new(WARNING_IMG)
        .tint(color_to_egui(theme.state_color(&SolutionState::Warned)))
        .max_size(egui::Vec2::new(20.0, 20.0));
    show_msg_box(ui, img, content);
}
fn show_msg_box<R>(ui: &mut Ui, img: Image<'_>, content: impl FnOnce(&mut Ui) -> R) {
    ui.horizontal_top(|ui| {
        ui.add(img);
        ui.vertical(content);
    });
}

pub fn show_solution(
    solution: &Solution,
    solution_number: usize,
    visible: &mut VisibleSolution,
    ui: &mut Ui,
    theme: &ThemeColors,
) {
    let header_collapsing_id = ui.make_persistent_id(solution_number);
    let should_toggle = ui
        .memory_mut(|m| m.data.get_temp(header_collapsing_id))
        .unwrap_or_default();
    let mut state = CollapsingState::load_with_default_open(ui.ctx(), header_collapsing_id, false);
    if should_toggle {
        state.toggle(ui);

        ui.memory_mut(|m| {
            let should_toggle = m.data.get_temp_mut_or_default::<bool>(header_collapsing_id);
            *should_toggle = false;
        });
    }
    state
        .show_header(ui, |ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Solution {solution_number}")).strong());

                    let mut checked = *visible == VisibleSolution::Fixed(solution_number);
                    if ui.checkbox(&mut checked, "").clicked() {
                        if checked {
                            *visible = VisibleSolution::Fixed(solution_number);
                        } else {
                            *visible = VisibleSolution::Latest;
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let image = match solution.state() {
                            SolutionState::Valid => egui::Image::new(OK_IMG),
                            SolutionState::Warned => egui::Image::new(WARNING_IMG),
                            SolutionState::Invalid | SolutionState::Unparsable => {
                                egui::Image::new(ERROR_IMG)
                            }
                        }
                        .tint(color_to_egui(theme.state_color(&solution.state())))
                        .max_size(egui::Vec2::new(20.0, 20.0));
                        ui.add(image);
                    });
                });
                ui.separator();
            });
        })
        .body(|ui| {
            solution_details(solution, ui, theme);
        });
}

fn solution_details(solution: &Solution, ui: &mut Ui, theme: &ThemeColors) {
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
    routes: &[Loc<Route>],
    diagnostics: &SolutionDiagnostics,
    ui: &mut Ui,
    theme: &ThemeColors,
) {
    solution_diagnostics(diagnostics, 20, ui, theme);
    egui::Grid::new("solution-data")
        .num_columns(2)
        .show(ui, |ui| {
            ui.with_layout(egui::Layout::right_to_left(Align::Min), |ui| {
                ui.label("objective");
            });
            ui.vertical_centered_justified(|ui| {
                ui_number(objective.deref(), ui);
            });
            ui.end_row();

            ui.with_layout(egui::Layout::right_to_left(Align::Min), |ui| {
                ui.label("routes");
            });
            ui.vertical_centered_justified(|ui| {
                CollapsingHeader::new(format!("{} routes", routes.len())).show(ui, |ui| {
                    for (i, r) in routes.iter().enumerate() {
                        egui::Grid::new(i).num_columns(2).show(ui, |ui| {
                            ui.with_layout(egui::Layout::right_to_left(Align::Min), |ui| {
                                ui.label("id");
                            });
                            ui.vertical_centered_justified(|ui| {
                                ui_number(r.id.deref(), ui);
                            });
                            ui.end_row();

                            ui.with_layout(egui::Layout::right_to_left(Align::Min), |ui| {
                                ui.label("indices");
                            });
                            ui.vertical_centered_justified(|ui| {
                                ui.label("TODO");
                            });
                            ui.end_row();
                        });
                    }
                });
            });
            ui.end_row();
        });
}
fn solution_diagnostics(
    diagnostics: &SolutionDiagnostics,
    max_per_kind: usize,
    ui: &mut Ui,
    theme: &ThemeColors,
) {
    for e in diagnostics.iter_batched(Some(max_per_kind)) {
        let severity = e.severity();
        let ui_content = |ui: &mut Ui| {
            ui.label(e.summary());
            for e in e.diagnostics() {
                ui.label(e.message());
            }
        };
        match severity {
            Severity::Error => show_error_box(ui, ui_content, theme),
            Severity::Warning => show_warning_box(ui, ui_content, theme),
        }
    }
}
fn solution_parse_errors(errors: &[Loc<ParseSolutionError>], ui: &mut Ui, theme: &ThemeColors) {
    for err in errors {
        show_error_box(ui, |ui| ui.label(err.to_string()), theme);
    }
}

fn ui_number<T: ToString>(value: &T, ui: &mut Ui) {
    ui.add(
        egui::Button::new(RichText::new(value.to_string()).monospace())
            .truncate()
            .right_text("")
            .sense(egui::Sense::hover()),
    );
}
fn ui_color(ui: &mut Ui, c: &mut Color) -> bool {
    let rgba = c.to_linear().to_f32_array();
    let mut modified = rgba;
    ui.color_edit_button_rgba_premultiplied(&mut modified);
    let changed = rgba != modified;
    if changed {
        *c = Color::from(LinearRgba::from_f32_array(modified));
    }
    changed
}

fn theme_settings(
    mut theme: Mut<ThemeColors>,
    mut point_state: Mut<PointStateManagement>,
    ui: &mut Ui,
) {
    fn color_row(ui: &mut Ui, name: &str, c: &mut Color) -> bool {
        let mut changed = false;
        ui.with_layout(egui::Layout::right_to_left(Align::Min), |ui| {
            ui.label(name);
        });
        ui.vertical_centered_justified(|ui| {
            changed = ui_color(ui, c);
        });
        ui.end_row();
        changed
    }
    fn float_row(ui: &mut Ui, name: &str, v: &mut f32) -> bool {
        let mut changed = false;
        ui.with_layout(egui::Layout::right_to_left(Align::Min), |ui| {
            ui.label(name);
        });
        ui.vertical_centered_justified(|ui| {
            changed = ui
                .add(egui::DragValue::new(v).range(0.0..=1.0).speed(0.001))
                .changed();
        });
        ui.end_row();
        changed
    }

    egui::Grid::new(0).num_columns(2).show(ui, |ui| {
        let mut theme_changed = false;
        let theme_val = theme.bypass_change_detection();
        let mut point_changed = false;
        let point_state_val = point_state.bypass_change_detection();
        theme_changed |= color_row(ui, "background", &mut theme_val.background);

        theme_changed |= color_row(ui, "depot normal", &mut theme_val.depot.normal);
        theme_changed |= color_row(ui, "depot hovered", &mut theme_val.depot.hovered);
        theme_changed |= color_row(ui, "depot selected", &mut theme_val.depot.selected);

        theme_changed |= color_row(ui, "node normal", &mut theme_val.node.normal);
        theme_changed |= color_row(ui, "node hovered", &mut theme_val.node.hovered);
        theme_changed |= color_row(ui, "node selected", &mut theme_val.node.selected);

        theme_changed |= color_row(ui, "error", &mut theme_val.error);
        theme_changed |= color_row(ui, "warning", &mut theme_val.warning);
        theme_changed |= color_row(ui, "valid", &mut theme_val.valid);

        theme_changed |= float_row(ui, "Solution line alpha", &mut theme_val.line_alpha);
        theme_changed |= float_row(
            ui,
            "Solution depot line alpha",
            &mut theme_val.depot_line_alpha,
        );

        point_changed |= float_row(ui, "node scale", &mut point_state_val.node_scale);
        point_changed |= float_row(ui, "depot scale", &mut point_state_val.depot_scale);

        if theme_changed {
            theme.set_changed();
        }
        if point_changed {
            point_state.set_changed();
        }
    });
}
