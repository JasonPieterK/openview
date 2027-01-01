//! Where a Pine Script is pasted, checked and put on the chart.

use super::*;

#[derive(Default)]
pub(super) struct Editor {
    /// The saved script being changed.
    pub old: Option<String>,
    pub name: String,
    pub code: String,
    pub error: String,
}

impl App {
    pub(super) fn add_script(&mut self, name: &str) {
        let id = format!("custom:{name}");
        let custom = &self.state.custom;
        let script = custom.iter().find(|c| c.name == name).and_then(|c| c.pine.as_deref());
        let inputs = script.is_some_and(|src| openview::pine::check(src, &openview::custom::libraries(custom)).is_ok_and(|m| !m.inputs.is_empty()));
        self.add_study(Study::new(&id, Vec::new()), inputs);
    }

    pub(super) fn delete_script(&mut self, name: &str) {
        let id = format!("custom:{name}");
        self.state.custom.retain(|c| c.name != name);
        for p in &mut self.state.layout.panes {
            p.studies.retain(|s| s.id != id);
        }
        self.editing = None;
        self.views.iter_mut().for_each(|v| v.dirty = true);
    }

    /// Check, save and show the script; the reason when it cannot run.
    fn save_script(&mut self, editor: &Editor) -> Result<(), String> {
        let meta = openview::pine::check(&editor.code, &openview::custom::libraries(&self.state.custom))?;
        let library = openview::pine::is_library(&editor.code);
        // A library is found by its name, so take the one it declares.
        let declared = editor.code.split("library(").nth(1).and_then(|r| r.split(['"', '\'']).nth(1)).filter(|_| library).unwrap_or(&meta.title);
        let typed = if editor.name.trim().is_empty() { declared } else { editor.name.trim() };
        let name: String = if typed.is_empty() { "My script".into() } else { typed.chars().take(40).collect() };
        let script = openview::custom::Custom { name: name.clone(), overlay: meta.overlay, lines: Vec::new(), pine: Some(editor.code.clone()) };
        // Renaming carries the study on the chart along.
        if let Some(old) = editor.old.as_ref().filter(|o| **o != name) {
            let (from, to) = (format!("custom:{old}"), format!("custom:{name}"));
            for s in self.state.layout.panes.iter_mut().flat_map(|p| &mut p.studies).filter(|s| s.id == from) {
                s.id.clone_from(&to);
            }
            self.state.custom.retain(|c| c.name != *old);
        }
        self.state.custom.retain(|c| c.name != name);
        self.state.custom.push(script);
        let id = format!("custom:{name}");
        let studies = &mut self.state.layout.panes[self.active].studies;
        if library {
            self.toast = Some((format!("Library {name} saved"), Instant::now()));
        } else if let Some(s) = studies.iter_mut().find(|s| s.id == id) {
            s.params.clear();
        } else {
            self.add_script(&name);
        }
        self.views.iter_mut().for_each(|v| v.dirty = true);
        Ok(())
    }

    pub(super) fn pine_window(&mut self, ctx: &egui::Context) {
        let Some(t) = dialog_open(ctx, "pine", self.pine.is_some()) else { return };
        let Some(mut editor) = self.pine.take() else { return };
        let mut open = true;
        let mut save = false;
        dialog(ctx, "Pine Script", "pine", t, &mut open, |ui| {
            kit::width(ui, 720.0);
            ui.label("Paste a TradingView indicator, strategy or library (version 4 to 6). A strategy shows a backtest and never trades.");
            ui.add(egui::TextEdit::singleline(&mut editor.name).hint_text("Name (the script's title if empty)").desired_width(320.0));
            // The box fills the room it gets, so that a press anywhere in it starts typing.
            let wrong = motion::presence(ui.ctx(), egui::Id::unique("pine-wrong"), !editor.error.is_empty());
            let high = (kit::rest(ui) - 48.0 - 48.0 * wrong).min(620.0);
            let rows = (high / ui.text_style_height(&egui::TextStyle::Monospace)) as usize;
            egui::ScrollArea::vertical().max_height(high).auto_shrink([false, false]).show(ui, |ui| {
                crate::theme::need_glyphs(ui.ctx(), &editor.code);
                ui.add(egui::TextEdit::multiline(&mut editor.code).code_editor().desired_rows(rows.saturating_sub(1)).desired_width(f32::INFINITY).hint_text("//@version=5\nindicator(\"My EMA\", overlay=true)\nplot(ta.ema(close, 20))"));
            });
            motion::reveal(ui, "pine-error", !editor.error.is_empty(), |ui| {
                ui.colored_label(theme::SELL, &editor.error);
            });
            save = ui.add_enabled(!editor.code.trim().is_empty(), egui::Button::new(format!("{}  Add to chart", icon::PLAY))).clicked();
        });
        if save {
            match self.save_script(&editor) {
                Ok(()) => {
                    self.indicators_open = false;
                    return;
                }
                Err(e) => editor.error = format!("This script cannot run here: {e}"),
            }
        }
        if open {
            self.pine = Some(editor);
        }
    }
}
