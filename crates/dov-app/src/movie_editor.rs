//! The movie editor: a window for one Movie module, opened by clicking its
//! picture. Its timeline zooms in to single frames, to set In and Out
//! exactly and to cut the movie into splices, as on a Morphagene.

use std::path::Path;

use dov_core::{ModuleId, ParamBank, Patch};
use dov_modules::{Timeline, loop_frames, splice_starts};
use egui::{
    Align2, Button, Color32, CursorIcon, FontId, Id, Key, Modifiers, Painter, Pos2, Rect, RichText, Sense,
    Shape, Stroke, Ui, pos2, vec2,
};

use crate::rack::Rack;
use crate::rack_view::{ProbeView, fit};
use crate::theme::{ACCENT, BG, MUTED, RAISED, RED as PLAYHEAD, SURFACE, TEXT, primary};

/// The timeline's parts, top to bottom: splice numbers, the track, the ruler.
const LANE_H: f32 = 21.0;
const TRACK_H: f32 = 38.0;
const RULER_H: f32 = 22.0;
/// How near the pointer has to be to pick up a mark, in points.
const GRAB: f32 = 6.0;
/// The fewest frames the timeline zooms in to.
const MIN_SPAN: f64 = 12.0;
/// Ruler labels at least this far apart, in points.
const LABEL_GAP: f64 = 76.0;

pub struct MovieEditor {
    pub id: ModuleId,
    /// Where it first opens.
    at: Pos2,
    /// Keep a held frame and zoom local to the movie being edited.
    path: String,
    /// The frames the timeline shows: the first, and how many. None shows
    /// the whole movie.
    view: Option<(f64, f64)>,
    /// The frame the playhead is held on, while it's held.
    held: Option<u32>,
    drag: Option<Drag>,
    /// A splice picked here that the movie hasn't got to yet.
    picked: Option<usize>,
    /// The pointer was over the window last frame, so keys go to it.
    hovered: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Grab {
    In,
    Out,
    /// The start of splice `k` (never the first).
    Splice(usize),
    Playhead,
}

struct Drag {
    grab: Grab,
    /// Where it's got to, in frames.
    at: f64,
    /// The pointer's x as of the last frame.
    x: f32,
    /// An undo step was taken for it.
    undone: bool,
}

/// Keys pressed for the editor this frame.
#[derive(Default)]
struct Keys {
    hold: bool,
    step: i64,
    set_in: bool,
    set_out: bool,
    splice: bool,
}

impl Keys {
    fn read(i: &mut egui::InputState) -> Self {
        let mut keys = Self {
            hold: i.consume_key(Modifiers::NONE, Key::Space),
            set_in: i.consume_key(Modifiers::NONE, Key::I),
            set_out: i.consume_key(Modifiers::NONE, Key::O),
            splice: i.consume_key(Modifiers::NONE, Key::S),
            ..Self::default()
        };
        for (key, dir) in [(Key::ArrowLeft, -1), (Key::ArrowRight, 1)] {
            // Shift first: a plain key also matches with shift held.
            if i.consume_key(Modifiers::SHIFT, key) {
                keys.step += 10 * dir;
            } else if i.consume_key(Modifiers::NONE, key) {
                keys.step += dir;
            }
        }
        keys
    }
}

/// The movie module the editor works on, as of this frame.
struct Reel<'a> {
    params: &'a ParamBank,
    tl: Timeline,
    /// The first frame of each splice.
    starts: Vec<u32>,
    /// The splice playing, or just picked.
    splice: usize,
    in_slot: usize,
    out_slot: usize,
    organize_slot: usize,
}

impl Reel<'_> {
    fn splice_of(&self, frame: u32) -> usize {
        self.starts.partition_point(|&s| s <= frame).saturating_sub(1)
    }

    /// Splice `k`'s frames: its first, and the one after its last.
    fn bounds(&self, k: usize) -> (u32, u32) {
        let end = self.starts.get(k + 1).copied().unwrap_or(self.tl.frames);
        (self.starts[k], end)
    }

    /// In and Out as set, on splice `k`: the loop's first frame, and the
    /// frame after its last.
    fn in_out(&self, k: usize) -> (u32, u32) {
        let (first, last) = loop_frames(
            self.params.get(self.in_slot),
            self.params.get(self.out_slot),
            self.bounds(k),
        );
        (first, last + 1)
    }

    fn percent_of(&self, k: usize, frame: u32) -> f32 {
        let (start, end) = self.bounds(k);
        (f64::from(frame - start) / f64::from(end - start) * 100.0) as f32
    }

    /// Starts the loop on `frame`, moving Out to the end of the splice if
    /// it would come first.
    fn set_in(&self, k: usize, frame: u32) {
        let (start, end) = self.bounds(k);
        let frame = frame.clamp(start, end - 1);
        if frame >= self.in_out(k).1 {
            self.params.set(self.out_slot, 100.0);
        }
        self.params.set(self.in_slot, self.percent_of(k, frame));
    }

    /// Ends the loop just before `end`, moving In to the start of the
    /// splice if it would come after.
    fn set_out(&self, k: usize, end: u32) {
        let (start, stop) = self.bounds(k);
        let end = end.clamp(start + 1, stop);
        if end <= self.in_out(k).0 {
            self.params.set(self.in_slot, 0.0);
        }
        self.params.set(self.out_slot, self.percent_of(k, end));
    }

    /// Turns Organize to splice `k` of `count`.
    fn select(&self, k: usize, count: usize) {
        let organize = if count <= 1 {
            0.0
        } else {
            (k as f32 + 0.5) / count as f32
        };
        self.params.set(self.organize_slot, organize);
    }

    /// Cuts the movie at `starts` (the first is frame 0).
    fn set_starts(&self, starts: &[u32]) {
        let fps = self.tl.fps;
        self.params
            .set_marks(starts[1..].iter().map(|&f| f64::from(f) / fps).collect());
    }

    /// The frame on screen: the one held, or the one playing.
    fn playhead(&self) -> u32 {
        self.params
            .cue()
            .map_or(self.tl.frame, |f| (f.max(0.0) as u32).min(self.tl.frames - 1))
    }
}

