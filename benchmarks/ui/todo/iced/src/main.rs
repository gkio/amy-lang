//! The todo app of examples/ui/todo.amy with Iced. The first argument is how many tasks there are.
use iced::border::rounded;
use iced::widget::{button, column, container, hover, keyed_column, operation, progress_bar, rich_text, row, scrollable, space, span, text, text_input};
use iced::{Center, Color, Element, Fill, Font, Subscription, Task, color, font, keyboard};

struct Todo {
    id: u64,
    title: String,
    label: String,
    done: bool,
}

#[derive(Clone, Copy)]
struct Look {
    background: Color,
    foreground: Color,
    surface: Color,
    muted: Color,
    border: Color,
    strong: Color,
    second: Color,
    third: Color,
    accent: Color,
    link: Color,
    success: Color,
    hover: Color,
    tones: [Color; 5],
}
const DARK: Look = Look {
    background: color!(0x0e0e0f), foreground: color!(0xebebeb), surface: color!(0x151516), muted: color!(0x1e1e1f), border: color!(0x252526), strong: color!(0x353536),
    second: color!(0xb5b5b5), third: color!(0x949494), accent: color!(0x297cef), link: color!(0x57a1ff), success: color!(0x59d878), hover: color!(0x1c1c1d),
    tones: [color!(0x2dd4bf), color!(0x82c3ee), color!(0xf0718f), color!(0xa99cf5), color!(0xf5c062)],
};
const LIGHT: Look = Look {
    background: color!(0xfcfcfc), foreground: color!(0x171717), surface: color!(0xffffff), muted: color!(0xf5f5f5), border: color!(0xebebeb), strong: color!(0xd8d8d8),
    second: color!(0x525252), third: color!(0x6a6a6a), accent: color!(0x0b65e0), link: color!(0x0b65e0), success: color!(0x15803d), hover: color!(0xf5f5f5),
    tones: [color!(0x0b766a), color!(0x1c6f9f), color!(0xb82c55), color!(0x6250b8), color!(0x9a6410)],
};
const LABELS: [&str; 4] = ["home", "work", "health", "design"];
const VIEWS: [&str; 3] = ["All", "Active", "Done"];
const MEDIUM: Font = Font { weight: font::Weight::Medium, ..Font::DEFAULT };

struct App {
    todos: Vec<Todo>,
    next: u64,
    draft: String,
    show: usize,
    dark: bool,
}

#[derive(Debug, Clone)]
enum Message {
    Write(String),
    Add,
    Toggle(u64),
    Remove(u64),
    Show(usize),
    Clear,
    Turn,
    Nothing,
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
        Self { next: todos.len() as u64, todos, draft: String::new(), show: 0, dark: true }
    }

    fn update(&mut self, message: Message) {
        match message {
            Message::Write(draft) => self.draft = draft,
            Message::Add => {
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
            Message::Toggle(id) => self.todos.iter_mut().filter(|todo| todo.id == id).for_each(|todo| todo.done = !todo.done),
            Message::Remove(id) => self.todos.retain(|todo| todo.id != id),
            Message::Show(show) => self.show = show,
            Message::Clear => self.todos.retain(|todo| !todo.done),
            Message::Turn => self.dark = !self.dark,
            Message::Nothing => {}
        }
    }

    fn view(&self) -> Element<'_, Message> {
        let look = if self.dark { DARK } else { LIGHT };
        let all = self.todos.len();
        let done = self.todos.iter().filter(|todo| todo.done).count();
        let share = if all == 0 { 0 } else { done * 100 / all };
        let left = match all - done { 0 => "Everything is done.".to_string(), 1 => "1 task to go".into(), n => format!("{n} tasks to go") };
        let shown = self.todos.iter().filter(|todo| self.show == 0 || (self.show == 2) == todo.done);
        let list: Element<_> = if shown.clone().next().is_some() {
            scrollable(keyed_column(shown.map(|todo| (todo.id, task(todo, look)))).padding(7)).width(Fill).height(Fill).into()
        } else {
            let (title, more) = if self.show == 2 { ("Nothing done yet", "Finish a task and it shows up here.") } else { ("All clear", "Add a task above to get going.") };
            container(column![text(title).size(14).font(MEDIUM), text(more).color(look.second)].spacing(4).align_x(Center)).center(Fill).into()
        };
        let key = |key| container(text(key).size(12).color(look.second)).center(22).style(move |_| boxed(look.muted, look.strong, 8.0));
        container(
            column![
                row![
                    column![text("Today").size(22).font(Font { weight: font::Weight::Semibold, ..Font::DEFAULT }), text(left).color(look.third)].spacing(2),
                    space().width(Fill),
                    button(text("◑").center()).width(38).height(38).on_press(Message::Turn).style(move |_, status| pressable(status, look.second, Some(look.surface), look.hover, look.border)),
                ],
                row![
                    text_input("Add a task, #home", &self.draft).id("draft").on_input(Message::Write).on_submit(Message::Add).size(13).padding([10, 12]).style(move |_, status| text_input::Style {
                        background: look.surface.into(),
                        border: rounded(14).width(1).color(if matches!(status, text_input::Status::Focused { .. }) { look.accent } else { look.strong }),
                        icon: look.third,
                        placeholder: look.third,
                        value: look.foreground,
                        selection: look.accent.scale_alpha(0.35),
                    }),
                    button(text("+  Add task").font(MEDIUM).center()).width(111).height(38).on_press_maybe((!self.draft.trim().is_empty()).then_some(Message::Add))
                        .style(move |_, status| pressable(status, Color::WHITE, Some(look.accent), look.link, Color::TRANSPARENT)),
                ]
                .spacing(8),
                column![
                    row![text("Progress").color(look.second), space().width(Fill), text!("{share}%").color(look.second)],
                    progress_bar(0.0..=100.0, share as f32).girth(6).style(move |_| progress_bar::Style {
                        background: look.border.into(),
                        bar: if share == 100 { look.success } else { look.accent }.into(),
                        border: rounded(3),
                    }),
                ]
                .spacing(8),
                container(row(VIEWS.iter().enumerate().map(|(i, name)| {
                    let on = self.show == i;
                    button(text(*name).font(MEDIUM).center()).width(Fill).height(30).padding(0).on_press(Message::Show(i)).style(move |_, _| button::Style {
                        background: on.then(|| look.surface.into()),
                        text_color: if on { look.link } else { look.third },
                        border: rounded(10).width(1).color(if on { look.border } else { Color::TRANSPARENT }),
                        ..Default::default()
                    }).into()
                })))
                .padding(4)
                .style(move |_| boxed(look.muted, look.border, 14.0)),
                container(list).width(Fill).height(Fill).clip(true).style(move |_| boxed(look.surface, look.border, 20.0)),
                row![
                    key("⌘"),
                    key("D"),
                    text(" theme").color(look.third),
                    space().width(Fill),
                    button(text("Clear done").font(MEDIUM).center()).height(32).padding([0, 12]).on_press_maybe((done > 0).then_some(Message::Clear))
                        .style(move |_, status| pressable(status, look.second, None, look.hover, Color::TRANSPARENT)),
                ]
                .spacing(3)
                .align_y(Center),
            ]
            .spacing(16),
        )
        .padding(24)
        .style(move |_| container::Style { text_color: Some(look.foreground), background: Some(look.background.into()), ..Default::default() })
        .into()
    }

    fn keys(&self) -> Subscription<Message> {
        keyboard::listen().map(|event| match event {
            keyboard::Event::KeyPressed { key, modifiers, .. } if modifiers.command() && key.as_ref() == keyboard::Key::Character("d") => Message::Turn,
            _ => Message::Nothing,
        })
    }
}

