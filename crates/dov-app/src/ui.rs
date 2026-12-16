//! The rack window: menu bar, the rack itself, a monitor panel with the
//! output and probe previews, engine telemetry, and the status line.

use std::path::{Path, PathBuf};

use dov_core::{ModuleId, RasterStd};
use dov_engine::{EngineStats, IntervalSummary, TempoSync};
use egui::containers::menu;
use egui::load::SizedTexture;
use egui::{Color32, Key, KeyboardShortcut, Modifiers, RichText, Stroke, Ui, vec2};

use crate::art;
use crate::library::Library;
use crate::rack::Rack;
use crate::rack_view::{self, ProbeView, RackView};
use crate::theme::{self, ACCENT, BG, GREEN, LINE, MUTED, RED, SURFACE, TEXT};

pub const PATCH_DIR: &str = "patches";
pub const PATCH_EXT: &str = "dov";

/// Where patches and captures go: the working directory when run from a
/// terminal, or ~/Documents/Destruct-O-Vision for the app bundle, which macOS
/// starts in `/`. `DOV_HOME` overrides both.
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("DOV_HOME") {
        return dir.into();
    }
    let bundled =
        std::env::current_exe().is_ok_and(|exe| exe.to_string_lossy().contains(".app/Contents/MacOS"));
    match std::env::var_os("HOME") {
        Some(home) if bundled => Path::new(&home).join("Documents").join("Destruct-O-Vision"),
        _ => PathBuf::new(),
    }
}

pub fn patch_dir() -> PathBuf {
    data_dir().join(PATCH_DIR)
}

pub enum UiAction {
    SetRaster(RasterStd),
    ShowOutput,
    Fullscreen(usize),
    Windowed,
    Snapshot,
    /// Record the output window to a movie, or stop.
    StartMovie(dov_io::Codec),
    StopMovie,
    /// The global tempo, in beats a minute.
    SetTempo(f64),
    SetSync(TempoSync),
    NewPatch,
    LoadShowcase,
    LoadDemo,
    LoadCameraDemo,
    LoadAudioDemo,
    LoadAnalogDemo,
    LoadScanDemo,
    LoadWobbulator,
    LoadTimeDemo,
    LoadLabDemo,
    LoadGlitchDemo,
    OpenModulesFolder,
    ReloadModules,
    NewModule,
    Open(PathBuf),
    Save,
    SaveAs(PathBuf),
    Quit,
    /// Ask for a movie file.
    ChooseMovie(ModuleId),
}

#[derive(Clone, Copy)]
pub enum MovieState {
    Idle,
    Starting,
    Recording(std::time::Instant),
    Finishing,
}

impl MovieState {
    fn action(self) -> Option<UiAction> {
        match self {
            Self::Idle => Some(UiAction::StartMovie(dov_io::Codec::H264)),
            Self::Starting | Self::Recording(_) => Some(UiAction::StopMovie),
            Self::Finishing => None,
        }
    }
}

pub struct FrameData<'a> {
    pub stats: EngineStats,
    pub output_preview: egui::TextureId,
    pub probe: ProbeView,
    pub probing: bool,
    pub monitors: &'a [String],
    pub output_shown: bool,
    pub ui_frames: IntervalSummary,
    pub status: Option<&'a str>,
    pub modules: ModulesView<'a>,
    pub movie: MovieState,
}

/// The user's modules folder, for the Modules menu.
pub struct ModulesView<'a> {
    pub dir: &'a Path,
    pub count: usize,
    /// Files and packages that failed to load, with what's wrong.
    pub errors: &'a [(PathBuf, String)],
}

#[derive(Default)]
pub struct AppUi {
    /// Simulated UI work per frame, in milliseconds.
    pub load_ms: f32,
    pub rack_view: RackView,
    pub library: Library,
    pub monitor_hidden: bool,
    pub help: bool,
    /// Patch replacement or close request awaiting the user's decision.
    pub pending: Option<UiAction>,
    /// Name being typed in the Save As dialog.
    pub save_as: Option<String>,
    /// The tempo being dragged or typed, until it's let go.
    pub tempo_edit: Option<f64>,
    /// Recent taps of Tap, for tap tempo.
    pub taps: Vec<std::time::Instant>,
    /// Frame rate for the Raster menu's sizes, picked while on NTSC or PAL.
    pub raster_rate: Option<f64>,
    /// Width and height being typed in the Raster menu, while it's open.
    pub custom_size: Option<[u32; 2]>,
}