/// Frames to points along the timeline, for the part of the movie in view.
struct Scale {
    rect: Rect,
    from: f64,
    span: f64,
}

impl Scale {
    fn x(&self, frame: f64) -> f32 {
        self.rect.left() + ((frame - self.from) / self.span) as f32 * self.rect.width()
    }

    fn frame(&self, x: f32) -> f64 {
        self.from + f64::from((x - self.rect.left()) / self.rect.width()) * self.span
    }

    fn frames_per_point(&self) -> f64 {
        self.span / f64::from(self.rect.width())
    }

    /// In and Out take priority over a splice at the same position. The
    /// lane above the track still lets you grab that splice independently.
    fn mark_at(&self, reel: &Reel, p: Pos2) -> Option<(Grab, u32)> {
        let y = p.y - self.rect.top();
        if y > LANE_H + TRACK_H {
            return None;
        }
        let (first, end) = reel.in_out(reel.splice);
        let trim = [(Grab::In, first), (Grab::Out, end)];
        let splices = reel
            .starts
            .iter()
            .enumerate()
            .skip(1)
            .map(|(k, &f)| (Grab::Splice(k), f));
        let distance = |f| (self.x(f64::from(f)) - p.x).abs();
        trim.into_iter()
            .filter(|_| y >= LANE_H)
            .chain(splices)
            .filter(|&(_, f)| distance(f) <= GRAB)
            .min_by(|&(_, a), &(_, b)| distance(a).total_cmp(&distance(b)))
    }
}

/// Takes one undo step for edits made this frame.
fn checkpoint(rack: &Rack, before: &mut Option<Patch>) {
    if before.is_none() {
        *before = Some(rack.to_patch());
    }
}

/// Show the trim marks with room to grab and move either one.
fn loop_view((first, end): (u32, u32), frames: u32) -> Option<(f64, f64)> {
    let length = f64::from(end - first);
    let padding = (length * 0.25).min((f64::from(frames) - length) * 0.5);
    let span = (length + padding).max(MIN_SPAN);
    let room = f64::from(frames) - span;
    if room <= 0.0 {
        return None;
    }
    let from = (f64::from(first) + f64::from(end) - span) * 0.5;
    Some((from.clamp(0.0, room), span))
}

/// Align time and splice counters on the right, wrapping on narrow screens.
fn readout(ui: &mut Ui, text: String, color: Color32) {
    let galley = ui.painter().layout_no_wrap(text, FontId::monospace(13.0), color);
    let space = ui.available_size_before_wrap().x - galley.size().x;
    ui.add_space((space - 1.0).max(0.0));
    ui.label(galley);
}

/// One undo step per drag or committed text edit.
fn frame_input(
    ui: &mut Ui,
    label: &str,
    mut frame: u32,
    range: std::ops::RangeInclusive<u32>,
    rack: &Rack,
    before: &mut Option<Patch>,
) -> Option<u32> {
    let edit = ui
        .add(
            egui::DragValue::new(&mut frame)
                .range(range)
                .min_size(vec2(62.0, 26.0))
                .update_while_editing(false)
                .clip_text(true),
        )
        .accessible_name(label)
        .on_hover_text("Drag or type a frame number");
    if edit.drag_started() || (edit.changed() && !edit.dragged()) {
        checkpoint(rack, before);
    }
    edit.changed().then_some(frame)
}

impl MovieEditor {
    /// An editor for module `id`, opening at `at`.
    pub fn new(id: ModuleId, at: Pos2) -> Self {
        Self {
            id,
            at,
            path: String::new(),
            view: None,
            held: None,
            drag: None,
            picked: None,
            hovered: false,
        }
    }

    /// Lets go of the playhead, for when the editor closes.
    pub fn close(&self, rack: &Rack) {
        if let Some(m) = rack.module(self.id) {
            m.params.set_cue(None);
        }
    }

