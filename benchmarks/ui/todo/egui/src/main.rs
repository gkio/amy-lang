//! The todo app of examples/ui/todo.amy with egui. The first argument is how many tasks there are.
use eframe::egui::{self, Align, Align2, Color32, CornerRadius, FontId, Key, Layout, Rect, Response, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, pos2, vec2};

struct Todo {
    id: u64,
    title: String,
    label: String,
    done: bool,
}

struct Look {
    background: Color32,
    foreground: Color32,
    surface: Color32,
    muted: Color32,
    border: Color32,
    strong: Color32,
    second: Color32,
    third: Color32,
    accent: Color32,
    link: Color32,
    success: Color32,
    hover: Color32,
    tones: [Color32; 5],
}
const fn hex(n: u32) -> Color32 { Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8) }
const DARK: Look = Look {
    background: hex(0x0e0e0f), foreground: hex(0xebebeb), surface: hex(0x151516), muted: hex(0x1e1e1f), border: hex(0x252526), strong: hex(0x353536),
    second: hex(0xb5b5b5), third: hex(0x949494), accent: hex(0x297cef), link: hex(0x57a1ff), success: hex(0x59d878), hover: hex(0x1c1c1d),
    tones: [hex(0x2dd4bf), hex(0x82c3ee), hex(0xf0718f), hex(0xa99cf5), hex(0xf5c062)],
};
const LIGHT: Look = Look {
    background: hex(0xfcfcfc), foreground: hex(0x171717), surface: hex(0xffffff), muted: hex(0xf5f5f5), border: hex(0xebebeb), strong: hex(0xd8d8d8),
    second: hex(0x525252), third: hex(0x6a6a6a), accent: hex(0x0b65e0), link: hex(0x0b65e0), success: hex(0x15803d), hover: hex(0xf5f5f5),
    tones: [hex(0x0b766a), hex(0x1c6f9f), hex(0xb82c55), hex(0x6250b8), hex(0x9a6410)],
};
const LABELS: [&str; 4] = ["home", "work", "health", "design"];

struct App {
    todos: Vec<Todo>,
    next: u64,
    draft: String,
    show: usize,
    dark: bool,
    began: bool,
}

impl App {
    fn new(many: usize) -> Self {
        let few = [
            ("Water the plants", "home", false),
            ("Run five kilometers", "health", false),
            ("Pick new colors for the cover", "design", false),
            ("Draw everything with the GPU", "work", true),
            ("Style windows with real CSS", "work", true),
        ];
        let todos: Vec<Todo> = if many > 0 {
            (0..many).map(|i| Todo { id: i as u64, title: format!("Task {}", i + 1), label: LABELS[i % 4].into(), done: i % 3 == 0 }).collect()
        } else {
            few.iter().enumerate().map(|(i, each)| Todo { id: i as u64, title: each.0.into(), label: each.1.into(), done: each.2 }).collect()
        };
        Self { next: todos.len() as u64, todos, draft: String::new(), show: 0, dark: true, began: false }
    }

    fn add(&mut self) {
        let is_label = |word: &&str| word.starts_with('#') && word.len() > 1;
        let title = self.draft.split_whitespace().filter(|word| !is_label(word)).collect::<Vec<_>>().join(" ");
        if title.is_empty() {
            return;
        }
        let label = self.draft.split_whitespace().rfind(is_label).map(|word| word[1..].to_string()).unwrap_or_default();
        self.todos.insert(0, Todo { id: self.next, title, label, done: false });
        self.next += 1;
        self.draft.clear();
    }
}

fn tint(color: Color32, share: f32) -> Color32 { color.gamma_multiply(share) }
fn font(size: f32) -> FontId { FontId::proportional(size) }

fn button(ui: &mut Ui, label: &str, width: f32, height: f32, color: Color32, background: Color32, over: Color32, border: Color32, enabled: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), if enabled { Sense::click() } else { Sense::hover() });
    let share = if enabled { 1.0 } else { 0.52 };
    let hover = ui.ctx().animate_bool_with_time(response.id, response.hovered() && enabled, 0.14);
    ui.painter().rect(rect, CornerRadius::same(14), tint(background.lerp_to_gamma(over, hover), share), Stroke::new(1.0, border), StrokeKind::Inside);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, font(13.0), tint(color, share));
    response
}