/// A width and height, and what they're for.
type RasterSize = (u32, u32, &'static str);

/// Sizes in the Raster menu, by shape.
const RASTER_SIZES: [(&str, &[RasterSize]); 3] = [
    (
        "Horizontal",
        &[
            (1280, 720, "HD 720p"),
            (1920, 1080, "Full HD 1080p"),
            (2560, 1440, "QHD 1440p"),
            (3840, 2160, "4K UHD"),
        ],
    ),
    (
        "Vertical",
        &[
            (720, 1280, "HD"),
            (1080, 1920, "Full HD: Reels, TikTok, Shorts"),
            (1440, 2560, "QHD"),
            (2160, 3840, "4K UHD"),
        ],
    ),
    (
        "Square and portrait",
        &[
            (1080, 1080, "Square posts, 1:1"),
            (1080, 1350, "Portrait posts, 4:5"),
        ],
    ),
];

/// Frame rates for the Raster menu's sizes.
const RASTER_RATES: [f64; 5] = [24.0, 25.0, 30.0, 50.0, 60.0];

/// Taps further apart than this start a new tempo.
const TAP_GAP: std::time::Duration = std::time::Duration::from_secs(2);
/// Taps the tempo is averaged over.
const TAPS: usize = 5;

impl AppUi {
    /// Draws the window. Returns the module output to probe.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        rack: &mut Rack,
        f: &FrameData,
        actions: &mut Vec<UiAction>,
    ) -> Option<(ModuleId, usize)> {
        self.shortcuts(ui, rack, f.movie, actions);
        egui::Panel::top("menu")
            .frame(bar(BG, 9))
            .show(ui, |ui| self.menu_bar(ui, rack, f, actions));
        egui::Panel::bottom("strip")
            .frame(bar(SURFACE, 7))
            .show(ui, |ui| self.toolbar(ui, rack, f, actions));
        if !self.monitor_hidden {
            let max = (ui.available_width() * 0.42).clamp(280.0, 620.0);
            egui::Panel::right("monitor")
                .default_size(320.0)
                .size_range(280.0..=max)
                .resizable(true)
                .frame(egui::Frame::NONE.fill(SURFACE).inner_margin(12))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| self.monitor_panel(ui, rack, f, actions));
                });
        }
        let mut probe = None;
        egui::CentralPanel::no_frame().show(ui, |ui| probe = self.rack_view.show(ui, rack, &f.probe));
        if let Some(id) = self.rack_view.choose_movie.take() {
            actions.push(UiAction::ChooseMovie(id));
        }
        if let Some(at) = self.rack_view.browse_at.take() {
            self.library.open(Some(at));
        }
        if self.save_as.is_some() {
            self.save_as_window(ui, actions);
        } else if self.pending.is_some() {
            self.confirm_replace(ui, rack, actions);
        } else if self.help {
            self.help_window(ui);
        } else if let Some((ty, at)) = self.library.show(ui.ctx()) {
            if let Some(pos) = at {
                self.rack_view.add_at(rack, ty, pos);
            } else {
                let row = rack.modules.iter().map(|m| m.pos.0).max().unwrap_or(0);
                let id = rack.add_module(ty, row, rack.row_end(row));
                self.rack_view.reveal(rack, id);
            }
        } else if let Some(ty) = self.library.take_drag() {
            self.rack_view.drag_from_library(ty);
        }
        probe
    }

    fn shortcuts(&mut self, ui: &mut Ui, rack: &mut Rack, movie: MovieState, actions: &mut Vec<UiAction>) {
        if self.library.is_open()
            || self.help
            || self.pending.is_some()
            || self.save_as.is_some()
            || self.rack_view.dragging()
            || egui::Popup::is_any_open(ui.ctx())
        {
            return;
        }
        let shortcut = |mods, key| ui.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(mods, key)));
        if shortcut(Modifiers::COMMAND | Modifiers::SHIFT, Key::S) {
            self.save_as = Some(patch_name(rack));
        } else if shortcut(Modifiers::COMMAND, Key::S) {
            actions.push(UiAction::Save);
        }
        if ui.ctx().text_edit_focused() || self.save_as.is_some() {
            return;
        }
        if shortcut(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) {
            rack.redo();
        } else if shortcut(Modifiers::COMMAND, Key::Z) {
            rack.undo();
        }
        if shortcut(Modifiers::COMMAND, Key::R) {
            actions.extend(movie.action());
        }
        if shortcut(Modifiers::COMMAND, Key::K) || shortcut(Modifiers::NONE, Key::Tab) {
            self.library.open(None);
        } else if shortcut(Modifiers::NONE, Key::F1) {
            self.help = true;
        } else if shortcut(Modifiers::NONE, Key::F) {
            self.rack_view.fit();
        } else if shortcut(Modifiers::NONE, Key::C) {
            self.rack_view.dim_cables ^= true;
        } else if shortcut(Modifiers::NONE, Key::M) {
            self.monitor_hidden ^= true;
        } else if let Some(id) = self.rack_view.hovered_module {
            if shortcut(Modifiers::COMMAND, Key::D) {
                if let Some(new) = rack.duplicate(id) {
                    self.rack_view.reveal(rack, new);
                }
            } else if shortcut(Modifiers::NONE, Key::Delete) || shortcut(Modifiers::NONE, Key::Backspace) {
                rack.remove_module(id);
            }
        }
    }

    /// One control strip below the rack. Temporary messages share the
    /// patch readout so the controls stay put while the player works.
    fn toolbar(&mut self, ui: &mut Ui, rack: &mut Rack, f: &FrameData, actions: &mut Vec<UiAction>) {
        let wide = ui.available_width() > 900.0;
        ui.horizontal(|ui| {
            ui.set_height(26.0);
            ui.spacing_mut().item_spacing.x = if wide { 7.0 } else { 4.0 };
            if ui
                .add(
                    egui::Button::new(RichText::new("+ Module").color(ACCENT))
                        .stroke((1.0, ACCENT.gamma_multiply(0.7))),
                )
                .on_hover_text("Open the module library  ·  Tab")
                .clicked()
            {
                self.library.open(None);
            }
            if wide {
                if ui
                    .add_enabled(rack.can_undo(), egui::Button::new("Undo").frame(false))
                    .clicked()
                {
                    rack.undo();
                }
                if ui
                    .add_enabled(rack.can_redo(), egui::Button::new("Redo").frame(false))
                    .clicked()
                {
                    rack.redo();
                }
            }
            ui.separator();
            if ui.button("Save").on_hover_text("Save patch").clicked() {
                actions.push(UiAction::Save);
            }
            if rack.modified {
                led(ui, ACCENT).on_hover_text("Unsaved changes");
            }
            if let MovieState::Recording(since) = f.movie
                && (wide || self.monitor_hidden)
            {
                led(ui, RED);
                ui.colored_label(RED, format!("REC {}", clock(since.elapsed())));
            }
            let right = if wide { 413.0 } else { 337.0 };
            let w = (ui.available_width() - right).max(42.0);
            let name = patch_name(rack);
            let readout = f.status.unwrap_or_else(|| {
                if self.rack_view.dragging() {
                    "Release to place  ·  Esc to cancel"
                } else if rack.modules.is_empty() {
                    "Press Tab to add a module"
                } else {
                    &name
                }
            });
            ui.allocate_ui(vec2(w, 24.0), |ui| {
                ui.add(
                    egui::Label::new(RichText::new(readout).color(if f.status.is_some() {
                        TEXT
                    } else {
                        MUTED
                    }))
                    .truncate(),
                )
                .on_hover_text(format!(
                    "{readout}\n{}   ·   {}",
                    plural(rack.modules.len(), "module"),
                    plural(rack.cables.len(), "cable")
                ));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(egui::Button::new("?").frame(false))
                    .on_hover_text("Shortcuts  ·  F1")
                    .clicked()
                {
                    self.help = true;
                }
                ui.toggle_value(&mut self.monitor_hidden, "Rack only")
                    .on_hover_text("Toggle monitor  ·  M");
                ui.separator();
                let view = &mut self.rack_view;
                if ui.button("Fit").on_hover_text("Fit all modules  ·  F").clicked() {
                    view.fit();
                }
                let zoom = view.zoom();
                if ui.button("+").on_hover_text("Zoom in").clicked() {
                    view.set_zoom(zoom * 1.25);
                }
                if ui
                    .add_sized(
                        [49.0, 24.0],
                        egui::Button::new(RichText::new(format!("{:.0}%", zoom * 100.0)).monospace())
                            .frame(false),
                    )
                    .on_hover_text("Reset to 100%")
                    .clicked()
                {
                    view.set_zoom(1.0);
                }
                if ui.button("−").on_hover_text("Zoom out").clicked() {
                    view.set_zoom(zoom / 1.25);
                }
                ui.separator();
                ui.toggle_value(&mut view.dim_cables, if wide { "Dim cables" } else { "Dim" })
                    .on_hover_text("Dim cables  ·  C");
            });
        });
    }

    fn menu_bar(&mut self, ui: &mut Ui, rack: &mut Rack, f: &FrameData, actions: &mut Vec<UiAction>) {
        let width = ui.available_width();
        egui::MenuBar::new().ui(ui, |ui| {
            ui.spacing_mut().item_spacing.x = if width > 900.0 { 12.0 } else { 5.0 };
            brand(ui, width > 975.0);
            ui.separator();
            ui.menu_button("File", |ui| {
                if ui.button("New patch").clicked() {
                    self.replace(rack, UiAction::NewPatch, actions);
                    ui.close();
                }
                ui.menu_button("Open patch", |ui| {
                    let patches = list_patches();
                    if patches.is_empty() {
                        ui.weak(format!("No patches in {} yet", patch_dir().display()));
                    }
                    egui::ScrollArea::vertical().max_height(306.0).show(ui, |ui| {
                        for path in patches {
                            let name = path.file_stem().unwrap_or_default().to_string_lossy();
                            if ui.button(name.as_ref()).clicked() {
                                self.replace(rack, UiAction::Open(path), actions);
                                ui.close();
                            }
                        }
                    });
                });
                ui.menu_button("Demo patches", |ui| {
                    for (name, action) in [
                        ("Showcase", UiAction::LoadShowcase),
                        ("Feedback", UiAction::LoadDemo),
                        ("Analog", UiAction::LoadAnalogDemo),
                        ("Scan Processor", UiAction::LoadScanDemo),
                        ("Wobbulator", UiAction::LoadWobbulator),
                        ("Delay & key", UiAction::LoadTimeDemo),
                        ("3D & text", UiAction::LoadLabDemo),
                        ("Glitch", UiAction::LoadGlitchDemo),
                        ("Camera", UiAction::LoadCameraDemo),
                        ("Audio", UiAction::LoadAudioDemo),
                    ] {
                        if ui.button(name).clicked() {
                            self.replace(rack, action, actions);
                            ui.close();
                        }
                    }
                });
                ui.separator();
                if ui.add(command(ui, "Save", Key::S, false)).clicked() {
                    actions.push(UiAction::Save);
                    ui.close();
                }
                if ui.add(command(ui, "Save as…", Key::S, true)).clicked() {
                    self.save_as = Some(patch_name(rack));
                    ui.close();
                }
            });
            ui.menu_button("Edit", |ui| {
                if ui
                    .add_enabled(rack.can_undo(), command(ui, "Undo", Key::Z, false))
                    .clicked()
                {
                    rack.undo();
                    ui.close();
                }
                if ui
                    .add_enabled(rack.can_redo(), command(ui, "Redo", Key::Z, true))
                    .clicked()
                {
                    rack.redo();
                    ui.close();
                }
                ui.separator();
                if ui
                    .add(egui::Button::new("Fit rack to window").shortcut_text("F"))
                    .clicked()
                {
                    self.rack_view.fit();
                    ui.close();
                }
                if ui
                    .add(egui::Button::new("Keyboard shortcuts").shortcut_text("F1"))
                    .clicked()
                {
                    self.help = true;
                    ui.close();
                }
            });
            let m = &f.modules;
            let title = match m.errors.len() {
                0 => "Modules".to_string(),
                n => format!("Modules ⚠ {n}"),
            };
            ui.menu_button(title, |ui| {
                if ui
                    .add(egui::Button::new("Add module…").shortcut_text("Tab"))
                    .clicked()
                {
                    self.library.open(None);
                    ui.close();
                }
                ui.separator();
                ui.label(format!("{} from {}", plural(m.count, "module"), m.dir.display()));
                let mut art_on = art::enabled();
                let art_label = format!("Panel art ({})", plural(art::count(), "panel"));
                if ui
                    .checkbox(&mut art_on, art_label)
                    .on_hover_text(
                        "SVG panels from the modules folder: panels/<module-id>.svg restyles any module",
                    )
                    .changed()
                {
                    art::set_enabled(art_on);
                    rack.reflow();
                }
                if ui
                    .button("New module…")
                    .on_hover_text("Write a starter module file into the folder")
                    .clicked()
                {
                    actions.push(UiAction::NewModule);
                    ui.close();
                }
                if ui.button("Open modules folder").clicked() {
                    actions.push(UiAction::OpenModulesFolder);
                    ui.close();
                }
                if ui
                    .button("Reload")
                    .on_hover_text("Files reload by themselves when they change")
                    .clicked()
                {
                    actions.push(UiAction::ReloadModules);
                    ui.close();
                }
                if !m.errors.is_empty() {
                    ui.separator();
                    for (path, error) in m.errors {
                        let name = path.file_name().map_or_else(
                            || path.display().to_string(),
                            |n| n.to_string_lossy().into_owned(),
                        );
                        let first = error.lines().find(|l| !l.trim().is_empty()).unwrap_or_default();
                        ui.colored_label(egui::Color32::from_rgb(240, 110, 90), format!("{name}: {first}"))
                            .on_hover_text(egui::RichText::new(error).monospace());
                    }
                }
            });
            // Clicks inside stay in, for the custom size; picking a raster
            // closes it.
            let (_, open) = menu::MenuButton::new("Raster")
                .config(menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside))
                .ui(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(ui.ctx().content_rect().height() - 80.0)
                        .show(ui, |ui| self.raster_menu(ui, f, actions));
                });
            if open.is_none() {
                self.custom_size = None;
            }
            ui.menu_button("Output", |ui| {
                let label = if f.output_shown {
                    "Focus output window"
                } else {
                    "Show output window"
                };
                if ui.button(label).clicked() {
                    actions.push(UiAction::ShowOutput);
                    ui.close();
                }
                if f.monitors.is_empty() {
                    ui.label("No active displays (asleep or locked?)");
                }
                for (i, name) in f.monitors.iter().enumerate() {
                    if ui.button(format!("Fullscreen on {name}")).clicked() {
                        actions.push(UiAction::Fullscreen(i));
                        ui.close();
                    }
                }
                if ui.button("Windowed").clicked() {
                    actions.push(UiAction::Windowed);
                    ui.close();
                }
                ui.separator();
                if ui.button("Snapshot").clicked() {
                    actions.push(UiAction::Snapshot);
                    ui.close();
                }
                match f.movie {
                    MovieState::Finishing => {
                        ui.weak("Finishing movie…");
                    }
                    MovieState::Starting | MovieState::Recording(_) => {
                        let stop = egui::Button::new("Stop recording").shortcut_text(
                            ui.ctx()
                                .format_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::R)),
                        );
                        if ui.add(stop).clicked() {
                            actions.push(UiAction::StopMovie);
                            ui.close();
                        }
                    }
                    MovieState::Idle => {
                        let h264 = egui::Button::new("Record movie (H.264)").shortcut_text(
                            ui.ctx()
                                .format_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::R)),
                        );
                        if ui
                            .add(h264)
                            .on_hover_text(
                                "A small MP4 that plays anywhere, of the output window as it shows",
                            )
                            .clicked()
                        {
                            actions.push(UiAction::StartMovie(dov_io::Codec::H264));
                            ui.close();
                        }
                        if ui
                            .button("Record movie (ProRes)")
                            .on_hover_text("A big QuickTime movie that keeps every scan line, for editing")
                            .clicked()
                        {
                            actions.push(UiAction::StartMovie(dov_io::Codec::ProRes));
                            ui.close();
                        }
                    }
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.tempo_bar(ui, rack, f, actions);
            });
        });
    }

    /// The global tempo: where it comes from, the beat, the tempo itself and
    /// Tap, right to left.
    fn tempo_bar(&mut self, ui: &mut Ui, rack: &Rack, f: &FrameData, actions: &mut Vec<UiAction>) {
        let tempo = f.stats.tempo;
        if ui.available_width() > 449.0 {
            match tempo.sync {
                TempoSync::Internal => {}
                TempoSync::Link => {
                    ui.weak(match tempo.peers {
                        0 => "no peers".to_string(),
                        1 => "1 peer".to_string(),
                        n => format!("{n} peers"),
                    });
                }
                TempoSync::MidiClock => {
                    ui.weak(if tempo.receiving {
                        "receiving"
                    } else {
                        "waiting for clock"
                    });
                }
            }
        }
        let name = |s: TempoSync| match s {
            TempoSync::Internal => "Internal",
            TempoSync::Link => "Ableton Link",
            TempoSync::MidiClock => "MIDI clock",
        };
        egui::ComboBox::from_id_salt("tempo sync")
            .width(110.0)
            .selected_text(name(tempo.sync))
            .show_ui(ui, |ui| {
                for sync in [TempoSync::Internal, TempoSync::Link, TempoSync::MidiClock] {
                    if ui.selectable_label(tempo.sync == sync, name(sync)).clicked() && tempo.sync != sync {
                        actions.push(UiAction::SetSync(sync));
                    }
                }
            })
            .response
            .on_hover_text(
                "Where the tempo comes from: this patch, an Ableton Link session (Live, or any Link app \
                 on this Mac or the network), or MIDI clock from any device",
            );
        beat_lights(ui, tempo.beats);

        // MIDI clock sets the tempo; otherwise it's ours (and Link's).
        let editable = tempo.sync != TempoSync::MidiClock;
        let shown = match tempo.sync {
            TempoSync::Internal => rack.tempo(),
            _ => tempo.bpm,
        };
        let mut bpm = self.tempo_edit.unwrap_or(shown);
        let drag = ui.add_enabled(
            editable,
            egui::DragValue::new(&mut bpm)
                .range(20.0..=300.0)
                .speed(0.1)
                .fixed_decimals(1)
                .suffix(" BPM"),
        );
        if drag.changed() {
            actions.push(UiAction::SetTempo(bpm));
        }
        self.tempo_edit = (drag.dragged() || drag.has_focus()).then_some(bpm);

        let tap = ui
            .add_enabled(editable, egui::Button::new("Tap"))
            .on_hover_text("Tap the beat to set the tempo");
        if tap.clicked() {
            let now = std::time::Instant::now();
            if self.taps.last().is_some_and(|&t| now - t > TAP_GAP) {
                self.taps.clear();
            }
            self.taps.push(now);
            if self.taps.len() > TAPS {
                self.taps.remove(0);
            }
            if let (Some(&first), Some(&last)) = (self.taps.first(), self.taps.last())
                && self.taps.len() > 1
            {
                let beat = (last - first).as_secs_f64() / (self.taps.len() - 1) as f64;
                actions.push(UiAction::SetTempo(((60.0 / beat) * 10.0).round() / 10.0));
            }
        }
    }

    /// The Raster menu: the broadcast standards, sizes for the screens video
    /// is made for at a frame rate, and any size typed in.
    fn raster_menu(&mut self, ui: &mut Ui, f: &FrameData, actions: &mut Vec<UiAction>) {
        let current = f.stats.raster;
        let (width, height) = current.active_size();
        // The sizes share a frame rate; NTSC and PAL have their own.
        let rate = if current.interlaced {
            self.raster_rate.unwrap_or(60.0)
        } else {
            current.nominal_rate()
        };
        let heading = |ui: &mut Ui, text: &str| ui.label(egui::RichText::new(text).small().weak());
        let mut pick = |ui: &mut Ui, std: RasterStd, label: String| {
            if ui.selectable_label(current == std, label).clicked() {
                actions.push(UiAction::SetRaster(std));
                ui.close();
            }
        };
        heading(ui, "Broadcast");
        for std in [RasterStd::NTSC, RasterStd::PAL] {
            pick(ui, std, std.name());
        }
        for (shape, sizes) in RASTER_SIZES {
            ui.separator();
            heading(ui, shape);
            for &(w, h, what) in sizes {
                pick(ui, RasterStd::progressive(w, h, rate), format!("{w}×{h}  {what}"));
            }
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.label("Frame rate");
            for r in RASTER_RATES {
                if ui.selectable_label(rate == r, format!("{r}")).clicked() {
                    self.raster_rate = Some(r);
                    if !current.interlaced {
                        actions.push(UiAction::SetRaster(RasterStd::progressive(width, height, r)));
                    }
                }
            }
        });
        ui.separator();
        heading(ui, "Custom size");
        let [mut w, mut h] = self.custom_size.unwrap_or([width, height]);
        ui.horizontal(|ui| {
            let sides = RasterStd::MIN_SIDE..=RasterStd::MAX_SIDE;
            ui.add(egui::DragValue::new(&mut w).range(sides.clone()).speed(2.0));
            ui.label("×");
            ui.add(egui::DragValue::new(&mut h).range(sides).speed(2.0));
            if ui
                .button("Swap")
                .on_hover_text("Swap width and height, to turn horizontal into vertical")
                .clicked()
            {
                std::mem::swap(&mut w, &mut h);
            }
            // Even sides, for movies.
            let std = RasterStd::progressive(w.next_multiple_of(2), h.next_multiple_of(2), rate);
            if ui.add_enabled(std != current, egui::Button::new("Use")).clicked() {
                actions.push(UiAction::SetRaster(std));
                ui.close();
            }
        });
        self.custom_size = Some([w, h]);
    }

    fn monitor_panel(&mut self, ui: &mut Ui, rack: &Rack, f: &FrameData, actions: &mut Vec<UiAction>) {
        let width = ui.available_width();
        let raster = f.stats.raster;
        let size = rack_view::fit(f.probe.aspect, vec2(width, width));
        ui.horizontal(|ui| {
            ui.label(theme::caption("OUTPUT"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(raster.name()).monospace().size(12.0).color(GREEN));
            });
        });
        ui.add_space(3.0);
        let (frame, response) = ui.allocate_exact_size(vec2(width, size.y), egui::Sense::click());
        let image = egui::Rect::from_center_size(frame.center(), size);
        ui.painter().rect_filled(frame, 3.0, Color32::BLACK);
        ui.painter().image(
            f.output_preview,
            image,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(if f.output_shown {
                "Bring the output window forward"
            } else {
                "Show the output window"
            })
            .clicked()
        {
            actions.push(UiAction::ShowOutput);
        }
        let (w, h) = raster.active_size();
        let rate = raster.nominal_rate();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{w}×{h}"))
                    .monospace()
                    .size(12.0)
                    .color(MUTED),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let unit = if raster.interlaced { "Hz" } else { "fps" };
                ui.label(
                    RichText::new(format!("{rate} {unit}"))
                        .size(12.0)
                        .monospace()
                        .color(MUTED),
                );
            });
        });
        ui.add_space(3.0);
        ui.horizontal(|ui| {
            let button = vec2((width - ui.spacing().item_spacing.x) / 2.0, 31.0);
            let (title, color, hint) = match f.movie {
                MovieState::Idle => ("REC".to_string(), TEXT, "Record an H.264 movie"),
                MovieState::Starting => ("Starting…".to_string(), ACCENT, "Cancel recording"),
                MovieState::Recording(since) => {
                    (format!("STOP  {}", clock(since.elapsed())), RED, "Stop recording")
                }
                MovieState::Finishing => ("Finishing…".to_string(), MUTED, "Saving the movie"),
            };
            let action = f.movie.action();
            let offset = ui
                .painter()
                .layout_no_wrap(title.clone(), egui::TextStyle::Button.resolve(ui.style()), color)
                .size()
                .x
                * 0.5
                + 6.0;
            let record = ui.add_enabled(
                action.is_some(),
                egui::Button::new(RichText::new(format!("    {title}")).color(color)).min_size(button),
            );
            let pos = record.rect.center() - vec2(offset, 0.0);
            match f.movie {
                MovieState::Recording(_) => {
                    ui.painter()
                        .rect_filled(egui::Rect::from_center_size(pos, vec2(9.0, 9.0)), 1.0, RED);
                }
                MovieState::Idle => {
                    ui.painter().circle_filled(pos, 4.5, RED);
                }
                _ => {
                    ui.painter().circle_stroke(pos, 4.5, (1.5, color));
                }
            }
            if record.on_hover_text(hint).clicked() {
                actions.extend(action);
            }
            if ui
                .add_sized(button, egui::Button::new("STILL"))
                .on_hover_text("Save a still and a rack screenshot to captures")
                .clicked()
            {
                actions.push(UiAction::Snapshot);
            }
        });
        if !f.stats.warnings.is_empty() {
            ui.add_space(6.0);
            ui.colored_label(ACCENT, "Patch warnings");
            for warning in &f.stats.warnings {
                ui.label(warning);
            }
        }
        section(ui, "PROBE");
        if let Some(label) = &self.rack_view.probe_label {
            ui.label(label);
        }
        if f.probing {
            // Leave room for both previews on short screens.
            let room = (ui.clip_rect().bottom() - ui.cursor().top()).clamp(92.0, width);
            let size = rack_view::fit(f.probe.aspect, vec2(width, room));
            ui.vertical_centered(|ui| {
                ui.add(
                    egui::Image::from_texture(SizedTexture::new(f.probe.texture, size))
                        .fit_to_exact_size(size),
                );
            });
        } else if let Some(value) = self.rack_view.probe_value {
            ui.monospace(format!("Control   {value:+.3}"));
            let (r, _) = ui.allocate_exact_size(vec2(width, 10.0), egui::Sense::hover());
            let bar = egui::Rect::from_two_pos(
                egui::pos2(r.center().x, r.top()),
                egui::pos2(r.center().x + value.clamp(-1.0, 1.0) * width * 0.5, r.bottom()),
            );
            ui.painter().rect_filled(r, 2.0, BG);
            ui.painter().rect_filled(
                bar,
                1.0,
                if value < 0.0 {
                    RED
                } else {
                    crate::panel::kind_color(dov_core::PortKind::Control)
                },
            );
            ui.painter().vline(r.center().x, r.y_range(), (1.0, TEXT));
        } else {
            ui.label(RichText::new("Hover a jack").size(13.0).color(MUTED));
            use dov_core::PortKind;
            ui.add_space(3.0);
            egui::Grid::new("signal types")
                .num_columns(2)
                .min_col_width(width * 0.43)
                .spacing(vec2(8.0, 2.0))
                .show(ui, |ui| {
                    for (kind, name) in [
                        (PortKind::Mono, "Mono"),
                        (PortKind::Rgb, "RGB video"),
                        (PortKind::Control, "Control"),
                        (PortKind::Composite, "Composite"),
                    ] {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), egui::Sense::hover());
                            ui.painter().circle(
                                r.center(),
                                5.0,
                                BG,
                                Stroke::new(1.8, crate::panel::kind_color(kind)),
                            );
                            ui.label(RichText::new(name).size(13.0));
                        });
                        if matches!(kind, PortKind::Rgb | PortKind::Composite) {
                            ui.end_row();
                        }
                    }
                });
        }
        divider(ui);
        ui.horizontal(|ui| {
            ui.label(theme::caption("RACK"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!(
                        "{}   ·   {}",
                        plural(rack.modules.len(), "module"),
                        plural(rack.cables.len(), "cable")
                    ))
                    .size(12.0)
                    .color(MUTED),
                );
            });
        });
        ui.add_space(3.0);
        self.rack_view.navigator(ui, rack);
        divider(ui);
        egui::CollapsingHeader::new("Engine")
            .default_open(false)
            .show(ui, |ui| {
                let s = &f.stats;
                ui.label(format!(
                    "{} · f_H {:.4} kHz · f_V {:.4} Hz",
                    s.raster.name(),
                    s.raster.line_rate_hz() / 1000.0,
                    s.raster.field_rate_hz()
                ));
                egui::Grid::new("pacing")
                    .num_columns(2)
                    .striped(true)
                    .show(ui, |ui| {
                        row(ui, "Modules / passes", format!("{} / {}", s.modules, s.passes));
                        row(ui, "Field", s.field.to_string());
                        row(
                            ui,
                            "Rendered / dropped",
                            format!("{} / {}", s.fields_rendered, s.fields_dropped),
                        );
                        row(ui, "Repeated", s.fields_repeated.to_string());
                        row(
                            ui,
                            "Presenting",
                            if s.presenting {
                                "yes (vsync)"
                            } else {
                                "no (field clock)"
                            }
                            .into(),
                        );
                        row(ui, "Field interval", interval(&s.field_interval));
                        row(ui, "Present interval", interval(&s.present_interval));
                        row(ui, "Engine encode", format!("{:.3} ms", s.encode_ms));
                        row(ui, "Acquire wait", interval(&s.acquire_wait));
                        row(ui, "Display (flywheel)", format!("{:.3} Hz", s.display_hz));
                        row(
                            ui,
                            "Occluded / timeouts",
                            format!("{} / {}", s.acquire_occluded, s.acquire_timeout),
                        );
                        row(ui, "UI frame interval", interval(&f.ui_frames));
                    });
                ui.small("Present intervals (dashed: one field period)");
                sparkline(ui, &s.recent_present_ms, 1000.0 / s.raster.field_rate_hz() as f32);
                ui.add(egui::Slider::new(&mut self.load_ms, 0.0..=100.0).text("UI stress ms"));
                ui.small("Slows the UI thread. The output window should stay smooth.");
            });
    }

    fn replace(&mut self, rack: &Rack, action: UiAction, actions: &mut Vec<UiAction>) {
        if rack.modified {
            self.pending = Some(action);
        } else {
            actions.push(action);
        }
    }

    fn confirm_replace(&mut self, ui: &Ui, rack: &Rack, actions: &mut Vec<UiAction>) {
        // When saving first, leave the request pending until the write succeeds.
        if !rack.modified {
            actions.extend(self.pending.take());
            return;
        }
        let modal = dialog("unsaved").show(ui.ctx(), |ui| {
            ui.set_width(390.0);
            ui.heading("Save changes first?");
            ui.add_space(4.0);
            ui.label(format!("You have unsaved changes in “{}”.", patch_name(rack)));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button("Keep editing").clicked() {
                    ui.close();
                }
                if ui.button(RichText::new("Discard changes").color(RED)).clicked() {
                    actions.extend(self.pending.take());
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::primary(ui, "Save").clicked() {
                        actions.push(UiAction::Save);
                    }
                });
            });
        });
        if modal.should_close() {
            self.pending = None;
        }
    }

    fn save_as_window(&mut self, ui: &Ui, actions: &mut Vec<UiAction>) {
        let Some(name) = &mut self.save_as else { return };
        let mut save = None;
        let modal = dialog("save patch").show(ui.ctx(), |ui| {
            ui.set_width(390.0);
            ui.heading("Save patch as");
            ui.add_space(8.0);
            let field = ui.add(
                egui::TextEdit::singleline(name)
                    .desired_width(f32::INFINITY)
                    .hint_text("Patch name")
                    .margin(egui::Margin::same(8)),
            );
            if !field.has_focus() && !field.lost_focus() && ui.memory(|m| m.focused().is_none()) {
                field.request_focus();
                if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), field.id) {
                    state
                        .cursor
                        .set_char_range(Some(egui::text::CCursorRange::select_all_str(name)));
                    state.store(ui.ctx(), field.id);
                }
            }
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let path = save_path(name);
            let exists = path.as_ref().is_some_and(|p| p.exists());
            match &path {
                None => {
                    ui.colored_label(ACCENT, "Enter a file name without slashes.");
                }
                Some(path) if exists => {
                    ui.colored_label(ACCENT, format!("Already exists · {}", path.display()));
                }
                Some(path) => {
                    ui.weak(path.display().to_string());
                }
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    ui.close();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let text = if exists { "Replace file" } else { "Save" };
                    let clicked = ui
                        .add_enabled_ui(path.is_some(), |ui| theme::primary(ui, text))
                        .inner
                        .clicked();
                    // Enter never silently overwrites another patch.
                    if clicked || (enter && !exists) {
                        save = path;
                    }
                });
            });
        });
        if modal.should_close() {
            self.save_as = None;
            self.pending = None;
        } else if let Some(path) = save {
            actions.push(UiAction::SaveAs(path));
            self.save_as = None;
        }
    }

    fn help_window(&mut self, ui: &Ui) {
        let modal = dialog("shortcuts").show(ui.ctx(), |ui| {
            ui.set_width(430.0);
            ui.horizontal(|ui| {
                ui.heading("Rack shortcuts");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Close").clicked() {
                        ui.close();
                    }
                });
            });
            ui.add_space(6.0);
            let cmd = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };
            egui::ScrollArea::vertical()
                .max_height(ui.ctx().content_rect().height() - 130.0)
                .show(ui, |ui| {
                    for (key, label) in [
                        ("Tab  /  Cmd + K", "Search modules"),
                        ("Drag from library", "Place a new module"),
                        ("Drag title", "Move a module"),
                        ("Double-click rail", "Add at pointer"),
                        ("Double-click title", "Focus module"),
                        ("F", "Fit patch to window"),
                        ("M", "Toggle monitor sidebar"),
                        ("C", "Dim cables"),
                        ("Cmd + scroll", "Zoom around pointer"),
                        ("Shift + drag", "Fine adjustment"),
                        ("Double-click knob", "Reset value"),
                        ("Right-click knob", "Type a value"),
                        ("Esc", "Cancel cable or module move"),
                        ("Cmd + D", "Duplicate hovered module"),
                        ("Delete", "Remove hovered module"),
                        ("Cmd + Z", "Undo"),
                        ("Cmd + Shift + Z", "Redo"),
                        ("Cmd + S", "Save"),
                        ("Cmd + Shift + S", "Save as"),
                        ("Cmd + R", "Start or stop recording"),
                        ("F1", "Show shortcuts"),
                    ] {
                        ui.horizontal(|ui| {
                            ui.label(label);
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(RichText::new(key.replace("Cmd", cmd)).monospace().color(ACCENT));
                            });
                        });
                    }
                });
        });
        if modal.should_close() {
            self.help = false;
        }
    }
}

