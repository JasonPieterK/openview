//! Typing on Android. The game-style activity gets no text from the phone's keyboard,
//! so a tapped field opens the system's own text box and takes its text back.

use eframe::egui::{self, Event, Id, Key, Modifiers};
use std::sync::mpsc::Receiver;

/// Opens the text box: (current text, is a password). The answer is `None` on Cancel.
pub type Ask = fn(String, bool) -> Receiver<Option<String>>;

#[derive(Default)]
enum Step {
    #[default]
    Idle,
    /// Next frame: copy what the field holds.
    Read(Id),
    Reading(Id, bool),
    Waiting(Id, Receiver<Option<String>>),
    /// Next frame: replace the field's text.
    Write(Id, String),
    Done(Id),
}

#[derive(Default)]
pub struct Typing {
    step: Step,
    /// Where and when the last tap landed.
    tap: Option<(egui::Pos2, f64)>,
}

fn key(key: Key, modifiers: Modifiers) -> Event {
    Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
}

impl Typing {
    /// Before the frame: put our own key presses in.
    pub fn input(&mut self, raw: &mut egui::RawInput) {
        match &mut self.step {
            Step::Read(id) => {
                raw.events.extend([key(Key::A, Modifiers::COMMAND), Event::Copy]);
                self.step = Step::Reading(*id, false);
            }
            Step::Write(id, text) => {
                raw.events.push(key(Key::A, Modifiers::COMMAND));
                raw.events.push(if text.is_empty() { key(Key::Backspace, Modifiers::NONE) } else { Event::Paste(std::mem::take(text)) });
                self.step = Step::Done(*id);
            }
            _ => {}
        }
    }

    /// After the frame's widgets are drawn. Only a tap on a field asks for text: a
    /// box that takes focus by itself must not cover the screen.
    pub fn frame(&mut self, ctx: &egui::Context, ask: Ask) {
        // The game keyboard is never raised: it types nothing and shoves the screen about.
        let field = ctx.output_mut(|o| o.ime.take()).map(|i| (i.rect, i.purpose == egui::IMEPurpose::Password));
        let now = ctx.input(|i| i.time);
        if let Some(p) = ctx.input(|i| i.pointer.primary_clicked().then(|| i.pointer.interact_pos()).flatten()) {
            self.tap = Some((p, now));
        }
        let focus = field.and(ctx.memory(|m| m.focused()));
        let tapped = field.is_some_and(|(rect, _)| self.tap.is_some_and(|(p, at)| now - at < 0.3 && rect.contains(p)));
        match std::mem::take(&mut self.step) {
            Step::Idle => {
                if let Some(id) = focus.filter(|_| tapped) {
                    self.tap = None;
                    self.step = Step::Read(id);
                }
            }
            Step::Reading(id, _) => {
                let mut current = String::new();
                ctx.output_mut(|o| {
                    o.commands.retain(|c| match c {
                        egui::OutputCommand::CopyText(t) => {
                            current.clone_from(t);
                            false
                        }
                        _ => true,
                    });
                });
                self.step = Step::Waiting(id, ask(current, field.is_some_and(|f| f.1)));
            }
            Step::Waiting(id, rx) => match rx.try_recv() {
                Ok(Some(text)) => {
                    ctx.memory_mut(|m| m.request_focus(id));
                    self.step = Step::Write(id, text);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => self.step = Step::Waiting(id, rx),
                _ => ctx.memory_mut(|m| m.surrender_focus(id)),
            },
            Step::Done(id) => ctx.memory_mut(|m| m.surrender_focus(id)),
            other => self.step = other,
        }
        if !matches!(self.step, Step::Idle) {
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(current: String, _: bool) -> Receiver<Option<String>> {
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(Some(format!("{current} edited\nline two"))).unwrap();
        rx
    }

    #[test]
    fn a_focused_field_takes_the_phone_text_once() {
        let (ctx, mut typing, mut text) = (egui::Context::default(), Typing::default(), String::from("old"));
        for frame in 0..14 {
            let mut raw = egui::RawInput { time: Some(f64::from(frame) / 60.0), ..Default::default() };
            let at = egui::pos2(12.0, 12.0);
            let button = |pressed| Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
            match frame {
                1 => raw.events.extend([Event::PointerMoved(at), button(true)]),
                2 => raw.events.push(button(false)),
                _ => {}
            }
            typing.input(&mut raw);
            let mut out = ctx.run_ui(raw, |ui| {
                ui.add(egui::TextEdit::multiline(&mut text));
                typing.frame(ui.ctx(), answer);
            });
            out.textures_delta.clear();
        }
        assert_eq!(text, "old edited\nline two");
    }
}
