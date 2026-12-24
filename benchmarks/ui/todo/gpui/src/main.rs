//! The todo app of examples/ui/todo.amy with GPUI and GPUI Kit. The first argument is how many tasks there are.
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::time::Duration;

struct Todo {
    id: u64,
    title: SharedString,
    label: SharedString,
    done: bool,
}

#[derive(Clone, Copy)]
struct Look {
    background: u32,
    foreground: u32,
    surface: u32,
    muted: u32,
    border: u32,
    strong: u32,
    second: u32,
    third: u32,
    accent: u32,
    link: u32,
    success: u32,
    hover: u32,
    tones: [u32; 5],
}
const DARK: Look = Look {
    background: 0x0e0e0f, foreground: 0xebebeb, surface: 0x151516, muted: 0x1e1e1f, border: 0x252526, strong: 0x353536, second: 0xb5b5b5,
    third: 0x949494, accent: 0x297cef, link: 0x57a1ff, success: 0x59d878, hover: 0x1c1c1d, tones: [0x2dd4bf, 0x82c3ee, 0xf0718f, 0xa99cf5, 0xf5c062],
};
const LIGHT: Look = Look {
    background: 0xfcfcfc, foreground: 0x171717, surface: 0xffffff, muted: 0xf5f5f5, border: 0xebebeb, strong: 0xd8d8d8, second: 0x525252,
    third: 0x6a6a6a, accent: 0x0b65e0, link: 0x0b65e0, success: 0x15803d, hover: 0xf5f5f5, tones: [0x0b766a, 0x1c6f9f, 0xb82c55, 0x6250b8, 0x9a6410],
};
const LABELS: [&str; 4] = ["home", "work", "health", "design"];

struct TodoApp {
    todos: Vec<Todo>,
    next: u64,
    show: usize,
    dark: bool,
    draft: Entity<InputState>,
    focus: FocusHandle,
    _changes: Subscription,
}

actions!(todo, [Turn]);