fn save_path(name: &str) -> Option<PathBuf> {
    let name = name.trim();
    let stem = name.strip_suffix(".dov").unwrap_or(name).trim();
    if matches!(stem, "" | "." | "..") || stem.contains(['/', '\\', '\0']) {
        return None;
    }
    Some(patch_dir().join(format!("{stem}.{PATCH_EXT}")))
}

fn dialog(name: &'static str) -> egui::Modal {
    egui::Modal::new(egui::Id::unique(name)).frame(
        egui::Frame::NONE
            .fill(SURFACE)
            .inner_margin(20)
            .stroke((1.0, LINE))
            .corner_radius(8),
    )
}

fn command(ui: &Ui, name: &'static str, key: Key, shift: bool) -> egui::Button<'static> {
    let mods = if shift {
        Modifiers::COMMAND | Modifiers::SHIFT
    } else {
        Modifiers::COMMAND
    };
    egui::Button::new(name).shortcut_text(ui.ctx().format_shortcut(&KeyboardShortcut::new(mods, key)))
}

fn bar(color: Color32, y: i8) -> egui::Frame {
    egui::Frame::NONE
        .fill(color)
        .inner_margin(egui::Margin::symmetric(14, y))
}

/// A punched-out eye and a broken V, like a tiny maker's stamp.
fn brand(ui: &mut Ui, full: bool) {
    let (r, response) = ui.allocate_exact_size(vec2(40.0, 23.0), egui::Sense::hover());
    response.on_hover_text("Destruct-O-Vision");
    let p = ui.painter();
    let c = r.center();
    for side in [-1.0, 1.0] {
        let path = (0..=16)
            .map(|k| {
                let t = k as f32 / 16.0;
                c + vec2(t * 36.0 - 18.0, side * (t * std::f32::consts::PI).sin() * 9.0)
            })
            .collect();
        p.add(egui::Shape::line(path, Stroke::new(2.0, ACCENT)));
    }
    p.circle_filled(c, 6.0, ACCENT);
    p.line_segment([c + vec2(-5.0, -5.0), c + vec2(0.0, 4.0)], (2.5, BG));
    p.line_segment([c + vec2(0.0, 4.0), c + vec2(7.0, -8.0)], (2.5, BG));
    if full {
        ui.label(
            RichText::new("D/O/V")
                .monospace()
                .size(16.0)
                .extra_letter_spacing(1.8)
                .color(TEXT),
        )
        .on_hover_text("Destruct-O-Vision");
    }
}

fn section(ui: &mut Ui, title: &str) {
    divider(ui);
    ui.label(theme::caption(title));
    ui.add_space(3.0);
}

fn divider(ui: &mut Ui) {
    ui.add_space(8.0);
    ui.separator();
    ui.add_space(6.0);
}

fn led(ui: &mut Ui, color: Color32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(10.0, 12.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 4.0, color);
    response
}

pub fn patch_name(rack: &Rack) -> String {
    rack.path.as_ref().and_then(|p| p.file_stem()).map_or_else(
        || rack.demo_name.unwrap_or("Untitled").into(),
        |s| s.to_string_lossy().into_owned(),
    )
}

fn list_patches() -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(patch_dir())
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == PATCH_EXT))
        .collect();
    paths.sort();
    paths
}