    /// Draws the window. False once it's closed or its module is gone.
    /// `choose_movie` is set to ask for a movie file.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        rack: &mut Rack,
        probe: &ProbeView,
        choose_movie: &mut Option<ModuleId>,
    ) -> bool {
        let Some(m) = rack.module(self.id) else {
            return false;
        };
        let (params, ty) = (m.params.clone(), m.ty);
        let desc = &ty.desc;
        let slot = |id| desc.param_index(id);
        let (Some(in_slot), Some(out_slot), Some(organize_slot)) =
            (slot("in_point"), slot("out_point"), slot("organize"))
        else {
            return false;
        };
        let path = params.text();
        if path != self.path {
            *self = Self::new(self.id, self.at);
            self.path = path;
        }
        let name = Path::new(&self.path).file_name().map_or_else(
            || "Movie editor".into(),
            |n| format!("Movie · {}", n.to_string_lossy()),
        );
        if self.drag.is_none() {
            // Undo makes new params; hold on to those too.
            params.set_cue(self.held.map(|f| f as f32));
        }

        let mut open = true;
        let mut before = None;
        let bounds = ctx.content_rect().size();
        // Reserve room for the timeline and transport before sizing the
        // picture. At narrower widths, the readouts can wrap to a new row.
        let width = (bounds.x - 48.0).clamp(280.0, 500.0);
        let available = bounds.y - if width < 500.0 { 440.0 } else { 310.0 };
        let height = available.clamp(88.0, 360.0).min(width * 0.75);
        let shown = egui::Window::new(name)
            .id(Id::unique(("movie editor", self.id)))
            .default_pos(self.at)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .vscroll(available < height)
            .show(ctx, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                ui.spacing_mut().interact_size.y = 26.0;
                if let Some(&tl) = probe.timelines.get(&self.id) {
                    let starts = splice_starts(&params.marks(), tl.fps, tl.frames);
                    if self.picked == Some(tl.splice) {
                        self.picked = None;
                    }
                    let reel = Reel {
                        params: &params,
                        tl,
                        splice: self.picked.unwrap_or(tl.splice).min(starts.len() - 1),
                        starts,
                        in_slot,
                        out_slot,
                        organize_slot,
                    };
                    let screen = probe.screens.get(&self.id).copied();
                    self.contents(ui, &reel, screen, height, rack, &mut before);
                } else {
                    ui.vertical_centered(|ui| {
                        ui.add_space(24.0);
                        if self.path.is_empty() {
                            ui.strong("Choose a movie to start editing");
                            ui.weak("You can also drop a movie onto this module in the rack.");
                        } else {
                            ui.strong("Opening movie…");
                            ui.weak("If playback doesn't start, check patch warnings.");
                        }
                        ui.add_space(6.0);
                        if primary(ui, "Choose movie…").clicked() {
                            *choose_movie = Some(self.id);
                        }
                        ui.add_space(24.0);
                    });
                }
            });
        self.hovered = shown.is_some_and(|r| r.response.contains_pointer());
        if let Some(patch) = before {
            rack.push_undo(patch);
        }
        if !open {
            self.close(rack);
        }
        open
    }

    fn contents(
        &mut self,
        ui: &mut Ui,
        reel: &Reel,
        screen: Option<egui::TextureId>,
        height: f32,
        rack: &Rack,
        before: &mut Option<Patch>,
    ) {
        let keys = if self.hovered
            && !ui.ctx().egui_wants_keyboard_input()
            && !egui::Popup::is_any_open(ui.ctx())
            && ui.memory(|m| m.allows_interaction(ui.layer_id()))
        {
            ui.input_mut(Keys::read)
        } else {
            Keys::default()
        };
        let (tl, count) = (reel.tl, reel.starts.len());

        // Module screens are already letterboxed to 4:3.
        let size = vec2(ui.available_width(), height);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 2.0, Color32::BLACK);
        if let Some(texture) = screen {
            let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
            let picture = Rect::from_center_size(rect.center(), fit(4.0 / 3.0, rect.size()));
            painter.image(texture, picture, uv, Color32::WHITE);
        }
        if self.held.is_some() {
            let tag = Rect::from_min_size(rect.right_top() + vec2(-62.0, 8.0), vec2(54.0, 18.0));
            painter.rect_filled(tag, 3.0, Color32::from_black_alpha(170));
            painter.text(
                tag.center(),
                Align2::CENTER_CENTER,
                "HELD",
                FontId::monospace(12.0),
                ACCENT,
            );
        }
        if response.clicked() || keys.hold {
            self.toggle_hold(reel);
        }
        response
            .accessible_name("Hold or resume movie")
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("Click or press Space to hold or resume playback");

        self.timeline(ui, reel, rack, before);

        let playhead = reel.playhead();
        let k = reel.splice;
        let mut step = keys.step;
        ui.horizontal_wrapped(|ui| {
            let stride = if ui.input(|i| i.modifiers.shift) { 10 } else { 1 };
            if icon_button(ui, Icon::PreviousSplice, "Previous splice", count > 1).clicked() {
                self.go_to_splice(reel, (k + count - 1) % count, rack, before);
            }
            if icon_button(ui, Icon::Back, "Previous frame (Left arrow, Shift for 10)", true).clicked() {
                step -= stride;
            }
            let hold = if self.held.is_some() {
                Button::new(RichText::new("Play").color(BG)).fill(ACCENT)
            } else {
                Button::new("Hold")
            };
            if ui
                .add(hold.min_size(vec2(60.0, 26.0)))
                .on_hover_text("Hold or resume playback (Space)")
                .clicked()
            {
                self.toggle_hold(reel);
            }
            if icon_button(ui, Icon::On, "Next frame (Right arrow, Shift for 10)", true).clicked() {
                step += stride;
            }
            if icon_button(ui, Icon::NextSplice, "Next splice", count > 1).clicked() {
                self.go_to_splice(reel, (k + 1) % count, rack, before);
            }
            let time = clock(f64::from(playhead) / tl.fps);
            readout(ui, format!("{time}  ·  Frame {playhead}"), TEXT);
        });
        if step != 0 {
            self.step(reel, step, rack, before);
        }

        ui.separator();
        ui.horizontal_wrapped(|ui| {
            let (first, end) = reel.in_out(k);
            let (start, stop) = reel.bounds(k);
            if ui
                .button("Set In")
                .on_hover_text("Start the loop here (I)")
                .clicked()
                || keys.set_in
            {
                self.set_in_or_out(reel, playhead, true, rack, before);
            }
            if let Some(frame) = frame_input(ui, "In frame", first, start..=end - 1, rack, before) {
                reel.set_in(k, frame);
                self.reveal(frame);
            }
            if ui
                .button("Set Out")
                .on_hover_text("End the loop here (O)")
                .clicked()
                || keys.set_out
            {
                self.set_in_or_out(reel, playhead, false, rack, before);
            }
            if let Some(frame) = frame_input(ui, "Out frame", end - 1, first..=stop - 1, rack, before) {
                reel.set_out(k, frame + 1);
                self.reveal(frame);
            }
            if ui
                .add_enabled((first, end) != (start, stop), Button::new("Reset trim"))
                .on_hover_text("Restore the full length of each splice")
                .clicked()
            {
                checkpoint(rack, before);
                reel.params.set(reel.in_slot, 0.0);
                reel.params.set(reel.out_slot, 100.0);
            }
            let duration = clock(f64::from(end - first) / tl.fps);
            readout(ui, format!("Loop {duration}"), ACCENT);
        });

        ui.horizontal_wrapped(|ui| {
            let cut = playhead > 0 && !reel.starts.contains(&playhead);
            if ui
                .add_enabled(cut, Button::new("Splice here"))
                .on_hover_text("Cut the movie at this frame (S)")
                .clicked()
                || (keys.splice && cut)
            {
                self.cut(reel, playhead, rack, before);
            }
            if ui
                .add_enabled(count > 1, Button::new("Join"))
                .on_hover_text(if k + 1 < count {
                    "Join this splice to the next one"
                } else {
                    "Join this splice to the previous one"
                })
                .clicked()
            {
                self.join(reel, rack, before);
            }
            if ui
                .add_enabled(count > 1, Button::new("Clear splices"))
                .on_hover_text("Remove all splice points")
                .clicked()
            {
                checkpoint(rack, before);
                reel.set_starts(&[0]);
                reel.select(0, 1);
                self.picked = Some(0);
            }
            if self.view.is_some() {
                if ui
                    .button("Show all")
                    .on_hover_text("Show the whole movie")
                    .clicked()
                {
                    self.view = None;
                }
            } else {
                let zoom = loop_view(reel.in_out(k), tl.frames);
                if ui
                    .add_enabled(zoom.is_some(), Button::new("Zoom to loop"))
                    .on_hover_text("Frame both trim marks in the timeline")
                    .clicked()
                {
                    self.view = zoom;
                }
            }
            readout(ui, format!("Splice {} / {count}", k + 1), MUTED);
        });
        ui.weak("Drag to scrub or trim  ·  Shift for fine edits  ·  Scroll to zoom");
    }

    /// The timeline: splices, the loop, the marks, the playhead, a ruler.
    fn timeline(&mut self, ui: &mut Ui, reel: &Reel, rack: &Rack, before: &mut Option<Patch>) {
        let (_, rect) = ui.allocate_space(vec2(ui.available_width(), LANE_H + TRACK_H + RULER_H));
        let response = ui
            .interact(rect, timeline_id(self.id), Sense::click_and_drag())
            .accessible_name("Movie timeline");
        let frames = f64::from(reel.tl.frames);

        // Scroll to zoom about the pointer; sideways scrolling pans.
        let (mut from, mut span) = self.view.unwrap_or((0.0, frames));
        span = span.min(frames);
        if response.hovered() {
            let (scroll, zoom, pointer) =
                ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta(), i.pointer.hover_pos()));
            let factor = (-f64::from(scroll.y) * 0.005).exp() / f64::from(zoom);
            if factor != 1.0 {
                let scale = Scale { rect, from, span };
                let anchor = pointer.map_or(from + span / 2.0, |p| scale.frame(p.x));
                let zoomed = (span * factor).clamp(MIN_SPAN.min(frames), frames);
                from = anchor - (anchor - from) * zoomed / span;
                span = zoomed;
            }
            from -= f64::from(scroll.x) * span / f64::from(rect.width());
        }
        from = from.clamp(0.0, frames - span);
        self.view = (span < frames).then_some((from, span));
        let scale = Scale { rect, from, span };

        let (pressed, down, pointer, shift) = ui.input(|i| {
            let p = &i.pointer;
            (
                p.primary_pressed(),
                p.primary_down(),
                p.interact_pos(),
                i.modifiers.shift,
            )
        });
        if response.hovered()
            && let Some(p) = pointer
        {
            let mark = scale.mark_at(reel, p);
            let cursor = if mark.is_some() {
                CursorIcon::ResizeHorizontal
            } else if p.y < rect.top() + LANE_H {
                CursorIcon::PointingHand
            } else {
                CursorIcon::Crosshair
            };
            ui.ctx().set_cursor_icon(cursor);
            if pressed {
                self.drag = self.grab(reel, &scale, p, mark, rack, before);
            }
        }
        if self.drag.is_some() {
            match pointer.filter(|_| down && ui.memory(|m| m.allows_interaction(ui.layer_id()))) {
                Some(p) => self.drag_to(reel, &scale, p.x, shift, rack, before),
                None => {
                    self.drag = None;
                    if let Some(f) = self.held.as_mut() {
                        *f = reel.playhead();
                    }
                    reel.params.set_cue(self.held.map(|f| f as f32));
                }
            }
        }
        self.draw_timeline(ui, reel, &scale, response.hover_pos());
    }

    /// What a press at `p` picks up: a mark near it, or the playhead. A
    /// press on a splice's number picks that splice instead.
    fn grab(
        &mut self,
        reel: &Reel,
        scale: &Scale,
        p: Pos2,
        mark: Option<(Grab, u32)>,
        rack: &Rack,
        before: &mut Option<Patch>,
    ) -> Option<Drag> {
        let (grab, at) = match mark {
            Some((grab, frame)) => (grab, f64::from(frame)),
            None if p.y < scale.rect.top() + LANE_H => {
                let frame = scale.frame(p.x).clamp(0.0, f64::from(reel.tl.frames - 1));
                self.go_to_splice(reel, reel.splice_of(frame as u32), rack, before);
                return None;
            }
            None => (Grab::Playhead, scale.frame(p.x)),
        };
        let mut drag = Drag {
            grab,
            at,
            x: p.x,
            undone: false,
        };
        // A press on the track shows that frame right away.
        if grab == Grab::Playhead {
            self.apply(reel, &mut drag, rack, before);
        }
        Some(drag)
    }

    fn drag_to(
        &mut self,
        reel: &Reel,
        scale: &Scale,
        x: f32,
        fine: bool,
        rack: &Rack,
        before: &mut Option<Patch>,
    ) {
        let Some(mut drag) = self.drag.take() else { return };
        let moved = f64::from(x - drag.x) * scale.frames_per_point();
        drag.x = x;
        drag.at = match drag.grab {
            Grab::Playhead if !fine => scale.frame(x),
            _ => drag.at + moved * if fine { 0.1 } else { 1.0 },
        };
        self.apply(reel, &mut drag, rack, before);
        self.drag = Some(drag);
    }

    /// Puts what's being dragged where the drag has got to, and shows the
    /// frame it's on.
    fn apply(&mut self, reel: &Reel, drag: &mut Drag, rack: &Rack, before: &mut Option<Patch>) {
        let frames = reel.tl.frames;
        let k = reel.splice;
        let (first, end) = reel.in_out(k);
        let mut edit = |rack: &Rack, before: &mut Option<Patch>| {
            if !drag.undone {
                checkpoint(rack, before);
                drag.undone = true;
            }
        };
        let cue = match drag.grab {
            Grab::Playhead => {
                let frame = drag.at.floor().clamp(0.0, f64::from(frames - 1)) as u32;
                // The splice under the playhead plays when it's let go.
                self.pick_splice(reel, reel.splice_of(frame), rack, before);
                frame
            }
            Grab::In => {
                let frame = (drag.at.round().max(0.0) as u32).clamp(reel.bounds(k).0, end - 1);
                if frame != first {
                    edit(rack, before);
                    reel.set_in(k, frame);
                }
                frame
            }
            Grab::Out => {
                let stop = (drag.at.round().max(0.0) as u32).clamp(first + 1, reel.bounds(k).1);
                if stop != end {
                    edit(rack, before);
                    reel.set_out(k, stop);
                }
                stop - 1
            }
            Grab::Splice(s) => {
                // Undo can remove a splice during its drag.
                let Some(&start) = reel.starts.get(s) else { return };
                let lo = reel.starts[s - 1] + 1;
                let hi = reel.starts.get(s + 1).copied().unwrap_or(frames) - 1;
                let frame = (drag.at.round().max(0.0) as u32).clamp(lo, hi.max(lo));
                if frame != start {
                    edit(rack, before);
                    let mut starts = reel.starts.clone();
                    starts[s] = frame;
                    reel.set_starts(&starts);
                }
                frame
            }
        };
        reel.params.set_cue(Some(cue as f32));
    }

    fn toggle_hold(&mut self, reel: &Reel) {
        self.held = match self.held {
            Some(_) => None,
            None => Some(reel.playhead()),
        };
        reel.params.set_cue(self.held.map(|f| f as f32));
    }

    /// Holds the playhead `by` frames on from where it is.
    fn step(&mut self, reel: &Reel, by: i64, rack: &Rack, before: &mut Option<Patch>) {
        let last = i64::from(reel.tl.frames) - 1;
        let frame = (i64::from(reel.playhead()) + by).clamp(0, last) as u32;
        self.held = Some(frame);
        reel.params.set_cue(Some(frame as f32));
        self.reveal(frame);
        self.pick_splice(reel, reel.splice_of(frame), rack, before);
    }

    /// Plays splice `k`. False if it's already playing.
    fn pick_splice(&mut self, reel: &Reel, k: usize, rack: &Rack, before: &mut Option<Patch>) -> bool {
        if k == reel.splice {
            return false;
        }
        checkpoint(rack, before);
        reel.select(k, reel.starts.len());
        self.picked = Some(k);
        true
    }

    /// Plays splice `k`; a held picture moves to the start of its loop.
    fn go_to_splice(&mut self, reel: &Reel, k: usize, rack: &Rack, before: &mut Option<Patch>) {
        if self.pick_splice(reel, k, rack, before) && self.held.is_some() {
            let frame = reel.in_out(k).0;
            self.held = Some(frame);
            reel.params.set_cue(Some(frame as f32));
            self.reveal(frame);
        }
    }

    /// In (or Out, just after it) on the playhead, in the splice it's in.
    fn set_in_or_out(
        &mut self,
        reel: &Reel,
        playhead: u32,
        is_in: bool,
        rack: &Rack,
        before: &mut Option<Patch>,
    ) {
        checkpoint(rack, before);
        let k = reel.splice_of(playhead);
        if k != reel.splice {
            reel.select(k, reel.starts.len());
            self.picked = Some(k);
        }
        if is_in {
            reel.set_in(k, playhead);
        } else {
            reel.set_out(k, playhead + 1);
        }
    }

    /// A new splice from `frame` on, which then plays.
    fn cut(&mut self, reel: &Reel, frame: u32, rack: &Rack, before: &mut Option<Patch>) {
        checkpoint(rack, before);
        let mut starts = reel.starts.clone();
        let k = starts.partition_point(|&s| s < frame);
        starts.insert(k, frame);
        reel.set_starts(&starts);
        reel.select(k, starts.len());
        self.picked = Some(k);
    }

    /// Joins the splice playing to the next one (the last, to the one before).
    fn join(&mut self, reel: &Reel, rack: &Rack, before: &mut Option<Patch>) {
        checkpoint(rack, before);
        let mut starts = reel.starts.clone();
        let mut k = reel.splice;
        if k + 1 < starts.len() {
            starts.remove(k + 1);
        } else {
            starts.remove(k);
            k -= 1;
        }
        reel.set_starts(&starts);
        reel.select(k, starts.len());
        self.picked = Some(k);
    }

    /// Scrolls the timeline, if it's zoomed in, to show `frame`.
    fn reveal(&mut self, frame: u32) {
        if let Some((from, span)) = &mut self.view {
            let f = f64::from(frame);
            if f < *from || f + 1.0 > *from + *span {
                *from = f - *span / 2.0;
            }
        }
    }

    fn draw_timeline(&self, ui: &Ui, reel: &Reel, scale: &Scale, hover: Option<Pos2>) {
        let rect = scale.rect;
        let painter = ui.painter_at(rect);
        let lane = Rect::from_min_size(rect.min, vec2(rect.width(), LANE_H));
        let track = Rect::from_min_size(lane.left_bottom(), vec2(rect.width(), TRACK_H));
        let ruler = Rect::from_min_max(track.left_bottom(), rect.max);
        let (tl, k) = (reel.tl, reel.splice);
        let x = |frame: u32| scale.x(f64::from(frame));
        let small = FontId::monospace(11.0);
        painter.rect_filled(lane.union(track), 2.0, BG);

        // Splices, the one playing lighter, numbered when there's room.
        for (s, &start) in reel.starts.iter().enumerate() {
            let (x0, x1) = (x(start), x(reel.bounds(s).1));
            let (x0, x1) = (x0.max(rect.left()), x1.min(rect.right()));
            if x1 <= x0 {
                continue;
            }
            let shade = if s == k {
                RAISED
            } else if s % 2 == 0 {
                SURFACE
            } else {
                BG
            };
            painter.rect_filled(Rect::from_x_y_ranges(x0..=x1, track.y_range()), 0.0, shade);
            if x1 - x0 > 24.0 {
                let label = if x1 - x0 > 90.0 {
                    format!("Splice {}", s + 1)
                } else {
                    (s + 1).to_string()
                };
                painter.text(
                    pos2((x0 + x1) / 2.0, lane.center().y),
                    Align2::CENTER_CENTER,
                    label,
                    small.clone(),
                    if s == k { ACCENT } else { MUTED },
                );
            }
        }

        // The loop as it plays, CV and all.
        let band = track.shrink2(vec2(0.0, 7.0));
        painter.rect_filled(
            Rect::from_x_y_ranges(x(tl.first)..=x(tl.last + 1), band.y_range()),
            0.0,
            RAISED.lerp_to_gamma(ACCENT, 0.48),
        );

        // Frame by frame, once frames are wide enough to see.
        let frame_w = 1.0 / scale.frames_per_point();
        if frame_w >= 6.0 {
            let first = scale.from.floor() as u32;
            let last = ((scale.from + scale.span).ceil() as u32).min(tl.frames);
            for f in first..=last {
                let fx = x(f);
                painter.line_segment(
                    [pos2(fx, track.bottom() - 5.0), pos2(fx, track.bottom())],
                    Stroke::new(1.0, MUTED),
                );
            }
        }

        for &start in &reel.starts[1..] {
            let sx = x(start);
            painter.line_segment(
                [pos2(sx, lane.top()), pos2(sx, track.bottom())],
                Stroke::new(1.5, TEXT),
            );
            painter.add(Shape::convex_polygon(
                vec![
                    pos2(sx - 4.0, lane.top()),
                    pos2(sx + 4.0, lane.top()),
                    pos2(sx, lane.top() + 6.0),
                ],
                TEXT,
                Stroke::NONE,
            ));
        }

        let (first, end) = reel.in_out(k);
        bracket(&painter, x(first), track, true);
        bracket(&painter, x(end), track, false);

        // The ruler: times at a round step that leaves room for them.
        let fps = tl.fps;
        let steps = [1.0, 2.0, 5.0, 10.0].into_iter().chain(
            [
                0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1800.0, 3600.0,
            ]
            .into_iter()
            .map(|s| s * fps)
            .filter(|&f| f > 10.0),
        );
        let step = steps
            .into_iter()
            .find(|&f| f / scale.frames_per_point() >= LABEL_GAP)
            .unwrap_or(3600.0 * fps);
        let mut tick = (scale.from / step).ceil() * step;
        while tick <= scale.from + scale.span {
            let tx = scale.x(tick);
            painter.line_segment(
                [pos2(tx, ruler.top()), pos2(tx, ruler.top() + 4.0)],
                Stroke::new(1.0, MUTED),
            );
            let label = painter.layout_no_wrap(clock(tick / fps), small.clone(), MUTED);
            if tx + 3.0 + label.size().x <= ruler.right() {
                painter.galley(pos2(tx + 3.0, ruler.top() + 4.0), label, MUTED);
            }
            tick += step;
        }

        // The playhead, over the whole frame when frames are wide.
        let playhead = reel.playhead();
        let px = x(playhead);
        if frame_w >= 3.0 {
            painter.rect_filled(
                Rect::from_x_y_ranges(px..=x(playhead + 1), track.y_range()),
                0.0,
                PLAYHEAD.gamma_multiply(0.35),
            );
        }
        painter.line_segment(
            [pos2(px, track.top()), pos2(px, track.bottom())],
            Stroke::new(2.0, PLAYHEAD),
        );
        painter.circle_filled(pos2(px, track.top()), 3.5, PLAYHEAD);

        // Which frame is under the pointer.
        if let Some(p) = hover.filter(|p| rect.contains(*p) && self.drag.is_none()) {
            let f = scale.frame(p.x).floor().clamp(0.0, f64::from(tl.frames - 1));
            let hx = scale.x(f);
            painter.line_segment(
                [pos2(hx, lane.top()), pos2(hx, track.bottom())],
                Stroke::new(1.0, Color32::from_white_alpha(70)),
            );
            let text = format!("{} · {}", f as u32, clock(f / fps));
            let galley = painter.layout_no_wrap(text, small, Color32::WHITE);
            let at = pos2(
                (hx + 4.0).min(rect.right() - galley.size().x - 2.0),
                ruler.bottom() - galley.size().y - 1.0,
            );
            painter.rect_filled(Rect::from_min_size(at, galley.size()).expand(2.0), 2.0, BG);
            painter.galley(at, galley, Color32::WHITE);
        }
    }
}

