use crate::{App, Message, artifact::Artifact, ollama};
use eframe::egui::*;
use std::{io::Write, path::Path};

fn save_file(root: &Path, id: u128, ext: &str, content: &str) -> Result<String, String> {
    let folder = root.join("Exports");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let path = folder.join(format!(
        "{}-{}.{}",
        id,
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
        ext
    ));
    let mut file = std::fs::File::create_new(&path).map_err(|e| e.to_string())?;
    file.write_all(content.as_bytes())
        .map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}
#[derive(Default)]
pub struct Actions {
    pub open: Option<u128>,
    pub edit: Option<(u128, String)>,
    pub changed: bool,
}
impl Actions {
    pub fn panel(
        &mut self,
        ui: &mut Ui,
        a: &mut Artifact,
        root: &Path,
        expanded: bool,
        busy: bool,
        reduced: bool,
    ) {
        let id = a.id;
        ui.push_id((id, a.current), |ui| {
            Frame::new()
                .fill(ui.visuals().extreme_bg_color)
                .stroke(Stroke::new(
                    1_f32,
                    ui.visuals().hyperlink_color.gamma_multiply(0.65),
                ))
                .inner_margin(14)
                .corner_radius(14)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let title = a.title();
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(title)
                                .color(ui.visuals().hyperlink_color)
                                .strong()
                                .size(20.),
                        );
                        if !expanded && ui.button("Expand").clicked() {
                            self.open = Some(id);
                        }
                        ui.menu_button("Actions", |ui| {
                            if ui.button("Copy source").clicked() {
                                ui.ctx().copy_text(a.version().source.clone());
                                ui.close();
                            }
                            if ui.button("Export source").clicked() {
                                let ext = if a.version().mode == "ui" {
                                    "json"
                                } else {
                                    "txt"
                                };
                                let result = save_file(root, id, ext, &a.version().source);
                                ui.data_mut(|d| {
                                    d.insert_temp(Id::new(id), result.unwrap_or_else(|e| e))
                                });
                                ui.close();
                            }
                            if let Some(svg) = a.export_svg()
                                && ui.button("Export SVG").clicked()
                            {
                                let result = save_file(root, id, "svg", &svg);
                                ui.data_mut(|d| {
                                    d.insert_temp(Id::new(id), result.unwrap_or_else(|e| e))
                                });
                                ui.close();
                            }
                            if let Some(html) = a.export_html()
                                && ui.button("Export interactive HTML").clicked()
                            {
                                let result = save_file(root, id, "html", &html);
                                ui.data_mut(|d| {
                                    d.insert_temp(Id::new(id), result.unwrap_or_else(|e| e))
                                });
                                ui.close();
                            }
                            if ui
                                .add_enabled(!busy, Button::new("Ask for changes"))
                                .clicked()
                            {
                                self.edit = Some((id, String::new()));
                                ui.close();
                            }
                            if ui.add_enabled(!busy, Button::new("Regenerate")).clicked() {
                                self.edit = Some((
                                    id,
                                    "Regenerate this artifact with the same behavior.".into(),
                                ));
                                ui.close();
                            }
                            if a.versions.len() > 1 {
                                ui.separator();
                                for i in 0..a.versions.len() {
                                    if ui
                                        .selectable_label(
                                            i == a.current,
                                            format!("Version {}", i + 1),
                                        )
                                        .clicked()
                                    {
                                        a.restore(i);
                                        self.changed = true;
                                        ui.close();
                                    }
                                }
                            }
                        });
                        if ui.button("Reset").clicked() {
                            a.reset();
                            self.changed = true;
                        }
                        if a.can_undo() && ui.button("Undo").clicked() {
                            let _ = a.undo(false);
                            self.changed = true;
                        }
                        if a.can_redo() && ui.button("Redo").clicked() {
                            let _ = a.undo(true);
                            self.changed = true;
                        }
                        if a.busy() && ui.button("Stop").clicked() {
                            a.stop();
                        }
                    });
                    ui.separator();
                    if a.error().is_empty() {
                        match a.render(ui, reduced) {
                            Ok(v) => self.changed |= v,
                            Err(e) => a.fail(e),
                        }
                    }
                    if !a.error().is_empty() {
                        ui.colored_label(ui.visuals().error_fg_color, a.error());
                    }
                    if let Some(s) = ui.data(|d| d.get_temp::<String>(Id::new(id))) {
                        ui.weak(s);
                    }
                    ui.collapsing("Source", |ui| {
                        ScrollArea::both().max_height(200.).show(ui, |ui| {
                            ui.monospace(&a.version().source);
                        });
                    });
                });
        });
    }
}
impl App {
    pub fn workspace(&mut self, ctx: &Context, id: u128) {
        let mut actions = Actions::default();
        let busy = self.stream.is_some();
        CentralPanel::default().show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Back to chat").clicked() {
                    self.workspace = None;
                }
                if ui.button("Fullscreen").clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Fullscreen(
                        !ctx.input(|i| i.viewport().fullscreen.unwrap_or(false)),
                    ));
                }
                if busy && ui.button("Cancel generation").clicked() {
                    self.finish(ctx, Err("Stopped".into()));
                }
                if busy {
                    ui.weak("Generating…");
                }
            });
            if !self.error.is_empty() {
                ui.colored_label(ui.visuals().error_fg_color, &self.error);
            }
            ScrollArea::vertical().show(ui, |ui| {
                if let Some(a) = self.chats[self.active]
                    .messages
                    .iter_mut()
                    .flat_map(|m| &mut m.artifacts)
                    .find(|a| a.id == id)
                {
                    actions.panel(
                        ui,
                        a,
                        &self.store.root,
                        true,
                        busy,
                        self.settings.reduced_motion,
                    );
                } else {
                    self.workspace = None;
                }
            });
        });
        self.dirty |= actions.changed;
        if actions.edit.is_some() {
            self.edit = actions.edit;
        }
    }
    pub fn edit_dialog(&mut self, ctx: &Context) {
        if let Some((id, mut text)) = self.edit.take() {
            let modal=Modal::new(Id::new("revision")).show(ctx,|ui|{
                ui.heading("Revise artifact");
                ui.add(TextEdit::multiline(&mut text).desired_width(380.).desired_rows(4).hint_text("Describe the changes"));
                ui.horizontal(|ui|{
                    if ui.add_enabled(!text.trim().is_empty()&&self.models.contains(&self.settings.model),Button::new("Generate version")).clicked(){
                        if let Some(a)=self.chats[self.active].messages.iter().flat_map(|m|&m.artifacts).find(|a|a.id==id){
                            let v=a.version();
                            let request=Message::new("user",format!("Return one complete revised artifact using the same protocol. Changes requested: {text}\n:::{}\n{}\n:::",v.mode,v.source));
                            self.error.clear();
                            self.revision=Some((id,String::new()));
                            self.stream=Some(ollama::generate(ctx.clone(),&self.settings.model,&[request],"",self.settings.inference(),&self.engine));
                        }
                        return true;
                    }
                    ui.button("Cancel").clicked()
                }).inner
            });
            if !modal.inner && !modal.should_close() {
                self.edit = Some((id, text));
            }
        }
    }
}
pub fn fallback(ui: &mut Ui, error: &str, source: &str) {
    ui.label(RichText::new(format!("Could not render artifact · {error}")).weak());
    ui.collapsing("View source", |ui| {
        ui.monospace(source);
    });
}
