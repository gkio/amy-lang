//! The logic for todo.slint. The first argument is how many tasks there are.
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::RefCell;
use std::rc::Rc;

slint::include_modules!();

const LABELS: [&str; 4] = ["home", "work", "health", "design"];

struct State {
    tasks: Vec<Task>,
    next: i32,
}

fn task(id: i32, title: &str, label: &str, done: bool) -> Task {
    let tone = LABELS.iter().position(|each| *each == label).unwrap_or(4) as i32;
    Task { id, title: title.into(), label: label.into(), tone, done }
}

fn show(window: &Todo, state: &State) {
    let done = state.tasks.iter().filter(|task| task.done).count();
    let all = state.tasks.len();
    let shown: Vec<Task> = state.tasks.iter().filter(|task| window.get_show() == 0 || (window.get_show() == 2) == task.done).cloned().collect();
    window.set_tasks(ModelRc::new(VecModel::from(shown)));
    window.set_left(match all - done { 0 => "Everything is done.".into(), 1 => "1 task to go".into(), n => format!("{n} tasks to go").into() });
    window.set_share(if all == 0 { 0 } else { (done * 100 / all) as i32 });
    window.set_any_done(done > 0);
}

fn main() -> Result<(), slint::PlatformError> {
    let many = std::env::args().nth(1).and_then(|many| many.parse().ok()).unwrap_or(0);
    let tasks: Vec<Task> = if many > 0 {
        (0..many).map(|i| task(i, &format!("Task {}", i + 1), LABELS[i as usize % 4], i % 3 == 0)).collect()
    } else {
        vec![
            task(0, "Water the plants", "home", false),
            task(1, "Run five kilometers", "health", false),
            task(2, "Pick new colors for the cover", "design", false),
            task(3, "Draw everything with the GPU", "work", true),
            task(4, "Style windows with real CSS", "work", true),
        ]
    };
    let window = Todo::new()?;
    let state = Rc::new(RefCell::new(State { next: tasks.len() as i32, tasks }));
    show(&window, &state.borrow());
    // Changes the state, and then what is seen of it.
    let on = |change: fn(&Todo, &mut State, i32)| {
        let (weak, state) = (window.as_weak(), state.clone());
        move |id: i32| {
            let window = weak.unwrap();
            change(&window, &mut state.borrow_mut(), id);
            show(&window, &state.borrow());
        }
    };
    let add = on(|window, state, _| {
        let draft = window.get_draft();
        let is_label = |word: &&str| word.starts_with('#') && word.len() > 1;
        let title = draft.split_whitespace().filter(|word| !is_label(word)).collect::<Vec<_>>().join(" ");
        if !title.is_empty() {
            let label = draft.split_whitespace().rfind(is_label).map(|word| word[1..].to_string()).unwrap_or_default();
            state.tasks.insert(0, task(state.next, &title, &label, false));
            state.next += 1;
            window.set_draft("".into());
        }
    });
    window.on_add(move || add(0));
    window.on_toggle(on(|_, state, id| state.tasks.iter_mut().filter(|task| task.id == id).for_each(|task| task.done = !task.done)));
    window.on_remove(on(|_, state, id| state.tasks.retain(|task| task.id != id)));
    let clear = on(|_, state, _| state.tasks.retain(|task| !task.done));
    window.on_clear(move || clear(0));
    let changed = on(|_, _, _| {});
    window.on_changed(move || changed(0));
    window.run()
}