fn plural(n: usize, word: &str) -> String {
    if n == 1 {
        format!("1 {word}")
    } else {
        format!("{n} {word}s")
    }
}
/// Four lights for the beats of the bar: the one on is lit, the first of
/// the bar in a color of its own.
fn beat_lights(ui: &mut Ui, beats: f64) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(52.0, 12.0), egui::Sense::hover());
    let on = beats.rem_euclid(4.0).floor() as usize;
    // Bright at the start of the beat, fading through it.
    let fade = 1.0 - beats.rem_euclid(1.0) as f32 * 0.6;
    // Laid out left to right, though the bar around them runs right to left.
    for k in 0..4 {
        let center = egui::pos2(rect.left() + 6.0 + k as f32 * 13.0, rect.center().y);
        let lit = if k == 0 { ACCENT } else { GREEN };
        let color = if k == on {
            lit.gamma_multiply(fade)
        } else {
            Color32::from_gray(60)
        };
        let ray = vec2(2.4, -[7.0, 4.0, 5.5, 4.0][k]);
        ui.painter()
            .line_segment([center - ray, center + ray], Stroke::new(5.0, color));
    }
}

/// Minutes and seconds.
fn clock(d: std::time::Duration) -> String {
    let s = d.as_secs();
    format!("{}:{:02}", s / 60, s % 60)
}