#[derive(Clone, Copy)]
enum Icon {
    PreviousSplice,
    Back,
    On,
    NextSplice,
}

/// A button with a transport icon drawn on it. The UI font has no such
/// symbols.
fn icon_button(ui: &mut Ui, icon: Icon, tip: &str, enabled: bool) -> egui::Response {
    let response = ui
        .add_enabled(enabled, Button::new("").min_size(vec2(32.0, 26.0)))
        .accessible_name(tip);
    let color = if enabled {
        ui.visuals().widgets.style(&response).fg_stroke.color
    } else {
        MUTED.gamma_multiply(0.65)
    };
    let c = response.rect.center();
    let left = |x: f32| {
        let points = vec![
            pos2(x - 4.0, c.y),
            pos2(x + 4.0, c.y - 5.0),
            pos2(x + 4.0, c.y + 5.0),
        ];
        Shape::convex_polygon(points, color, Stroke::NONE)
    };
    let right = |x: f32| {
        let points = vec![
            pos2(x - 4.0, c.y - 5.0),
            pos2(x + 4.0, c.y),
            pos2(x - 4.0, c.y + 5.0),
        ];
        Shape::convex_polygon(points, color, Stroke::NONE)
    };
    let bar = |x: f32| Shape::rect_filled(Rect::from_center_size(pos2(x, c.y), vec2(2.0, 10.0)), 0.0, color);
    let shapes = match icon {
        Icon::PreviousSplice => vec![bar(c.x - 5.0), left(c.x + 1.5)],
        Icon::Back => vec![left(c.x)],
        Icon::On => vec![right(c.x)],
        Icon::NextSplice => vec![right(c.x - 1.5), bar(c.x + 5.0)],
    };
    ui.painter().extend(shapes);
    response.on_hover_text(tip)
}

