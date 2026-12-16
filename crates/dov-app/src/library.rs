//! Search and browse the live module registry without losing the insertion point.

use dov_core::Category;
use dov_modules::{ModuleType, Origin};
use egui::{Align, Align2, Button, Color32, FontId, Id, Key, Layout, Modifiers, Rect, RichText, Ui, vec2};

use crate::panel::category_color;
use crate::theme::{ACCENT, BG, LINE, MUTED, RAISED, SURFACE, TEXT};

type Module = &'static ModuleType;
type Position = (i32, i32);

#[derive(Default)]
pub struct Library {
    open: bool,
    opening: bool,
    at: Option<Position>,
    query: String,
    category: Option<Category>,
    selected: usize,
    drag: Option<Module>,
}

impl Library {
    pub fn open(&mut self, at: Option<Position>) {
        *self = Self {
            open: true,
            opening: true,
            at,
            ..Default::default()
        };
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// A dragged result belongs to the rack until release or cancellation.
    pub fn take_drag(&mut self) -> Option<Module> {
        self.drag.take()
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Option<(Module, Option<Position>)> {
        if !self.open {
            return None;
        }
        let frame = egui::Frame::popup(&ctx.global_style())
            .fill(SURFACE)
            .stroke((1.0, LINE))
            .corner_radius(10)
            .inner_margin(16);
        let modal = egui::Modal::new(Id::unique("module library"))
            .frame(frame)
            .backdrop_color(Color32::from_black_alpha(145))
            .show(ctx, |ui| self.contents(ui));
        if modal.should_close() {
            self.drag = None;
            self.open = false;
            return None;
        }
        if self.drag.is_some() {
            self.open = false;
            ctx.request_repaint();
            return None;
        }
        let module = modal.inner?;
        self.open = false;
        Some((module, self.at))
    }

    fn contents(&mut self, ui: &mut Ui) -> Option<Module> {
        let screen = ui.ctx().content_rect().size();
        let width = (screen.x - 64.0).clamp(245.0, 728.0);
        let compact = width < 540.0;
        let height = (screen.y - if compact { 184.0 } else { 146.0 }).clamp(64.0, 384.0);
        ui.set_width(width);
        ui.spacing_mut().item_spacing = vec2(12.0, 10.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Module library").size(20.0).strong().color(TEXT));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(Button::new("Close").shortcut_text("Esc")).clicked() {
                    ui.close();
                }
                if !compact {
                    ui.label(RichText::new("↑ ↓ Browse  ·  Enter to add  ·  Drag to place").color(MUTED));
                }
            });
        });

        // Consume list navigation before TextEdit moves the search caret.
        // Enter on another control (like Clear) must not also add a module.
        let id = ui.make_persistent_id("query");
        let (advance, activate) = if ui.memory(|m| m.has_focus(id)) {
            ui.input_mut(|i| {
                let down = i.count_and_consume_key(Modifiers::NONE, Key::ArrowDown);
                let up = i.count_and_consume_key(Modifiers::NONE, Key::ArrowUp);
                (
                    down as isize - up as isize,
                    i.consume_key(Modifiers::NONE, Key::Enter),
                )
            })
        } else {
            (0, false)
        };
        let (search, mut reset) = self.search(ui, id, width, compact);
        let mut hits = search_modules(&self.query);
        let previous = self.category;
        if compact {
            egui::ComboBox::from_id_salt("filter")
                .width(width)
                .selected_text(filter_label(self.category))
                .show_ui(ui, |ui| self.filters(ui, &hits));
        }
        ui.horizontal_top(|ui| {
            if !compact {
                ui.allocate_ui_with_layout(vec2(184.0, height), Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    egui::ScrollArea::vertical()
                        .id_salt("categories")
                        .max_height(height)
                        .show(ui, |ui| self.filters(ui, &hits));
                });
            }
            if previous != self.category {
                search.request_focus();
                reset = true;
            }
            if let Some(category) = self.category {
                hits.retain(|m| m.desc.category == category);
            }
            if reset {
                self.selected = 0;
            }
            self.selected = self
                .selected
                .saturating_add_signed(advance)
                .min(hits.len().saturating_sub(1));
            let clicked = ui
                .allocate_ui_with_layout(
                    vec2(ui.available_width(), height),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_min_height(height);
                        self.results(ui, &hits, &search, reset || advance != 0, height)
                    },
                )
                .inner;
            if activate {
                hits.get(self.selected).copied()
            } else {
                clicked
            }
        })
        .inner
    }

    fn search(&mut self, ui: &mut Ui, id: Id, width: f32, compact: bool) -> (egui::Response, bool) {
        let opening = std::mem::take(&mut self.opening);
        let mut reset = opening;
        let search = ui
            .horizontal(|ui| {
                let clear = !self.query.is_empty();
                let hint = if compact {
                    "Search modules"
                } else {
                    "Search by name, ID or description"
                };
                let edit = egui::TextEdit::singleline(&mut self.query)
                    .id(id)
                    .hint_text(hint)
                    .return_key(None)
                    .font(FontId::proportional(16.0))
                    .background_color(BG)
                    .margin(egui::Margin::symmetric(11, 8))
                    .desired_width(f32::INFINITY);
                let field = ui.add_sized([width - if clear { 70.0 } else { 0.0 }, 36.0], edit);
                if opening {
                    field.request_focus();
                }
                if clear && ui.button("Clear").clicked() {
                    self.query.clear();
                    reset = true;
                    field.request_focus();
                }
                field
            })
            .inner;
        reset |= search.changed();
        (search, reset)
    }

    fn results(
        &mut self,
        ui: &mut Ui,
        hits: &[Module],
        search: &egui::Response,
        reveal: bool,
        height: f32,
    ) -> Option<Module> {
        if hits.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space((height / 2.0 - 32.0).max(0.0));
                ui.strong("No matching modules");
                if ui.button("Reset filters").clicked() {
                    self.category = None;
                    self.query.clear();
                    self.selected = 0;
                    search.request_focus();
                }
            });
            return None;
        }
        let mut choice = None;
        ui.spacing_mut().item_spacing.y = 2.0;
        egui::ScrollArea::vertical()
            .id_salt("modules")
            .max_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (i, &module) in hits.iter().enumerate() {
                    let selected = self.selected == i;
                    let row = module_row(ui, module, selected);
                    if selected && reveal {
                        row.scroll_to_me(None);
                    }
                    if row.drag_started_by(egui::PointerButton::Primary) {
                        self.drag = Some(module);
                    } else if row.clicked() {
                        choice = Some(module);
                    }
                }
            });
        choice
    }

    fn filters(&mut self, ui: &mut Ui, hits: &[Module]) {
        for category in std::iter::once(None).chain(Category::ALL.map(Some)) {
            let count = hits
                .iter()
                .filter(|m| category.is_none_or(|c| c == m.desc.category))
                .count();
            let label = RichText::new(filter_label(category)).color(category.map_or(TEXT, category_color));
            let button = Button::selectable(self.category == category, label)
                .right_text(RichText::new(count.to_string()).monospace().color(MUTED))
                .min_size(vec2(ui.available_width(), 36.0));
            if ui.add(button).clicked() {
                self.category = category;
            }
        }
    }
}

