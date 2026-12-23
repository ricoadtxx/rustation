//! What surrounds every screen: the icon rail, notices and the progress card.

use crate::App;
use crate::view::dialog::Kind;
use crate::view::pick::Pick;
use eframe::egui::{self, RichText};
use rustation_geo::SegmentKind;
use rustation_gui::style::{self, Icon};
use rustation_gui::text::{self, Text};
use std::time::Duration;

/// How long the status bar keeps what was said about a range.
const SAID_FOR: Duration = Duration::from_secs(6);

impl App {
    pub(crate) fn rail(&mut self, ui: &mut egui::Ui) {
        let lang = self.settings.lang;
        let ctx = ui.ctx().clone();
        let open = self.project.is_some();
        let dialog = self.dialog.as_ref().map(|d| d.kind);
        ui.spacing_mut().item_spacing.y = style::RAIL_GAP;
        let button = |ui: &mut egui::Ui, enabled, icon, name: Text, active| {
            ui.add_enabled_ui(enabled, |ui| {
                style::rail_button(ui, icon, name.get(lang), active)
            })
            .inner
        };
        if button(ui, true, Icon::Home, Text::Home, !open).clicked() {
            self.go_home(&ctx);
        }
        if button(ui, open, Icon::Import, Text::Import, false).clicked() {
            self.pick = Some(Pick::Import);
            ctx.request_repaint();
        }
        // both act on the selected flight
        let selected = self.selected.filter(|_| open);
        let why = if self.busy() {
            Some(Text::WhileRunning)
        } else if self.loading_sbet.is_some() {
            Some(Text::CheckingFiles)
        } else if selected.is_none() {
            Some(Text::SelectFlightFirst)
        } else {
            None
        };
        let named = |name: Text| match why {
            Some(why) => format!("{}: {}", name.get(lang), why.get(lang)),
            None => name.get(lang).to_owned(),
        };
        let response = ui
            .add_enabled_ui(why.is_none(), |ui| {
                let active = dialog == Some(Kind::Sbet);
                style::rail_button(ui, Icon::Satellite, &named(Text::GenerateSbet), active)
            })
            .inner;
        if response.clicked() {
            self.open_dialog(Kind::Sbet, response.id);
        }
        let response = ui
            .add_enabled_ui(why.is_none(), |ui| {
                style::rail_button(ui, Icon::Trajectory, &named(Text::LoadSbet), false)
            })
            .inner;
        if response.clicked()
            && let Some(i) = selected
        {
            self.pick = Some(Pick::LoadSbet(i));
            ctx.request_repaint();
        }
        for (icon, name, kind) in [
            (Icon::Strips, Text::Strips, Kind::Strips),
            (Icon::Palette, Text::Colour, Kind::Colour),
        ] {
            let response = button(ui, open, icon, name, dialog == Some(kind));
            if response.clicked() {
                self.open_dialog(kind, response.id);
            }
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            let active = dialog == Some(Kind::Settings);
            let response = button(ui, true, Icon::Gear, Text::Settings, active);
            if response.clicked() {
                self.open_dialog(Kind::Settings, response.id);
            }
            // above Settings
            let active = dialog == Some(Kind::Export);
            let response = button(ui, open, Icon::Export, Text::Export, active);
            if response.clicked() {
                self.open_dialog(Kind::Export, response.id);
            }
        });
    }

    /// What is going on at the left, the selected flight's CRS and points at the right.
    pub(crate) fn status_bar(&mut self, ui: &mut egui::Ui) {
        let lang = self.settings.lang;
        let loading_cloud = self.viewer.as_ref().and_then(|v| v.cloud_progress());
        let activity = if let Some(batch) = &self.batch {
            let (i, n) = batch.position();
            match batch.phase() {
                Some(phase) if batch.flight().is_none() => {
                    let phase = text::phase(phase).get(lang);
                    format!("{}: {phase}", Text::Processing.get(lang))
                }
                _ => text::processing_of(lang, i, n, batch.progress()),
            }
        } else if self.tracks.loading() {
            text::loading_track(lang, self.tracks.overall())
        } else if let Some(fraction) = loading_cloud {
            text::loading_cloud(lang, fraction)
        } else if let Some(said) = self.said(ui.ctx()) {
            said
        } else if let Some((title, _)) = &self.notice {
            title.get(lang).to_owned()
        } else {
            Text::Ready.get(lang).to_owned()
        };
        let epsg = self
            .project
            .as_ref()
            .zip(self.selected)
            .and_then(|(p, i)| p.flights.get(i))
            .and_then(|f| {
                f.epsg()
                    .or_else(|| Some(self.tracks.track(&f.folder)?.epsg))
            });
        let points = self.viewer.as_ref().and_then(|v| v.points());
        ui.horizontal(|ui| {
            ui.label(RichText::new(activity).small().color(style::MUTED));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let right = text::status_points(lang, epsg, points);
                ui.label(RichText::new(right).small().color(style::MUTED));
            });
        });
    }

    /// What was just changed about a range, else that the shown segment is no survey line.
    fn said(&mut self, ctx: &egui::Context) -> Option<String> {
        if let Some((said, at)) = &self.said {
            match SAID_FOR.checked_sub(at.elapsed()) {
                Some(left) => {
                    ctx.request_repaint_after(left);
                    return Some(said.clone());
                }
                None => self.said = None,
            }
        }
        let i = self.viewer.as_ref()?.active()?;
        let track = self.edited_track(self.selected?)?;
        let s = track.segments.get(i)?;
        let name = text::track_name(s.kind, s.number);
        (s.kind != SegmentKind::Survey).then(|| text::not_a_line(self.settings.lang, &name))
    }

    /// The notice, if there is one: title in words, details, close button.
    pub(crate) fn notice(&mut self, ui: &mut egui::Ui) {
        let lang = self.settings.lang;
        let Some((title, detail)) = &self.notice else {
            return;
        };
        let leave = self.leaving.filter(|_| *title == Text::ProjectError);
        let (mut close, mut discard) = (false, false);
        style::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title.get(lang)).strong().color(style::ERROR));
            if !detail.is_empty() {
                egui::ScrollArea::vertical()
                    .id_salt("notice")
                    .max_height(style::NOTICE_HEIGHT)
                    .show(ui, |ui| ui.label(detail));
            }
            ui.horizontal_wrapped(|ui| {
                close = ui.button(Text::Dismiss.get(lang)).clicked();
                discard = leave.is_some()
                    && style::danger_button(ui, Text::LeaveUnsaved.get(lang)).clicked();
            });
        });
        if close || discard {
            self.notice = None;
            self.leaving = None;
        }
        if discard && let Some(leave) = leave {
            let ctx = ui.ctx().clone();
            self.discard(&ctx, leave);
        }
    }

    pub(crate) fn progress_card(&mut self, ctx: &egui::Context) {
        let lang = self.settings.lang;
        if !self.busy() {
            return;
        }
        let margin = style::PROGRESS_CARD_MARGIN;
        let room = ctx.content_rect().width() - 2.0 * style::DIALOG_GAP;
        let width = style::PROGRESS_CARD_WIDTH.min(room) - margin.sum().x;
        egui::Modal::new(egui::Id::unique("progress"))
            .backdrop_color(style::BACKDROP)
            .frame(style::dialog_frame(style::RADIUS_PROGRESS_CARD, margin))
            .show(ctx, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = style::PROGRESS_CARD_GAP;
                self.notice(ui);
                if self.export.running() {
                    self.export_progress(ui);
                    return;
                }
                let Some(batch) = &mut self.batch else {
                    return;
                };
                // The card takes the focus, so the keyboard starts on the safe choice.
                let take_focus = |ui: &egui::Ui, r: &egui::Response| {
                    if ui.memory(|m| m.focused().is_none()) {
                        r.request_focus();
                    }
                };
                if self.confirm_close {
                    ui.label(Text::ConfirmClose.get(lang));
                    ui.horizontal(|ui| {
                        let keep = ui.button(Text::KeepRunning.get(lang));
                        take_focus(ui, &keep);
                        if keep.clicked() {
                            self.confirm_close = false;
                        }
                        if style::danger_button(ui, Text::StopAndClose.get(lang)).clicked() {
                            self.confirm_close = false;
                            self.closing = true;
                            batch.cancel();
                            ctx.request_repaint();
                        }
                    });
                    return;
                }
                let title = if batch.is_sbet() {
                    Text::SbetRunning
                } else {
                    Text::Processing
                };
                ui.label(RichText::new(title.get(lang)).size(style::FONT_DIALOG));
                let (i, n) = batch.position();
                let phase = batch.phase();
                // the steps of a joint run that belong to no single flight name none
                if phase.is_none() || batch.flight().is_some() {
                    ui.label(text::flight_of(lang, i, n));
                }
                if let (Some(k), Some(p)) = (batch.flight(), &self.project) {
                    ui.strong(&p.flights[k].name);
                }
                let step = match (phase, batch.step()) {
                    _ if batch.is_sbet() => Text::StepTrajectory,
                    (_, (1, 2)) => Text::StepTrajectory,
                    (Some(phase), _) => text::phase(phase),
                    (None, _) => Text::StepCloud,
                };
                ui.label(step.get(lang));
                style::progress(ui, batch.progress(), Text::Working.get(lang));
                ui.label(text::elapsed(lang, batch.elapsed().as_secs()));
                if batch.cancelling() {
                    ui.label(Text::Cancelling.get(lang));
                } else {
                    let cancel = ui.button(Text::Cancel.get(lang));
                    take_focus(ui, &cancel);
                    if cancel.clicked() {
                        batch.cancel();
                        ctx.request_repaint();
                    }
                }
            });
    }
}