fn row(ui: &mut Ui, label: &str, value: String) {
    ui.label(label);
    ui.monospace(value);
    ui.end_row();
}

fn interval(s: &IntervalSummary) -> String {
    format!(
        "{:.2} ±{:.2} [{:.1}–{:.1}]",
        s.mean_ms, s.jitter_ms, s.min_ms, s.max_ms
    )
}

fn sparkline(ui: &mut Ui, samples_ms: &[f32], expected_ms: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 48.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
    let top = samples_ms.iter().copied().fold(expected_ms * 2.0, f32::max);
    let y = |ms: f32| rect.bottom() - (ms / top) * rect.height();
    painter.add(egui::Shape::dashed_line(
        &[
            egui::pos2(rect.left(), y(expected_ms)),
            egui::pos2(rect.right(), y(expected_ms)),
        ],
        Stroke::new(1.0, Color32::GRAY),
        4.0,
        4.0,
    ));
    if samples_ms.len() < 2 {
        return;
    }
    let step = rect.width() / (samples_ms.len() - 1) as f32;
    let points = samples_ms
        .iter()
        .enumerate()
        .map(|(i, &ms)| egui::pos2(rect.left() + i as f32 * step, y(ms)))
        .collect();
    painter.add(egui::Shape::line(
        points,
        Stroke::new(1.5, Color32::from_rgb(255, 120, 60)),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorder_controls_follow_the_writer_lifecycle() {
        assert!(matches!(MovieState::Idle.action(), Some(UiAction::StartMovie(_))));
        assert!(matches!(MovieState::Starting.action(), Some(UiAction::StopMovie)));
        assert!(matches!(
            MovieState::Recording(std::time::Instant::now()).action(),
            Some(UiAction::StopMovie)
        ));
        assert!(MovieState::Finishing.action().is_none());
    }

    #[test]
    fn the_record_shortcut_and_clock_read_right() {
        let ctx = egui::Context::default();
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .drop_without_applying_deltas();
        let shortcut = ctx.format_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::R));
        let font = egui::FontId::proportional(14.0);
        for c in shortcut.chars() {
            assert!(
                ctx.fonts_mut(|f| f.has_glyph(&font, c)),
                "{c} in {shortcut} has no glyph"
            );
        }
        assert_eq!(clock(std::time::Duration::from_secs(75)), "1:15");
    }

    #[test]
    fn save_as_keeps_names_in_the_patch_folder_and_preserves_dots() {
        for name in ["", ".", " .. ", ".dov", "/tmp/foo", "sub/patch", "..\\escape"] {
            assert!(save_path(name).is_none());
        }
        assert_eq!(
            save_path("  Patch 1.2  "),
            Some(patch_dir().join("Patch 1.2.dov"))
        );
        assert_eq!(save_path("Patch.dov"), Some(patch_dir().join("Patch.dov")));
    }

    #[test]
    fn replacing_a_modified_patch_waits_for_save_or_explicit_discard() {
        let mut app = AppUi::default();
        let mut actions = vec![];
        let mut rack = Rack::default();
        rack.modified = true;
        app.replace(&rack, UiAction::LoadDemo, &mut actions);
        let ctx = egui::Context::default();
        let mut frame = |rack: &Rack, actions: &mut Vec<UiAction>| {
            ctx.run_ui(egui::RawInput::default(), |ui| {
                app.confirm_replace(ui, rack, actions);
            })
            .drop_without_applying_deltas();
        };
        frame(&rack, &mut actions);
        assert!(actions.is_empty());
        rack.modified = false;
        frame(&rack, &mut actions);
        assert!(matches!(actions.as_slice(), [UiAction::LoadDemo]));
        assert!(app.pending.is_none());
    }

    fn test_frame() -> FrameData<'static> {
        FrameData {
            stats: EngineStats::default(),
            output_preview: egui::TextureId::Managed(0),
            probe: ProbeView {
                texture: egui::TextureId::Managed(0),
                aspect: 4.0 / 3.0,
                screens: Default::default(),
                controls: Default::default(),
                notes: Default::default(),
                timelines: Default::default(),
            },
            probing: false,
            monitors: &[],
            output_shown: false,
            ui_frames: IntervalSummary::default(),
            status: None,
            modules: ModulesView {
                dir: Path::new("modules"),
                count: 0,
                errors: &[],
            },
            movie: MovieState::Idle,
        }
    }

    #[test]
    fn library_drag_adds_once_on_the_rail_and_cancels_on_the_sidebar() {
        use egui::{Event, PointerButton, pos2};
        let _guard = crate::test_lock();
        for accepted in [true, false] {
            let ctx = egui::Context::default();
            theme::install(&ctx);
            let mut app = AppUi::default();
            let mut rack = crate::demo::empty();
            let original = rack.to_patch();
            app.library.open(None);
            let frame = test_frame();
            let mut draw = |events| {
                ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 800.0))),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        app.show(ui, &mut rack, &frame, &mut vec![]);
                    },
                )
                .drop_without_applying_deltas();
            };
            for _ in 0..3 {
                draw(vec![]);
            }
            let id = egui::Id::unique(("library module", "dov.ramps"));
            let start = ctx.read_response(id).unwrap().rect.center();
            let button = |pos, pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            let end = pos2(if accepted { 170.0 } else { 1150.0 }, 365.0);
            draw(vec![Event::PointerMoved(start)]);
            draw(vec![button(start, true)]);
            draw(vec![Event::PointerMoved(start.lerp(end, 0.25))]);
            draw(vec![Event::PointerMoved(end)]);
            draw(vec![button(end, false)]);
            draw(vec![]);
            assert!(!app.library.is_open() && !app.rack_view.dragging());
            if accepted {
                assert_eq!(rack.modules.len(), 2);
                assert_eq!(rack.modules[1].ty.desc.id, "dov.ramps");
                assert!(rack.modules[1].pos.1 < 0);
                assert!(rack.undo());
            }
            assert_eq!(rack.to_patch(), original);
            assert!(!rack.can_undo());
        }
    }

    #[test]
    fn library_shortcut_and_typing_work_in_the_full_rack() {
        let _guard = crate::test_lock();
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let mut app = AppUi::default();
        let mut rack = crate::demo::empty();
        let frame = test_frame();
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        for events in [
            vec![],
            vec![key(Key::Tab)],
            vec![],
            vec![key(Key::C), egui::Event::Text("vco".into())],
            vec![key(Key::Enter)],
            vec![],
        ] {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(720.0, 480.0))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    app.show(ui, &mut rack, &frame, &mut vec![]);
                },
            )
            .drop_without_applying_deltas();
        }
        assert_eq!(rack.modules.len(), 2);
        assert_eq!(rack.modules.last().unwrap().ty.desc.id, "dov.vco");
        assert!(!app.library.is_open() && !app.rack_view.dim_cables);
    }
}