fn boxed(background: Color, border: Color, radius: f32) -> container::Style {
    container::Style { background: Some(background.into()), border: rounded(radius).width(1).color(border), ..Default::default() }
}

fn pressable(status: button::Status, color: Color, background: Option<Color>, over: Color, border: Color) -> button::Style {
    let share = if status == button::Status::Disabled { 0.52 } else { 1.0 };
    let background = if matches!(status, button::Status::Hovered | button::Status::Pressed) { Some(over) } else { background };
    button::Style { background: background.map(|color| color.scale_alpha(share).into()), text_color: color.scale_alpha(share), border: rounded(14).width(1).color(border), ..Default::default() }
}

fn task(todo: &Todo, look: Look) -> Element<'_, Message> {
    let done = todo.done;
    let mark = container(text(if done { "✓" } else { "" }).size(13).color(Color::WHITE)).center(18)
        .style(move |_| if done { boxed(look.accent, look.accent, 5.0) } else { boxed(look.surface, look.strong, 5.0) });
    let title = rich_text![span::<(), _>(&todo.title).strikethrough(done).color(if done { look.third } else { look.foreground })].size(14).font(MEDIUM).wrapping(text::Wrapping::None);
    let mut line = row![mark, container(title).width(Fill).clip(true)].spacing(11).align_y(Center);
    if !todo.label.is_empty() {
        let tone = look.tones[LABELS.iter().position(|label| *label == todo.label).unwrap_or(4)].scale_alpha(if done { 0.55 } else { 1.0 });
        line = line.push(container(text(&todo.label).size(12).font(MEDIUM).color(tone)).padding([3, 8]).style(move |_| boxed(tone.scale_alpha(0.12), tone.scale_alpha(0.22), 11.0)));
    }
    let base = button(container(line).center_y(Fill)).width(Fill).height(46).padding([0, 12]).on_press(Message::Toggle(todo.id))
        .style(move |_, status| button::Style { background: (status == button::Status::Hovered).then(|| look.hover.into()), border: rounded(14), ..Default::default() });
    let remove = button(text("✕").center()).width(38).height(38).on_press(Message::Remove(todo.id)).style(move |_, _| button::Style { background: Some(look.hover.into()), text_color: look.second, border: rounded(14), ..Default::default() });
    hover(base, container(remove).align_right(Fill).center_y(46).padding([0, 6]))
}

fn main() -> iced::Result {
    let many = std::env::args().nth(1).and_then(|many| many.parse().ok()).unwrap_or(0);
    let start = move || (App::new(many), operation::focus("draft"));
    let settings = iced::Settings { default_text_size: 13.into(), ..Default::default() };
    iced::application(start, |app: &mut App, message| { app.update(message); Task::<Message>::none() }, App::view).title("Todo").subscription(App::keys).settings(settings).window_size((440.0, 660.0)).run()
}