/// The timeline of the editor of module `id`.
pub fn timeline_id(id: ModuleId) -> Id {
    Id::unique(("movie timeline", id))
}

/// A loop mark: a bracket opening into the loop.
fn bracket(painter: &Painter, x: f32, track: Rect, opens_right: bool) {
    let foot = if opens_right { 7.0 } else { -7.0 };
    let stroke = Stroke::new(3.0, ACCENT);
    painter.line_segment(
        [pos2(x, track.top() + 2.0), pos2(x, track.bottom() - 2.0)],
        stroke,
    );
    for y in [track.top() + 2.0, track.bottom() - 2.0] {
        painter.line_segment([pos2(x, y), pos2(x + foot, y)], stroke);
    }
}

/// The strip along the bottom of a Movie panel's picture: splices, the
/// loop, the playhead.
pub fn draw_strip(painter: &Painter, screen: Rect, tl: &Timeline, marks: &[f64]) {
    let strip = Rect::from_min_max(pos2(screen.left(), screen.bottom() - 5.0), screen.max);
    let frames = tl.frames as f32;
    let x = |frame: u32| strip.left() + frame as f32 / frames * strip.width();
    painter.rect_filled(strip, 0.0, Color32::from_black_alpha(190));
    painter.rect_filled(
        Rect::from_x_y_ranges(x(tl.first)..=x(tl.last + 1), strip.y_range()),
        0.0,
        ACCENT.gamma_multiply(0.8),
    );
    for &start in &splice_starts(marks, tl.fps, tl.frames)[1..] {
        painter.line_segment(
            [pos2(x(start), strip.top()), pos2(x(start), strip.bottom())],
            Stroke::new(1.0, Color32::from_gray(225)),
        );
    }
    let px = x(tl.frame);
    painter.line_segment(
        [pos2(px, strip.top() - 1.0), pos2(px, strip.bottom())],
        Stroke::new(1.5, PLAYHEAD),
    );
}