impl TodoApp {
    fn new(many: usize, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let draft = cx.new(|cx| InputState::new(window, cx).placeholder("Add a task, #home"));
        draft.update(cx, |draft, cx| draft.focus(window, cx));
        let _changes = cx.subscribe_in(&draft, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => this.add(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        let few = [
            ("Water the plants", "home", false),
            ("Run five kilometers", "health", false),
            ("Pick new colors for the cover", "design", false),
            ("Draw everything with the GPU", "work", true),
            ("Style windows with real CSS", "work", true),
        ];
        let todos: Vec<Todo> = if many > 0 {
            (0..many).map(|i| Todo { id: i as u64, title: format!("Task {}", i + 1).into(), label: LABELS[i % 4].into(), done: i % 3 == 0 }).collect()
        } else {
            few.iter().enumerate().map(|(i, each)| Todo { id: i as u64, title: each.0.into(), label: each.1.into(), done: each.2 }).collect()
        };
        Self { next: todos.len() as u64, todos, show: 0, dark: true, draft, focus: cx.focus_handle(), _changes }
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let draft = self.draft.read(cx).value();
        let is_label = |word: &&str| word.starts_with('#') && word.len() > 1;
        let title = draft.split_whitespace().filter(|word| !is_label(word)).collect::<Vec<_>>().join(" ");
        if title.is_empty() {
            return;
        }
        let label = draft.split_whitespace().rfind(is_label).map(|word| word[1..].to_string()).unwrap_or_default();
        self.todos.insert(0, Todo { id: self.next, title: title.into(), label: label.into(), done: false });
        self.next += 1;
        self.draft.update(cx, |draft, cx| draft.set_value("", window, cx));
        cx.notify();
    }

    fn turn(&mut self, _: &Turn, window: &mut Window, cx: &mut Context<Self>) {
        self.dark = !self.dark;
        Theme::change(if self.dark { ThemeMode::Dark } else { ThemeMode::Light }, Some(window), cx);
        cx.notify();
    }

    fn button(&self, id: &'static str, color: u32, background: Option<u32>, over: u32) -> Stateful<Div> {
        div().id(id).flex().flex_none().items_center().justify_center().gap_2().h(px(38.)).px_4().rounded(px(14.)).border_1().border_color(transparent_black())
            .font_weight(FontWeight::MEDIUM).text_color(rgb(color)).when_some(background, |this, color| this.bg(rgb(color)))
            .hover(move |style| style.bg(rgb(over))).cursor_pointer()
    }

    fn row(&self, at: usize, look: Look, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let todo = &self.todos[at];
        let id = todo.id;
        let tone = look.tones[LABELS.iter().position(|label| *label == todo.label.as_ref()).unwrap_or(4)];
        let group = SharedString::from(format!("row{id}"));
        div().id(("row", id)).group(group.clone()).w_full().flex().items_center().gap(px(11.)).h(px(46.)).px_3().rounded(px(14.)).hover(move |style| style.bg(rgb(look.hover))).cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(todo) = this.todos.iter_mut().find(|todo| todo.id == id) {
                    todo.done = !todo.done;
                    cx.notify();
                }
            }))
            .child(
                div().flex_none().size(px(18.)).rounded(px(5.)).border_1().flex().items_center().justify_center()
                    .border_color(rgb(if todo.done { look.accent } else { look.strong })).bg(rgb(if todo.done { look.accent } else { look.surface }))
                    .when(todo.done, |this| this.child(tick(cx.entity_id().as_u64() ^ id))),
            )
            .child(
                div().flex_1().min_w_0().truncate().text_size(px(14.)).font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(if todo.done { look.third } else { look.foreground })).when(todo.done, |this| this.line_through()).child(todo.title.clone()),
            )
            .when(!todo.label.is_empty(), |this| {
                this.child(
                    div().flex().flex_none().items_center().h(px(22.)).px_2().rounded_full().border_1().border_color(rgba(tone << 8 | 0x38)).bg(rgba(tone << 8 | 0x1f))
                        .text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(rgb(tone)).when(todo.done, |this| this.opacity(0.55)).child(todo.label.clone()),
                )
            })
            .child(
                div().id("remove").flex_none().flex().items_center().justify_center().w(px(0.)).h(px(38.)).ml(px(-11.)).overflow_hidden().opacity(0.).rounded(px(14.))
                    .group_hover(group, |style| style.w(px(38.)).opacity(1.)).text_color(rgb(look.second)).child("✕")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.todos.retain(|todo| todo.id != id);
                        cx.stop_propagation();
                        cx.notify();
                    })),
            )
    }
}

fn tick(id: u64) -> impl IntoElement {
    canvas(|_, _, _| {}, |bounds, _, window, _| {
        let mut path = PathBuilder::stroke(px(1.75));
        let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
        path.move_to(at(3.25, 8.25));
        path.line_to(at(6.25, 11.25));
        path.line_to(at(12.75, 4.75));
        if let Ok(path) = path.build() {
            window.paint_path(path, rgb(0xffffff));
        }
    })
    .size_full()
    .with_animation(("tick", id), Animation::new(Duration::from_millis(180)), |this, share| this.opacity(share))
}