/// Returns whether the task is to be removed.
fn row(ui: &mut Ui, todo: &mut Todo, look: &Look) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click());
    let over = ui.rect_contains_pointer(rect);
    let hover = ui.ctx().animate_bool_with_time(response.id, over, 0.18);
    let done = ui.ctx().animate_bool_with_time(response.id.with("done"), todo.done, 0.18);
    let painter = ui.painter();
    painter.rect_filled(rect, 14.0, tint(look.hover, hover));
    let mark = Rect::from_min_size(pos2(rect.left() + 12.0, rect.center().y - 9.0), vec2(18.0, 18.0));
    painter.rect(mark, 5.0, look.surface.lerp_to_gamma(look.accent, done), Stroke::new(1.0, if todo.done { look.accent } else { look.strong }), StrokeKind::Inside);
    if todo.done {
        let at = |x: f32, y: f32| mark.min + vec2(x, y);
        painter.line(vec![at(4.25, 9.25), at(7.25, 12.25), at(13.75, 5.75)], Stroke::new(1.75, tint(Color32::WHITE, done)));
    }
    let mut right = rect.right() - 12.0 - 38.0 * hover;
    if !todo.label.is_empty() {
        let tone = tint(look.tones[LABELS.iter().position(|label| *label == todo.label).unwrap_or(4)], if todo.done { 0.55 } else { 1.0 });
        let text = painter.layout_no_wrap(todo.label.clone(), font(12.0), tone);
        let badge = Rect::from_min_max(pos2(right - text.size().x - 18.0, rect.center().y - 11.0), pos2(right, rect.center().y + 11.0));
        painter.rect(badge, 11.0, tint(tone, 0.12), Stroke::new(1.0, tint(tone, 0.22)), StrokeKind::Inside);
        painter.galley(badge.center() - text.size() / 2.0, text, tone);
        right = badge.left() - 11.0;
    }
    let left = mark.right() + 11.0;
    let color = if todo.done { look.third } else { look.foreground };
    let mut job = egui::text::LayoutJob::simple_singleline(todo.title.clone(), font(14.0), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(right - left);
    if todo.done {
        job.sections[0].format.strikethrough = Stroke::new(1.0, color);
    }
    let title = ui.painter().layout_job(job);
    ui.painter().galley(pos2(left, rect.center().y - title.size().y / 2.0), title, color);
    let mut remove = false;
    if over {
        let cross = Rect::from_min_size(pos2(rect.right() - 50.0, rect.top() + 4.0), vec2(38.0, 38.0));
        ui.painter().text(cross.center(), Align2::CENTER_CENTER, "✕", font(13.0), tint(look.second, hover));
        remove = ui.interact(cross, response.id.with("remove"), Sense::click()).clicked();
    }
    if response.clicked() && !remove {
        todo.done = !todo.done;
    }
    remove
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        if ui.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, Key::D)) {
            self.dark = !self.dark;
        }
        let look = if self.dark { &DARK } else { &LIGHT };
        ui.ctx().set_theme(if self.dark { egui::Theme::Dark } else { egui::Theme::Light });
        egui::Frame::new().fill(look.background).inner_margin(24.0).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 16.0);
            let all = self.todos.len();
            let done = self.todos.iter().filter(|todo| todo.done).count();
            let share = if all == 0 { 0 } else { done * 100 / all };
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(RichText::new("Today").size(22.0).strong().color(look.foreground));
                    let left = match all - done { 0 => "Everything is done.".into(), 1 => "1 task to go".into(), n => format!("{n} tasks to go") };
                    ui.label(RichText::new(left).size(13.0).color(look.third));
                });
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    if button(ui, "◑", 38.0, 38.0, look.second, look.surface, look.hover, look.border, true).clicked() {
                        self.dark = !self.dark;
                    }
                });
            });
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width() - 119.0, 38.0), Sense::hover());
                let id = ui.id().with("draft");
                let writes = ui.memory(|memory| memory.has_focus(id));
                ui.painter().rect(rect, 14.0, look.surface, Stroke::new(1.0, if writes { look.accent } else { look.strong }), StrokeKind::Inside);
                let edit = TextEdit::singleline(&mut self.draft).id(id).frame(egui::Frame::NONE).font(font(13.0)).text_color(look.foreground).hint_text(RichText::new("Add a task, #home").color(look.third)).vertical_align(Align::Center);
                let response = ui.put(rect.shrink2(vec2(12.0, 8.0)), edit);
                if !self.began {
                    self.began = true;
                    response.request_focus();
                }
                let entered = response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
                let can_add = !self.draft.trim().is_empty();
                if button(ui, "+  Add task", 111.0, 38.0, Color32::WHITE, look.accent, look.link, Color32::TRANSPARENT, can_add).clicked() || entered {
                    self.add();
                    response.request_focus();
                }
            });
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Progress").size(13.0).color(look.second));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new(format!("{share}%")).size(13.0).color(look.second)));
                });
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
                let width = rect.width() * ui.ctx().animate_value_with_time(ui.id().with("share"), share as f32 / 100.0, 0.36);
                ui.painter().rect_filled(rect, 3.0, look.border);
                ui.painter().rect_filled(Rect::from_min_size(rect.min, vec2(width, 6.0)), 3.0, if share == 100 { look.success } else { look.accent });
            });
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
            ui.painter().rect(rect, 14.0, look.muted, Stroke::new(1.0, look.border), StrokeKind::Inside);
            let part = (rect.width() - 8.0) / 3.0;
            let at = ui.ctx().animate_value_with_time(ui.id().with("show"), self.show as f32, 0.24);
            let place = |at: f32| Rect::from_min_size(pos2(rect.left() + 4.0 + part * at, rect.top() + 4.0), vec2(part, 30.0));
            ui.painter().rect(place(at), 10.0, look.surface, Stroke::new(1.0, look.border), StrokeKind::Inside);
            for (i, name) in ["All", "Active", "Done"].into_iter().enumerate() {
                ui.painter().text(place(i as f32).center(), Align2::CENTER_CENTER, name, font(13.0), if self.show == i { look.link } else { look.third });
                if ui.interact(place(i as f32), ui.id().with(name), Sense::click()).clicked() {
                    self.show = i;
                }
            }
            let shown: Vec<usize> = (0..all).filter(|&i| self.show == 0 || (self.show == 2) == self.todos[i].done).collect();
            let height = ui.available_height() - 48.0;
            egui::Frame::new().fill(look.surface).stroke(Stroke::new(1.0, look.border)).corner_radius(20.0).inner_margin(6.0).show(ui, |ui| {
                ui.set_min_size(vec2(ui.available_width(), height - 14.0));
                ui.spacing_mut().item_spacing.y = 0.0;
                if shown.is_empty() {
                    let (title, more) = if self.show == 2 { ("Nothing done yet", "Finish a task and it shows up here.") } else { ("All clear", "Add a task above to get going.") };
                    ui.vertical_centered(|ui| {
                        ui.add_space(height / 2.0 - 30.0);
                        ui.label(RichText::new(title).size(14.0).color(look.foreground));
                        ui.label(RichText::new(more).size(13.0).color(look.second));
                    });
                }
                ScrollArea::vertical().max_height(height - 14.0).auto_shrink(false).show_rows(ui, 46.0, shown.len(), |ui, range| {
                    let mut gone = None;
                    for i in range {
                        ui.push_id(self.todos[shown[i]].id, |ui| {
                            if row(ui, &mut self.todos[shown[i]], look) {
                                gone = Some(shown[i]);
                            }
                        });
                    }
                    if let Some(gone) = gone {
                        self.todos.remove(gone);
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                for key in ["⌘", "D"] {
                    let (rect, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                    ui.painter().rect(rect, 8.0, look.muted, Stroke::new(1.0, look.strong), StrokeKind::Inside);
                    ui.painter().text(rect.center(), Align2::CENTER_CENTER, key, font(12.0), look.second);
                }
                ui.label(RichText::new(" theme").size(13.0).color(look.third));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if button(ui, "Clear done", 91.0, 32.0, look.second, Color32::TRANSPARENT, look.hover, Color32::TRANSPARENT, done > 0).clicked() {
                        self.todos.retain(|todo| !todo.done);
                    }
                });
            });
        });
    }
}

fn main() -> eframe::Result {
    let many = std::env::args().nth(1).and_then(|many| many.parse().ok()).unwrap_or(0);
    let options = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_inner_size([440.0, 660.0]), ..Default::default() };
    eframe::run_native("Todo", options, Box::new(move |_| Ok(Box::new(App::new(many)))))
}
