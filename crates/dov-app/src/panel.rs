//! Procedural module panels: a layout derived from the descriptor, and the
//! drawing of panels, knobs, switches, jacks and cables.
//!
//! Geometry follows VCV Rack: 1 HP = 15 px, rows 380 px tall. Panels grow in
//! 4 HP columns until everything fits.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use dov_core::{Category, Curve, ModuleDesc, ParamDesc, ParamKind, PortDesc, PortKind};
use dov_format::panel::{Place, component_id};

use crate::art::{self, LoadedArt};
use crate::theme;
use egui::epaint::{CubicBezierShape, Mesh};
use egui::{Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2, pos2, vec2};

pub const HP: f32 = 15.0;
pub const ROW_H: f32 = 380.0;
pub const CELL_W: f32 = 60.0;
const CELL_HP: i32 = 4;
pub const HEADER_H: f32 = 30.0;
const TEXT_H: f32 = 30.0;
const CHOICE_H: f32 = 40.0;
const KNOB_H: f32 = 60.0;
const JACK_H: f32 = 50.0;
const GAP: f32 = 6.0;
const MAX_COLS: usize = 8;

pub const KNOB_R: f32 = 15.0;
pub const ATTEN_R: f32 = 8.0;
pub const JACK_R: f32 = 10.0;