impl Render for TodoApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = if self.dark { DARK } else { LIGHT };
        let all = self.todos.len();
        let done = self.todos.iter().filter(|todo| todo.done).count();
        let share = if all == 0 { 0 } else { done * 100 / all };
        let can_add = !self.draft.read(cx).value().trim().is_empty();
        let shown: Vec<usize> = (0..all).filter(|&i| self.show == 0 || (self.show == 2) == self.todos[i].done).collect();
        let writes = self.draft.focus_handle(cx).is_focused(window);
        let count = shown.len();
        div().track_focus(&self.focus).on_action(cx.listener(Self::turn)).size_full().flex().flex_col().gap_4().p_6().bg(rgb(look.background)).text_color(rgb(look.foreground)).text_size(px(13.))
            .child(
                div().flex().justify_between().items_start()
                    .child(
                        div().flex().flex_col().gap(px(2.)).child(div().text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).line_height(px(27.5)).child("Today")).child(
                            div().text_color(rgb(look.third)).child(match all - done { 0 => "Everything is done.".to_string(), 1 => "1 task to go".into(), n => format!("{n} tasks to go") }),
                        ),
                    )
                    .child(self.button("theme", look.second, Some(look.surface), look.hover).w(px(38.)).px_0().border_color(rgb(look.border)).child("◑").on_click(cx.listener(|this, _, window, cx| this.turn(&Turn, window, cx)))),
            )
            .child(
                div().flex().gap_2()
                    .child(
                        div().flex_1().h(px(38.)).flex().items_center().px_1().rounded(px(14.)).border_1().border_color(rgb(if writes { look.accent } else { look.strong })).bg(rgb(look.surface))
                            .child(Input::new(&self.draft).appearance(false)),
                    )
                    .child(
                        self.button("add", 0xffffff, Some(look.accent), look.link).when(!can_add, |this| this.opacity(0.52)).child("+").child("Add task")
                            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx))),
                    ),
            )
            .child(
                div().flex().flex_col().gap_2()
                    .child(div().flex().justify_between().text_color(rgb(look.second)).child("Progress").child(format!("{share}%")))
                    .child(
                        div().h(px(6.)).rounded_full().overflow_hidden().bg(rgb(look.border))
                            .child(div().h_full().rounded_full().w(relative(share as f32 / 100.)).bg(rgb(if share == 100 { look.success } else { look.accent }))),
                    ),
            )
            .child(
                div().flex().p(px(3.)).rounded(px(14.)).border_1().border_color(rgb(look.border)).bg(rgb(look.muted)).children(["All", "Active", "Done"].into_iter().enumerate().map(|(i, name)| {
                    let on = self.show == i;
                    div().id(name).flex_1().h(px(30.)).flex().items_center().justify_center().rounded(px(10.)).border_1().border_color(if on { rgb(look.border).into() } else { transparent_black() })
                        .when(on, |this| this.bg(rgb(look.surface))).font_weight(FontWeight::MEDIUM).text_color(rgb(if on { look.link } else { look.third })).cursor_pointer().child(name)
                        .on_click(cx.listener(move |this, _, _, cx| { this.show = i; cx.notify(); }))
                })),
            )
            .child(
                div().flex_1().min_h_0().p(px(6.)).rounded(px(20.)).border_1().border_color(rgb(look.border)).bg(rgb(look.surface)).overflow_hidden().child(if count > 0 {
                    uniform_list("list", count, cx.processor(move |this, range: std::ops::Range<usize>, _, cx| range.map(|i| this.row(shown[i], look, cx)).collect::<Vec<_>>())).size_full().into_any_element()
                } else {
                    let (title, more) = if self.show == 2 { ("Nothing done yet", "Finish a task and it shows up here.") } else { ("All clear", "Add a task above to get going.") };
                    div().size_full().flex().flex_col().items_center().justify_center().gap_1().child(div().text_size(px(14.)).font_weight(FontWeight::MEDIUM).child(title))
                        .child(div().text_color(rgb(look.second)).child(more)).into_any_element()
                }),
            )
            .child(
                div().flex().justify_between().items_center()
                    .child(
                        div().flex().items_center().gap(px(3.))
                            .children(["⌘", "D"].map(|key| {
                                div().size(px(22.)).flex().items_center().justify_center().rounded(px(8.)).border_1().border_color(rgb(look.strong)).bg(rgb(look.muted)).text_size(px(12.)).text_color(rgb(look.second)).child(key)
                            }))
                            .child(div().ml(px(5.)).text_color(rgb(look.third)).child("theme")),
                    )
                    .child(self.button("clear", look.second, None, look.hover).h(px(32.)).px_3().when(done == 0, |this| this.opacity(0.52)).child("Clear done").on_click(cx.listener(|this, _, _, cx| {
                        this.todos.retain(|todo| !todo.done);
                        cx.notify();
                    }))),
            )
    }
}

fn main() {
    let many = std::env::args().nth(1).and_then(|many| many.parse().ok()).unwrap_or(0);
    gpui_kit::application().run(move |cx| {
        gpui_kit::init(cx);
        cx.bind_keys([KeyBinding::new("cmd-d", Turn, None)]);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let bounds = Bounds::centered(None, size(px(440.), px(660.)), cx);
        let options = WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), titlebar: Some(TitlebarOptions { title: Some("Todo".into()), ..Default::default() }), ..Default::default() };
        gpui_kit::open_window(options, cx, move |window, cx| {
            Theme::change(ThemeMode::Dark, Some(window), cx);
            cx.new(|cx| TodoApp::new(many, window, cx))
        })
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