/// Minutes, seconds and hundredths: 1:02.50.
fn clock(seconds: f64) -> String {
    let hundredths = (seconds.max(0.0) * 100.0).round() as u64;
    let (minutes, rest) = (hundredths / 6000, hundredths % 6000);
    format!("{minutes}:{:02}.{:02}", rest / 100, rest % 100)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_symbols_are_in_the_font() {
        let ctx = egui::Context::default();
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .drop_without_applying_deltas();
        let font = FontId::proportional(14.0);
        for c in "·…".chars() {
            assert!(ctx.fonts_mut(|f| f.has_glyph(&font, c)), "{c} has no glyph");
        }
    }

    #[test]
    fn times_read_as_a_clock() {
        assert_eq!(clock(62.5), "1:02.50");
        assert_eq!(clock(11.4583), "0:11.46");
    }

    #[test]
    fn zoom_to_loop_keeps_both_handles_and_respects_clip_ends() {
        assert_eq!(loop_view((0, 240), 240), None);
        assert_eq!(loop_view((0, 1), 240), Some((0.0, MIN_SPAN)));
        assert_eq!(loop_view((239, 240), 240), Some((240.0 - MIN_SPAN, MIN_SPAN)));
        let (from, span) = loop_view((36, 84), 240).unwrap();
        assert!(from > 0.0 && from < 36.0);
        assert!(from + span > 84.0 && from + span < 240.0);
    }

    fn editor_with_clip() -> (Rack, MovieEditor, ProbeView) {
        let mut rack = Rack::default();
        let movie = rack.add_module(dov_modules::find("dov.movie").unwrap(), 0, 0);
        rack.module(movie)
            .unwrap()
            .params
            .set_text("a-long-file-name-to-test-window-title-truncation.mov");
        let probe = ProbeView {
            texture: egui::TextureId::Managed(0),
            aspect: 4.0 / 3.0,
            screens: Default::default(),
            controls: Default::default(),
            notes: Default::default(),
            timelines: [(
                movie,
                Timeline {
                    frames: 120_000,
                    fps: 24.0,
                    splice: 0,
                    first: 120,
                    last: 115_002,
                    frame: 107_236,
                },
            )]
            .into(),
        };
        (rack, MovieEditor::new(movie, Pos2::ZERO), probe)
    }

    #[test]
    fn movie_editor_fits_compact_windows() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let (mut rack, mut editor, probe) = editor_with_clip();
        for size in [
            vec2(1280.0, 800.0),
            vec2(800.0, 500.0),
            vec2(440.0, 540.0),
            vec2(360.0, 380.0),
        ] {
            let screen = Rect::from_min_size(Pos2::ZERO, size);
            for _ in 0..4 {
                ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |_| {
                        editor.show(&ctx, &mut rack, &probe, &mut None);
                    },
                )
                .drop_without_applying_deltas();
            }
            let window = ctx
                .memory(|m| m.area_rect(Id::unique(("movie editor", editor.id))))
                .unwrap();
            assert!(
                screen.expand(1.0).contains_rect(window),
                "{window:?} outside {screen:?}"
            );
        }
    }

    #[test]
    fn modal_keeps_the_editors_shortcuts() {
        let ctx = egui::Context::default();
        let (mut rack, mut editor, probe) = editor_with_clip();
        ctx.run_ui(egui::RawInput::default(), |_| {
            editor.show(&ctx, &mut rack, &probe, &mut None);
            egui::Modal::new(Id::unique("help")).show(&ctx, |_| {});
        })
        .drop_without_applying_deltas();
        editor.hovered = true;
        let input = egui::RawInput {
            events: vec![egui::Event::Key {
                key: Key::S,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        ctx.run_ui(input, |_| {
            editor.show(&ctx, &mut rack, &probe, &mut None);
            assert!(ctx.input(|i| i.key_pressed(Key::S)));
        })
        .drop_without_applying_deltas();
        assert!(rack.module(editor.id).unwrap().params.marks().is_empty());
    }
}