#[derive(Clone, Copy, Debug)]
pub enum Element {
    /// The module's text field, across the panel.
    Text,
    Choice {
        param: usize,
    },
    Knob {
        param: usize,
    },
    /// A CV jack with its attenuverter.
    Cv {
        input: usize,
        param: usize,
        atten: usize,
    },
    Input {
        input: usize,
    },
    Output {
        output: usize,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct Placed {
    pub element: Element,
    /// Relative to the panel's top-left corner.
    pub cell: Rect,
}

impl Placed {
    /// Where the jack sits, for elements that have one.
    pub fn jack_center(&self) -> Option<Vec2> {
        let c = self.cell.center().to_vec2();
        match self.element {
            Element::Input { .. } | Element::Output { .. } => Some(c - vec2(0.0, 7.0)),
            Element::Cv { .. } => Some(c + vec2(-12.0, -7.0)),
            Element::Text | Element::Choice { .. } | Element::Knob { .. } => None,
        }
    }
}

pub struct PanelLayout {
    pub hp: i32,
    pub elements: Vec<Placed>,
    /// Background box behind the outputs, VCV-style.
    pub output_box: Option<Rect>,
    /// Live picture area for modules with a screen.
    pub screen: Option<Rect>,
    /// Content height, at most one rack row.
    pub height: f32,
    /// Panel art drawn instead of the plain panel.
    pub art: Option<Arc<LoadedArt>>,
    /// Whether the app draws the title and labels. Full art draws its own.
    pub labels: bool,
}

impl PanelLayout {
    pub fn size(&self) -> Vec2 {
        vec2(self.hp as f32 * HP, ROW_H)
    }
}

/// The panel layout for a module type, computed once per type and art: full
/// panel art places the controls itself; otherwise the narrowest panel that
/// fits the row, with the biggest screen that allows it, under any
/// background art.
pub fn layout(desc: &'static ModuleDesc) -> Arc<PanelLayout> {
    type Cache = (u64, HashMap<usize, Arc<PanelLayout>>);
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
    let generation = art::generation();
    if cache.0 != generation {
        *cache = (generation, HashMap::new());
    }
    cache
        .1
        // By identity, not id: a reloaded module file can change its panel.
        .entry(std::ptr::from_ref(desc) as usize)
        .or_insert_with(|| {
            let art = art::art_for(desc.id);
            if let Some(full) = art.as_ref().and_then(|a| art_layout(desc, a)) {
                return Arc::new(full);
            }
            let screens: &[f32] = if desc.screen { &SCREEN_WIDTHS } else { &[0.0] };
            let min_cols = if desc.screen { 2 } else { 1 };
            let fitting = (min_cols..=MAX_COLS)
                .flat_map(|cols| screens.iter().map(move |&w| (cols, w)))
                .map(|(cols, w)| place(desc, cols, w))
                .find(|l| l.height <= ROW_H);
            let mut layout =
                fitting.unwrap_or_else(|| place(desc, MAX_COLS, *screens.last().unwrap_or(&0.0)));
            // Background art (no components) goes under the automatic layout.
            layout.art = art.filter(|a| a.art.components.is_none());
            Arc::new(layout)
        })
        .clone()
}

/// The layout full art describes: each control centered on its component.
/// `None` if the art doesn't fit the module (missing or unknown components),
/// in which case the panel falls back to the automatic layout.
fn art_layout(desc: &ModuleDesc, loaded: &Arc<LoadedArt>) -> Option<PanelLayout> {
    let components = loaded.art.components.as_ref()?;
    dov_format::panel::check_components(components, &art::required(desc)).ok()?;
    let find = |id: String| components.iter().find(|c| c.id == id);
    let center = |id: String| find(id).map(|c| Pos2::from(c.center()));
    let rect = |id: String| {
        find(id).map(|c| Rect::from_min_max(pos2(c.rect[0], c.rect[1]), pos2(c.rect[2], c.rect[3])))
    };
    // Cells are offset so each control's drawing lands on the center.
    let cell =
        |c: Pos2, h: f32, top: f32| Rect::from_min_size(pos2(c.x - CELL_W / 2.0, c.y - top), vec2(CELL_W, h));
    let jack = |c: Pos2, dx: f32| Rect::from_center_size(pos2(c.x + dx, c.y + 7.0), vec2(CELL_W, JACK_H));

    let mut elements = Vec::new();
    if desc.text.is_some() {
        elements.push(Placed {
            element: Element::Text,
            cell: rect(component_id(Place::Text))?,
        });
    }
    for (i, p) in desc.params.iter().enumerate() {
        if !p.in_editor {
            let c = center(component_id(Place::Param(p.id)))?;
            let (element, cell) = if art::is_switch(desc, i) {
                (Element::Choice { param: i }, cell(c, CHOICE_H, 25.0))
            } else {
                (Element::Knob { param: i }, cell(c, KNOB_H, 22.0))
            };
            elements.push(Placed { element, cell });
        }
        if let Some((input, atten)) = desc.cv_slot(i) {
            elements.push(Placed {
                element: Element::Cv {
                    input,
                    param: i,
                    atten,
                },
                cell: jack(center(component_id(Place::Cv(p.id)))?, 12.0),
            });
        }
    }
    for (i, p) in desc.inputs.iter().enumerate().filter(|(_, p)| !p.hidden) {
        elements.push(Placed {
            element: Element::Input { input: i },
            cell: jack(center(component_id(Place::Input(p.id)))?, 0.0),
        });
    }
    for (k, p) in desc.outputs.iter().enumerate().filter(|(_, p)| !p.hidden) {
        elements.push(Placed {
            element: Element::Output { output: k },
            cell: jack(center(component_id(Place::Output(p.id)))?, 0.0),
        });
    }
    let screen = if desc.screen {
        Some(rect(component_id(Place::Screen))?)
    } else {
        None
    };
    Some(PanelLayout {
        hp: loaded.art.hp(),
        elements,
        output_box: None,
        screen,
        height: ROW_H,
        art: Some(loaded.clone()),
        labels: false,
    })
}

/// Choices with more options than this are picked from a list.
const LIST_OPTIONS: usize = 8;

/// Whether a choice is picked from a list rather than clicked through: one
/// with many options, or one whose options run on into a live list.
pub fn picks_from_list(p: &ParamDesc) -> bool {
    p.live.is_some() || matches!(p.kind, ParamKind::Choice { options, .. } if options.len() > LIST_OPTIONS)
}

/// Whether a choice gets a row of its own, across the panel: a long list of
/// long names, such as blend modes.
fn is_wide(p: &ParamDesc) -> bool {
    matches!(p.kind, ParamKind::Choice { options, .. }
        if options.len() > LIST_OPTIONS && options.iter().any(|o| o.chars().count() > 8))
}

/// Screen widths to try, largest first.
const SCREEN_WIDTHS: [f32; 3] = [168.0, 120.0, 90.0];

#[derive(Clone, Copy, PartialEq)]
enum Section {
    Text,
    Choices,
    Knobs,
    Jacks,
}

/// Panel rows: the text field, switches, then knobs, then one grid of jacks
/// (CV inputs, inputs, then outputs, which share the last input row when
/// they fit).
fn rows(desc: &ModuleDesc, cols: usize) -> Vec<(Section, Vec<Element>)> {
    let mut wide = Vec::new();
    let mut choices = Vec::new();
    let mut knobs = Vec::new();
    let mut ins = Vec::new();
    for (i, p) in desc.params.iter().enumerate() {
        match p.kind {
            _ if p.in_editor => {}
            _ if is_wide(p) => wide.push(Element::Choice { param: i }),
            ParamKind::Choice { .. } => choices.push(Element::Choice { param: i }),
            ParamKind::Knob { .. } => knobs.push(Element::Knob { param: i }),
        }
        if let Some((input, atten)) = desc.cv_slot(i) {
            ins.push(Element::Cv {
                input,
                param: i,
                atten,
            });
        }
    }
    let visible = |p: &&PortDesc| !p.hidden;
    for (i, _) in desc.inputs.iter().enumerate().filter(|(_, p)| visible(p)) {
        ins.push(Element::Input { input: i });
    }
    let outs: Vec<_> = desc
        .outputs
        .iter()
        .enumerate()
        .filter(|(_, p)| visible(p))
        .map(|(i, _)| Element::Output { output: i })
        .collect();

    let mut rows = Vec::new();
    if desc.text.is_some() {
        rows.push((Section::Text, vec![Element::Text]));
    }
    rows.extend(wide.into_iter().map(|e| (Section::Choices, vec![e])));
    for (section, items) in [(Section::Choices, choices), (Section::Knobs, knobs)] {
        rows.extend(items.chunks(cols).map(|c| (section, c.to_vec())));
    }
    let mut jack_rows: Vec<Vec<Element>> = ins.chunks(cols).map(<[Element]>::to_vec).collect();
    match jack_rows.last_mut() {
        Some(last) if last.len() + outs.len() <= cols => last.extend(outs),
        _ => jack_rows.extend(outs.chunks(cols).map(<[Element]>::to_vec)),
    }
    rows.extend(jack_rows.into_iter().map(|r| (Section::Jacks, r)));
    rows
}

fn place(desc: &ModuleDesc, cols: usize, screen_w: f32) -> PanelLayout {
    let width = cols as f32 * CELL_W;
    let mut y = HEADER_H + GAP;
    let mut screen = None;
    if desc.screen {
        let w = (width - 12.0).min(screen_w);
        let rect = Rect::from_min_size(pos2((width - w) / 2.0, y), vec2(w, w * 0.75));
        y += rect.height() + GAP;
        screen = Some(rect);
    }
    let mut elements = Vec::new();
    let mut output_box: Option<Rect> = None;
    let mut prev = None;
    for (section, row) in rows(desc, cols) {
        if prev.is_some_and(|p| p != section) {
            y += GAP;
        }
        prev = Some(section);
        let h = match section {
            Section::Text => TEXT_H,
            Section::Choices => CHOICE_H,
            Section::Knobs => KNOB_H,
            Section::Jacks => JACK_H,
        };
        let x0 = (width - row.len() as f32 * CELL_W) / 2.0;
        for (c, element) in row.into_iter().enumerate() {
            let cell = match element {
                Element::Choice { param } if !is_wide(&desc.params[param]) => {
                    Rect::from_min_size(pos2(x0 + c as f32 * CELL_W, y), vec2(CELL_W, h))
                }
                Element::Text | Element::Choice { .. } => {
                    Rect::from_min_size(pos2(8.0, y), vec2(width - 16.0, h))
                }
                _ => Rect::from_min_size(pos2(x0 + c as f32 * CELL_W, y), vec2(CELL_W, h)),
            };
            if matches!(element, Element::Output { .. }) {
                let cell_box = cell.shrink2(vec2(2.0, 0.0));
                output_box = Some(output_box.map_or(cell_box, |b| b.union(cell_box)));
            }
            elements.push(Placed { element, cell });
        }
        y += h;
    }
    PanelLayout {
        hp: cols as i32 * CELL_HP,
        elements,
        output_box,
        screen,
        height: y + GAP,
        art: None,
        labels: true,
    }
}

// ------------------------------------------------------------------ values

/// Knob position 0..1 for a param value.
pub fn to_norm(p: &ParamDesc, v: f32) -> f32 {
    match p.kind {
        ParamKind::Knob { min, max, curve, .. } => match curve {
            Curve::Exp if min > 0.0 => (v.max(min) / min).ln() / (max / min).ln(),
            _ => (v - min) / (max - min),
        },
        ParamKind::Choice { options, .. } => v / (options.len().max(2) - 1) as f32,
    }
    .clamp(0.0, 1.0)
}

pub fn from_norm(p: &ParamDesc, n: f32) -> f32 {
    let n = n.clamp(0.0, 1.0);
    match p.kind {
        ParamKind::Knob { min, max, curve, .. } => match curve {
            Curve::Exp if min > 0.0 => min * (max / min).powf(n),
            _ => min + n * (max - min),
        },
        ParamKind::Choice { options, .. } => (n * (options.len() - 1) as f32).round(),
    }
}

pub fn format_value(p: &ParamDesc, v: f32) -> String {
    match p.kind {
        ParamKind::Knob { unit, .. } => {
            let digits = if v.abs() >= 100.0 {
                1
            } else if v.abs() >= 10.0 {
                2
            } else {
                3
            };
            if unit.is_empty() {
                format!("{v:.digits$}")
            } else {
                format!("{v:.digits$} {unit}")
            }
        }
        ParamKind::Choice { .. } => p
            .option_name(v.round().max(0.0) as usize)
            .map_or_else(|| "?".into(), |name| name.into_owned()),
    }
}

// ------------------------------------------------------------------ colors

pub fn category_color(c: Category) -> Color32 {
    match c {
        Category::Source => theme::ACCENT,
        Category::Process => Color32::from_rgb(65, 211, 188),
        Category::Color => Color32::from_rgb(248, 114, 179),
        Category::Space => Color32::from_rgb(107, 157, 255),
        Category::Analog => Color32::from_rgb(135, 218, 122),
        Category::Glitch => Color32::from_rgb(183, 135, 255),
        Category::Control => Color32::from_rgb(246, 207, 81),
        Category::Io => Color32::from_rgb(193, 205, 220),
    }
}

pub fn kind_color(k: PortKind) -> Color32 {
    match k {
        PortKind::Mono => Color32::from_gray(205),
        PortKind::Rgb => Color32::from_rgb(232, 178, 80),
        PortKind::Control => Color32::from_rgb(90, 200, 235),
        PortKind::Composite => Color32::from_rgb(110, 235, 140),
    }
}

const CABLE_COLORS: [Color32; 7] = [
    Color32::from_rgb(250, 202, 70),
    Color32::from_rgb(244, 85, 89),
    Color32::from_rgb(85, 214, 161),
    Color32::from_rgb(62, 192, 247),
    Color32::from_rgb(196, 115, 241),
    Color32::from_rgb(251, 139, 62),
    Color32::from_rgb(224, 228, 236),
];

pub fn cable_color(index: u8) -> Color32 {
    CABLE_COLORS[index as usize % CABLE_COLORS.len()]
}

// ----------------------------------------------------------------- drawing

const RECESS: Color32 = Color32::from_rgb(13, 15, 19);
const LABEL: Color32 = Color32::from_rgb(211, 216, 222);
const AMBER: Color32 = Color32::from_rgb(255, 202, 135);

/// The screen print and Bakelite caps follow the instrument, so repeated
/// modules read as the same piece of hardware wherever they are patched.
#[derive(Clone, Copy)]
pub struct Finish {
    pub face: Color32,
    pub ink: Color32,
    pub accent: Color32,
    pub cap: Color32,
}

pub fn finish(desc: &ModuleDesc, custom_art: bool) -> Finish {
    let rgb = Color32::from_rgb;
    let cream = rgb(249, 238, 207);
    let carbon = rgb(24, 25, 30);
    let scarlet = rgb(209, 53, 34);
    let mint = rgb(107, 233, 188);
    let orange = rgb(255, 129, 51);
    let silver = rgb(201, 204, 198);
    let blue = rgb(40, 61, 160);
    let (face, ink, accent, cap) = if custom_art {
        (theme::RAISED, LABEL, category_color(desc.category), carbon)
    } else {
        match desc.id {
            "dov.vco" | "dov.ramps" => (rgb(235, 225, 199), carbon, scarlet, scarlet),
            "dov.text3d" | "dov.text" => (rgb(42, 45, 49), cream, orange, cream),
            "dov.object" | "dov.shape" => (rgb(33, 46, 99), cream, rgb(137, 208, 251), cream),
            "dov.mixer" | "dov.vcr" => (silver, carbon, blue, carbon),
            "dov.keyer" | "dov.chromakey" => (rgb(20, 60, 58), cream, mint, mint),
            "dov.lfo" => (rgb(234, 171, 48), carbon, rgb(125, 35, 21), carbon),
            "dov.hill" => (rgb(199, 215, 172), carbon, rgb(31, 74, 52), carbon),
            "dov.contour" => (rgb(24, 58, 55), cream, mint, cream),
            "dov.yoke" => (rgb(215, 125, 78), carbon, rgb(80, 27, 16), carbon),
            "dov.scan" => (rgb(40, 33, 44), cream, orange, orange),
            "dov.crt" | "dov.output" => (rgb(42, 44, 44), cream, mint, cream),
            _ => match desc.category {
                Category::Source => (rgb(233, 224, 197), carbon, scarlet, scarlet),
                Category::Process => (rgb(28, 37, 38), cream, mint, cream),
                Category::Color => (
                    rgb(47, 28, 48),
                    rgb(255, 224, 223),
                    rgb(255, 122, 164),
                    rgb(241, 133, 159),
                ),
                Category::Space => (rgb(27, 34, 45), cream, rgb(127, 196, 250), orange),
                Category::Glitch => (rgb(32, 27, 49), cream, rgb(191, 151, 255), rgb(198, 238, 80)),
                Category::Analog => (rgb(212, 215, 192), carbon, rgb(15, 98, 79), carbon),
                Category::Control => (rgb(40, 40, 40), cream, rgb(255, 201, 59), cream),
                Category::Io => (rgb(46, 50, 55), LABEL, mint, carbon),
            },
        }
    };
    Finish {
        face,
        ink,
        accent,
        cap,
    }
}

/// Light from above, interpolated across the face by the GPU.
fn gradient(painter: &Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(2, 1, 3);
    painter.add(mesh);
}

pub fn draw_rack_row(painter: &Painter, rect: Rect) {
    let visible = rect.intersect(painter.clip_rect());
    if !visible.is_positive() {
        return;
    }
    painter.rect_filled(rect, 0.0, theme::BG);
    // Only draw the visible columns. A large patch can be many screens wide.
    let first = ((visible.left() - rect.left()) / HP).floor() as i32;
    let last = ((visible.right() - rect.left()) / HP).ceil() as i32;
    for col in first..last {
        if col % CELL_HP == 0 {
            painter.vline(
                rect.left() + col as f32 * HP,
                rect.y_range(),
                (1.0, Color32::from_white_alpha(9)),
            );
        }
    }
    for y in [rect.top(), rect.bottom() - 10.0] {
        let rail = Rect::from_min_size(pos2(rect.left(), y), vec2(rect.width(), 10.0));
        if !visible.intersects(rail) {
            continue;
        }
        gradient(
            painter,
            rail,
            Color32::from_rgb(48, 52, 59),
            Color32::from_rgb(29, 32, 38),
        );
        painter.hline(rail.x_range(), y, (1.0, RECESS));
        for col in first..last {
            let x = rect.left() + (col as f32 + 0.5) * HP;
            painter.circle_filled(pos2(x, y + 5.0), 1.8, RECESS);
        }
    }
}

/// Pick the largest legible setting that fits, eliding only as a last resort.
/// A user module can supply arbitrarily long names, even in a one-cell panel.
fn legend(painter: &Painter, at: Pos2, text: &str, width: f32, sizes: &[f32], color: Color32) {
    if text.is_empty()
        || !painter
            .clip_rect()
            .intersects(Rect::from_center_size(at, vec2(width, 24.0)))
    {
        return;
    }
    for (i, &size) in sizes.iter().enumerate() {
        let mut job =
            egui::text::LayoutJob::simple_singleline(text.to_owned(), FontId::proportional(size), color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(width);
        let galley = painter.layout_job(job);
        if !galley.elided || i + 1 == sizes.len() {
            painter.galley(at - galley.size() / 2.0, galley, color);
            break;
        }
    }
}

fn screw(p: &Painter, center: Pos2, backslash: bool) {
    let slot = vec2(2.3, if backslash { 2.3 } else { -2.3 });
    p.circle(center, 4.3, Color32::from_gray(140), (1.0, RECESS));
    p.circle_stroke(center - vec2(0.0, 0.5), 3.1, (0.85, Color32::from_gray(204)));
    p.line_segment([center - slot, center + slot], (1.65, RECESS));
}

/// A short printed trace on either side of a wide nameplate.
fn traces(p: &Painter, header: Rect, name: &str, color: Color32) {
    let clearance = name.chars().count() as f32 * 5.5 + 12.0;
    let span = header.width() * 0.5 - clearance - 20.0;
    if span < 12.0 {
        return;
    }
    for side in [-1.0, 1.0] {
        let end = header.center() + vec2(side * clearance, 0.0);
        let start = end + vec2(side * span, 0.0);
        for i in [-1.0, 0.0, 1.0] {
            let offset = vec2(0.0, 3.4 * i);
            let mid = start.lerp(end, 0.5);
            p.add(Shape::line(
                vec![
                    start + offset,
                    mid + offset,
                    mid + offset * 1.8 - vec2(side * 4.0, 0.0),
                    end + offset * 1.8,
                ],
                Stroke::new(1.25, color),
            ));
        }
    }
}

/// Never print over custom artwork or into a control's cell.
fn faceplate(p: &Painter, rect: Rect, desc: &ModuleDesc, layout: &PanelLayout, paint: Finish) {
    let top = paint.face.lerp_to_gamma(Color32::WHITE, 0.045);
    gradient(p, rect, top, paint.face.lerp_to_gamma(Color32::BLACK, 0.07));
    p.rect_stroke(
        rect.shrink(1.0),
        0.0,
        (1.0, Color32::from_white_alpha(40)),
        StrokeKind::Inside,
    );
    p.rect_stroke(rect, 0.0, (1.4, RECESS), StrokeKind::Inside);

    let header = Rect::from_min_size(rect.min, vec2(rect.width(), HEADER_H));
    if rect.width() >= 2.0 * CELL_W {
        screw(p, rect.left_top() + vec2(9.5, 10.5), false);
        screw(p, rect.right_top() + vec2(-9.5, 10.5), true);
        traces(p, header, desc.name, paint.accent);
    }
    let start = rect.top() + layout.height;
    let foot = Rect::from_min_max(
        pos2(rect.left() + 8.0, start),
        rect.right_bottom() - vec2(8.0, 10.0),
    );
    if foot.height() >= 14.0 && p.clip_rect().intersects(foot) {
        crate::silkscreen::draw(p, foot, desc, paint.ink, paint.accent);
    }
    // The horizontal gratings flare into the screen printed on wide modules.
    if let Some(screen) = layout.screen {
        let screen = screen.translate(rect.min.to_vec2());
        let reach = ((rect.width() - screen.width()) * 0.5 - 18.0).min(92.0);
        if reach > 30.0 {
            for side in [-1.0, 1.0] {
                let edge = screen.center() + vec2(side * (screen.width() * 0.5 + 7.0), 0.0);
                if desc.id == "dov.scan" {
                    // A little sweep diagram etched on each side of the tube.
                    let size = vec2(reach * 1.32, screen.height() * 0.78);
                    let center = edge + vec2(side * size.x * 0.5, 0.0);
                    crate::silkscreen::raster(
                        p,
                        Rect::from_center_size(center, size),
                        paint.ink,
                        paint.accent,
                    );
                    continue;
                }
                for band in -4_i32..=4 {
                    let t = band as f32 / 4.0;
                    let start = edge + vec2(0.0, t * screen.height() * 0.44);
                    let end = edge + vec2(side * reach * (1.0 - t.abs() * 0.65), t * 10.0);
                    let color = if band == 0 { paint.ink } else { paint.accent };
                    p.line_segment([start, end], (1.8, color));
                }
            }
        }
    }
    // Silk around paired CV sockets and their trim pots. This is printed
    // behind the hardware so it doesn't mask the jack type or plug.
    let print = paint.face.lerp_to_gamma(paint.ink, 0.36);
    for element in &layout.elements {
        if matches!(element.element, Element::Cv { .. }) {
            let center = rect.min + element.cell.center().to_vec2() + vec2(0.0, -7.0);
            p.rect_stroke(
                Rect::from_center_size(center, vec2(54.0, 29.5)),
                15.0,
                (1.1, print),
                StrokeKind::Inside,
            );
        }
    }
}

/// Draw custom artwork when available. Missing modules keep a warning and ID.
pub fn draw_panel(
    painter: &Painter,
    rect: Rect,
    desc: &ModuleDesc,
    layout: &PanelLayout,
    lifted: bool,
    missing: bool,
    art: Option<egui::TextureId>,
) {
    if !rect.expand(6.0).intersects(painter.clip_rect()) {
        return;
    }
    if lifted {
        painter.rect_filled(
            rect.translate(vec2(4.0, 6.0)),
            3.0,
            Color32::from_black_alpha(120),
        );
    }
    let warning = theme::RED;
    let header = Rect::from_min_size(rect.min, vec2(rect.width(), HEADER_H));
    let screws = art.is_none() && !missing && rect.width() >= CELL_W * 2.0;
    let paint = finish(desc, layout.art.is_some() || missing);
    match art {
        Some(texture) => {
            let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
            painter.image(texture, rect, uv, Color32::WHITE);
        }
        None if missing || layout.art.is_some() => {
            painter.rect_filled(rect, 0.0, theme::RAISED);
        }
        None => faceplate(painter, rect, desc, layout, paint),
    }
    let title_at = header.center();
    let room = rect.width() - if screws { 32.0 } else { 6.0 };
    let line = vec2(0.0, 6.0);
    if missing {
        painter.rect_stroke(rect, 3.0, Stroke::new(2.0, warning), StrokeKind::Inside);
        legend(
            painter,
            title_at - line,
            "Not installed",
            room,
            &[12.0, 10.0, 9.0],
            warning,
        );
        legend(painter, title_at + line, desc.id, room, &[10.0, 9.0], LABEL);
    } else if layout.labels {
        let title = desc.name.to_uppercase();
        // Keep both words legible on 4 HP panels such as RGB Combine.
        if rect.width() <= CELL_W
            && let Some((top, bottom)) = title.split_once(' ')
        {
            for (at, text) in [(title_at - line, top), (title_at + line, bottom)] {
                legend(painter, at, text, room, &[11.5, 10.0, 9.0], paint.ink);
            }
        } else {
            legend(
                painter,
                title_at,
                &title,
                room,
                &[17.0, 15.0, 13.0, 11.0, 10.0],
                paint.ink,
            );
        }
    }
    if let Some(b) = layout.output_box {
        let sockets = b.translate(rect.min.to_vec2()).shrink2(vec2(1.0, 0.0));
        painter.rect_filled(sockets, 3.0, RECESS);
        painter.rect_stroke(
            sockets,
            4.0,
            (1.0, Color32::from_white_alpha(22)),
            StrokeKind::Inside,
        );
    }
}

/// Angle in radians, 0 = up, clockwise positive.
fn dir(angle: f32) -> Vec2 {
    vec2(angle.sin(), -angle.cos())
}

fn arc(painter: &Painter, center: Pos2, r: f32, a0: f32, a1: f32, stroke: Stroke) {
    if a0 == a1 {
        return;
    }
    let n = ((a1 - a0).abs() * 7.0).ceil().max(2.0) as usize;
    let points = (0..=n)
        .map(|i| center + dir(a0 + (a1 - a0) * i as f32 / n as f32) * r)
        .collect();
    painter.add(Shape::line(points, stroke));
}

const KNOB_SWEEP: f32 = 135.0 * std::f32::consts::PI / 180.0;

pub fn draw_knob(
    painter: &Painter,
    center: Pos2,
    r: f32,
    norm: f32,
    bipolar: bool,
    paint: Finish,
    hot: bool,
) {
    if !painter.clip_rect().expand(r + 10.0).contains(center) {
        return;
    }
    let full = r == KNOB_R;
    let a = (2.0 * norm - 1.0) * KNOB_SWEEP;
    if full {
        // Printed scale with longer stops, and a dot at twelve on bipolar controls.
        for i in -5_i32..=5 {
            let d = dir(i as f32 * KNOB_SWEEP / 5.0);
            let end = if i % 5 == 0 { 24.0 } else { 22.0 };
            painter.line_segment([center + d * 19.0, center + d * end], (1.35, paint.ink));
        }
        if bipolar {
            painter.circle_filled(center - vec2(0.0, 21.0), 2.0, paint.accent);
        }
        let from = if bipolar { 0.0 } else { -KNOB_SWEEP };
        arc(painter, center, r + 3.5, from, a, Stroke::new(2.4, paint.accent));
    }
    let offset = vec2(0.6, 1.9);
    painter.circle_filled(center + offset, r + 1.5, Color32::from_black_alpha(100));
    painter.circle(
        center,
        r,
        Color32::from_gray(39),
        (1.35, if hot { paint.accent } else { RECESS }),
    );
    if full {
        // A fluted black skirt and inset cap. The CV trimmers stay black.
        for i in 0..12 {
            let d = dir(i as f32 * std::f32::consts::TAU / 12.0 + a);
            painter.line_segment(
                [center + d * 12.2, center + d * 14.3],
                (1.55, Color32::from_gray(90)),
            );
        }
        let cap = if hot {
            paint.cap.lerp_to_gamma(Color32::WHITE, 0.18)
        } else {
            paint.cap
        };
        painter.circle(center, 11.8, cap, (1.0, RECESS));
        arc(
            painter,
            center,
            10.8,
            -1.4,
            1.2,
            Stroke::new(1.0, Color32::from_white_alpha(90)),
        );
    }
    let indicator = dir(a) * r;
    let bright = full && paint.cap.g() > 120;
    let line = if bright {
        RECESS
    } else {
        Color32::from_rgb(255, 250, 233)
    };
    painter.line_segment(
        [center + indicator * 0.16, center + indicator * 0.92],
        Stroke::new(if full { 3.1 } else { 2.2 }, line),
    );
    if !full {
        painter.circle_filled(center + dir(a) * 10.0, 1.65, paint.accent);
    }
}

pub fn draw_jack(painter: &Painter, center: Pos2, kind: PortKind, highlight: Option<Color32>) {
    if !painter.clip_rect().expand(JACK_R + 5.0).contains(center) {
        return;
    }
    let nut = (0..6)
        .map(|i| center + dir(i as f32 * std::f32::consts::PI / 3.0) * 12.6)
        .collect();
    painter.add(Shape::convex_polygon(
        nut,
        Color32::from_gray(181),
        Stroke::new(1.2, RECESS),
    ));
    painter.circle(center, 8.7, RECESS, (1.2, Color32::from_gray(83)));
    painter.circle(center, 7.1, Color32::from_gray(5), (2.2, kind_color(kind)));
    if let Some(c) = highlight {
        painter.circle_stroke(center, JACK_R + 3.0, Stroke::new(2.4, c));
    }
}

/// A light showing a control signal's level: blue when positive, red when
/// negative, brightest at ±1.
pub fn draw_led(painter: &Painter, center: Pos2, value: f32) {
    let lit = if value >= 0.0 {
        kind_color(PortKind::Control)
    } else {
        Color32::from_rgb(235, 87, 87)
    };
    let level = value.abs().min(1.0);
    let color = Color32::from_gray(39).lerp_to_gamma(lit, level);
    painter.circle_filled(center, 5.5, lit.gamma_multiply(level * 0.23));
    painter.circle(center, 3.5, color, (1.0, RECESS));
}

pub fn draw_label(painter: &Painter, pos: Pos2, text: &str, ink: Color32) {
    legend(
        painter,
        pos,
        text,
        CELL_W - 4.0,
        &[13.5, 12.0, 11.0, 10.0, 9.0],
        ink,
    );
}

fn switch_body(painter: &Painter, body: Rect, hot: bool) {
    let fill = if hot {
        Color32::from_rgb(48, 39, 34)
    } else {
        RECESS
    };
    let rim = if hot { AMBER } else { Color32::from_rgb(73, 78, 86) };
    painter.rect(body, 3.0, fill, (1.0, rim), StrokeKind::Inside);
}

pub fn draw_switch(painter: &Painter, rect: Rect, label: &str, value: &str, hot: bool, ink: Color32) {
    if !rect.intersects(painter.clip_rect()) {
        return;
    }
    legend(
        painter,
        pos2(rect.center().x, rect.top() + 7.0),
        label,
        rect.width() - 4.0,
        &[13.0, 11.0, 10.0, 9.0],
        ink,
    );
    let body = Rect::from_center_size(
        pos2(rect.center().x, rect.top() + 25.0),
        vec2(rect.width() - 6.0, 20.0),
    );
    switch_body(painter, body, hot);
    legend(
        painter,
        body.center(),
        value,
        body.width() - 5.0,
        &[13.0, 11.0, 10.0, 9.0],
        AMBER,
    );
}

/// A box naming something picked from a list, such as a device: the name,
/// cut to fit, and a mark showing that clicking opens the list.
pub fn draw_picker(painter: &Painter, rect: Rect, value: &str, hot: bool) {
    let body = rect.shrink2(vec2(0.0, 4.0));
    switch_body(painter, body, hot);
    let mut job =
        egui::text::LayoutJob::simple_singleline(value.to_owned(), FontId::proportional(13.0), AMBER);
    job.wrap = egui::text::TextWrapping::truncate_at_width(body.width() - 26.0);
    let galley = painter.layout_job(job);
    let at = pos2(body.left() + 8.0, body.center().y - galley.size().y / 2.0);
    painter.galley(at, galley, AMBER);
    let mark = pos2(body.right() - 10.0, body.center().y);
    painter.add(Shape::convex_polygon(
        vec![
            mark + vec2(-4.0, -2.0),
            mark + vec2(4.0, -2.0),
            mark + vec2(0.0, 3.0),
        ],
        AMBER,
        Stroke::NONE,
    ));
}

/// A patch cable hanging between two jacks.
pub fn draw_cable(painter: &Painter, a: Pos2, b: Pos2, color: Color32) {
    if color.a() == 0 {
        return;
    }
    let sag = (a.distance(b) * 0.35).clamp(25.0, 200.0);
    let points = [a, a + vec2(0.0, sag), b + vec2(0.0, sag), b];
    let stroke = |offset: f32, width: f32, tint: Color32| {
        painter.add(CubicBezierShape::from_points_stroke(
            points.map(|p| p + vec2(0.0, offset)),
            false,
            Color32::TRANSPARENT,
            Stroke::new(width, tint),
        ));
    };
    // Fade the lighting with the cable, so dimmed cords don't cover the controls.
    let shade = Color32::from_black_alpha(165).gamma_multiply_u8(color.a());
    let light = Color32::from_white_alpha(72).gamma_multiply_u8(color.a());
    stroke(1.2, 7.5, shade);
    stroke(0.0, 4.8, color);
    stroke(-1.0, 1.3, light);
    for end in [a, b] {
        painter.circle_filled(end, 7.0, color);
        painter.circle(end, 3.0, shade, (1.0, light));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legends_stay_legible_on_both_ends_of_every_finish() {
        fn light(c: Color32) -> f32 {
            let [r, g, b, _] = egui::Rgba::from(c).to_array();
            0.2126 * r + 0.7152 * g + 0.0722 * b
        }
        for m in dov_modules::all() {
            let paint = finish(&m.desc, false);
            let ink = light(paint.ink);
            for bg in [
                paint.face.lerp_to_gamma(Color32::WHITE, 0.045),
                paint.face.lerp_to_gamma(Color32::BLACK, 0.07),
            ] {
                let face = light(bg);
                let contrast = (ink.max(face) + 0.05) / (ink.min(face) + 0.05);
                assert!(contrast >= 4.5, "{}: {contrast}", m.desc.id);
            }
        }
    }

    #[test]
    fn built_in_panel_titles_fit_in_full() {
        let ctx = egui::Context::default();
        let builtins: Vec<_> = dov_modules::all()
            .into_iter()
            .filter(|m| m.origin == dov_modules::Origin::BuiltIn)
            .collect();
        let output = ctx.run_ui(egui::RawInput::default(), |ui| {
            for m in &builtins {
                let l = layout(&m.desc);
                let rect = Rect::from_min_size(Pos2::ZERO, l.size());
                draw_panel(ui.painter(), rect, &m.desc, &l, false, false, None);
            }
        });
        let mut count = 0;
        for s in &output.shapes {
            if let Shape::Text(t) = &s.shape {
                assert!(!t.galley.elided, "title clipped: {}", t.galley.text());
                count += 1;
            }
        }
        assert!(count >= builtins.len());
        output.drop_without_applying_deltas();
    }

    #[test]
    fn every_module_fits_its_row() {
        for m in dov_modules::all() {
            let l = layout(&m.desc);
            assert!(l.height <= ROW_H, "{} overflows: {}", m.desc.id, l.height);
            for p in &l.elements {
                assert!(p.cell.max.x <= l.hp as f32 * HP + 0.5, "{}", m.desc.id);
            }
        }
    }

    #[test]
    fn blend_modes_get_a_row_of_their_own() {
        let cell_of = |id: &str, param: &str| {
            let desc = &dov_modules::find(id).unwrap().desc;
            let k = desc.param_index(param).unwrap();
            let l = layout(desc);
            let placed = l
                .elements
                .iter()
                .find(|p| matches!(p.element, Element::Choice { param } if param == k));
            (
                placed.unwrap().cell,
                l.hp as f32 * HP,
                picks_from_list(&desc.params[k]),
            )
        };
        let (mode, width, listed) = cell_of("dov.blend", "mode");
        assert!(listed, "27 modes are picked from a list");
        assert!(
            mode.width() > width - 20.0,
            "across the panel: {mode:?} of {width}"
        );
        let (note, _, listed) = cell_of("dov.lfo", "div");
        assert!(listed, "so are 12 note values");
        assert_eq!(note.width(), CELL_W, "but short names keep a cell");
        let (_, _, listed) = cell_of("dov.movie", "loop");
        assert!(!listed, "a few options are clicked through");
    }

    #[test]
    fn knob_mapping_round_trips() {
        let lin = ParamDesc::knob("a", "A", -1.0, 1.0, 0.0);
        let exp = ParamDesc::knob("b", "B", 0.01, 20.0, 1.0).exp();
        for p in [lin, exp] {
            for n in [0.0, 0.25, 0.5, 1.0] {
                assert!((to_norm(&p, from_norm(&p, n)) - n).abs() < 1e-5);
            }
        }
    }
}