fn filter_label(category: Option<Category>) -> &'static str {
    category.map_or("All modules", Category::name)
}

/// Keep the registry's curated order within a rank. All search terms must
/// match, but the words can appear in any order and in different fields.
fn search_modules(query: &str) -> Vec<Module> {
    let modules = dov_modules::all();
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return modules;
    }
    let mut ranked = Vec::new();
    for module in modules {
        let d = &module.desc;
        let name = d.name.to_lowercase();
        let id = d.id.to_lowercase();
        let rank = if name == query || id == query {
            0
        } else if name.starts_with(&query) || id.starts_with(&query) {
            1
        } else if query
            .split_whitespace()
            .all(|word| name.contains(word) || id.contains(word))
        {
            2
        } else {
            let description = d.description.to_lowercase();
            if !query
                .split_whitespace()
                .all(|word| name.contains(word) || id.contains(word) || description.contains(word))
            {
                continue;
            }
            3
        };
        ranked.push((rank, module));
    }
    ranked.sort_by_key(|(rank, _)| *rank);
    ranked.into_iter().map(|(_, module)| module).collect()
}

fn module_row_id(id: &str) -> Id {
    Id::unique(("library module", id))
}

fn module_row(ui: &mut Ui, module: Module, selected: bool) -> egui::Response {
    let d = &module.desc;
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 53.0));
    let row = ui
        .interact(rect, module_row_id(d.id), egui::Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::Grab);
    row.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, d.name));
    if !ui.is_rect_visible(rect) {
        return row;
    }
    let p = ui.painter();
    let color = category_color(d.category);
    if row.hovered() || row.has_focus() || selected {
        let fill = if selected {
            SURFACE.lerp_to_gamma(ACCENT, 0.13)
        } else {
            RAISED
        };
        p.rect_filled(rect, 5.0, fill);
    }
    if row.has_focus() || selected {
        p.rect_stroke(rect, 5.0, (1.0, ACCENT), egui::StrokeKind::Inside);
    }
    p.rect_filled(
        Rect::from_min_size(rect.min + vec2(9.0, 10.0), vec2(3.0, 33.0)),
        1.5,
        color,
    );
    let bounds = rect.shrink2(vec2(19.0, 7.0));
    let name = match module.origin {
        Origin::File { .. } => format!("{}  ·  {}", d.name, d.id),
        _ => d.name.to_owned(),
    };
    let mut width = bounds.width();
    if width > 280.0 {
        let tag = p.text(
            bounds.right_top(),
            Align2::RIGHT_TOP,
            d.category.name(),
            FontId::proportional(12.0),
            color,
        );
        width -= tag.width() + 12.0;
    }
    let line = |pos, text, size, width, color| {
        let mut job = egui::text::LayoutJob::simple_singleline(text, FontId::proportional(size), color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(width);
        p.galley(pos, p.layout_job(job), color);
    };
    line(bounds.min, name, 16.0, width, TEXT);
    line(
        bounds.min + vec2(0.0, 21.0),
        d.description.to_owned(),
        13.0,
        bounds.width(),
        MUTED,
    );
    row.on_hover_ui(|ui| {
        ui.set_max_width(350.0);
        ui.strong(d.name);
        ui.label(d.description);
        ui.weak(d.id);
        ui.weak("Click to add or drag onto the rack");
        if let Origin::File { path, package } = &module.origin {
            if let Some(package) = package {
                ui.weak(format!("{} {}", package.id, package.version));
            }
            ui.weak(path.display().to_string());
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Pos2, RawInput, Vec2};

    #[test]
    fn lookup_prefers_names_and_ids_and_matches_words_across_fields() {
        let _guard = crate::test_lock();
        assert_eq!(search_modules("  caMERA  ")[0].desc.name, "Camera");
        assert_eq!(search_modules("DOV.CHROMAKEY")[0].desc.name, "Chroma Key");
        assert_eq!(search_modules("oscillator vco")[0].desc.name, "VCO");
        assert!(search_modules("vco nonexistentterm").is_empty());
        assert_eq!(search_modules("  ").len(), dov_modules::all().len());
    }

    fn key(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    fn frame(
        ctx: &egui::Context,
        library: &mut Library,
        size: Vec2,
        events: Vec<Event>,
    ) -> Option<(Module, Option<Position>)> {
        let mut selection = None;
        ctx.run_ui(
            RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                ..Default::default()
            },
            |_| {
                if let Some(pick) = library.show(ctx) {
                    selection = Some(pick);
                }
            },
        )
        .drop_without_applying_deltas();
        selection
    }

    #[test]
    fn a_result_can_be_clicked_at_the_insertion_point_or_dragged_onto_the_rack() {
        let _guard = crate::test_lock();
        let at = Some((2, 37));
        for size in [vec2(1200.0, 800.0), vec2(440.0, 380.0)] {
            for drag in [false, true] {
                let ctx = egui::Context::default();
                crate::theme::install(&ctx);
                let mut library = Library::default();
                library.open(at);
                // Let the modal measure itself and settle in the center.
                for _ in 0..3 {
                    frame(&ctx, &mut library, size, vec![]);
                }
                let id = search_modules("")[0].desc.id;
                let start = ctx.read_response(module_row_id(id)).unwrap().rect.center();
                let button = |pos, pressed| Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                };
                frame(&ctx, &mut library, size, vec![Event::PointerMoved(start)]);
                assert!(frame(&ctx, &mut library, size, vec![button(start, true)]).is_none());
                assert!(library.take_drag().is_none());
                if drag {
                    let end = egui::pos2(8.0, start.y);
                    assert!(frame(&ctx, &mut library, size, vec![Event::PointerMoved(end)]).is_none());
                    assert!(!library.is_open());
                    assert_eq!(library.take_drag().unwrap().desc.id, id);
                    assert!(frame(&ctx, &mut library, size, vec![button(end, false)]).is_none());
                } else {
                    let (picked, requested) =
                        frame(&ctx, &mut library, size, vec![button(start, false)]).unwrap();
                    assert_eq!(picked.desc.id, id);
                    assert_eq!(requested, at);
                }
                assert!(!library.is_open());
                assert!(library.take_drag().is_none());
            }
        }
    }

    #[test]
    fn keyboard_selection_keeps_the_requested_position_at_both_widths() {
        let _guard = crate::test_lock();
        for size in [vec2(1200.0, 800.0), vec2(440.0, 380.0)] {
            let ctx = egui::Context::default();
            crate::theme::install(&ctx);
            let mut library = Library::default();
            library.open(Some((2, 37)));
            frame(&ctx, &mut library, size, vec![]);
            frame(&ctx, &mut library, size, vec![Event::Text("mid".into())]);
            frame(&ctx, &mut library, size, vec![key(Key::ArrowUp)]);
            frame(&ctx, &mut library, size, vec![Event::Text("i".into())]);
            assert_eq!(library.query, "midi");
            frame(&ctx, &mut library, size, vec![key(Key::ArrowDown)]);
            let (ty, at) = frame(&ctx, &mut library, size, vec![key(Key::Enter)]).unwrap();
            assert_eq!(ty.desc.id, search_modules("midi")[1].desc.id);
            assert_eq!(at, Some((2, 37)));
            assert!(!library.is_open());
        }
    }

    #[test]
    fn enter_on_empty_results_does_nothing_and_escape_cancels() {
        let _guard = crate::test_lock();
        let ctx = egui::Context::default();
        let size = vec2(1100.0, 720.0);
        let mut library = Library::default();
        library.open(None);
        frame(&ctx, &mut library, size, vec![]);
        frame(
            &ctx,
            &mut library,
            size,
            vec![Event::Text("nonexistentterm".into())],
        );
        assert!(frame(&ctx, &mut library, size, vec![key(Key::Enter)]).is_none());
        assert!(library.is_open());
        assert!(frame(&ctx, &mut library, size, vec![key(Key::Escape)]).is_none());
        assert!(!library.is_open());
    }
}
