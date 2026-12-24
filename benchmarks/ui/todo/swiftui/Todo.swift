// The todo app of examples/ui/todo.amy in SwiftUI. The last argument is how many tasks there are. AppKit takes numbers for
// files, unless there is `-NSTreatUnknownArgumentsAsOpen NO` before it.
import SwiftUI

struct Todo: Identifiable {
  let id = UUID()
  var title: String
  var label = ""
  var done = false
}

extension Color {
  init(_ hex: UInt32) {
    self.init(.sRGB, red: Double(hex >> 16 & 255) / 255, green: Double(hex >> 8 & 255) / 255, blue: Double(hex & 255) / 255)
  }
}

struct Look {
  let background, foreground, surface, muted, border, strong, second, third, accent, link, success, hover: Color
  let sky, violet, amber, teal, rose: Color
  static let dark = Look(
    background: Color(0x0e0e0f), foreground: Color(0xebebeb), surface: Color(0x151516), muted: Color(0x1e1e1f), border: Color(0x252526), strong: Color(0x353536),
    second: Color(0xb5b5b5), third: Color(0x949494), accent: Color(0x297cef), link: Color(0x57a1ff), success: Color(0x59d878), hover: Color(0x1c1c1d),
    sky: Color(0x82c3ee), violet: Color(0xa99cf5), amber: Color(0xf5c062), teal: Color(0x2dd4bf), rose: Color(0xf0718f))
  static let light = Look(
    background: Color(0xfcfcfc), foreground: Color(0x171717), surface: Color(0xffffff), muted: Color(0xf5f5f5), border: Color(0xebebeb), strong: Color(0xd8d8d8),
    second: Color(0x525252), third: Color(0x6a6a6a), accent: Color(0x0b65e0), link: Color(0x0b65e0), success: Color(0x15803d), hover: Color(0xf5f5f5),
    sky: Color(0x1c6f9f), violet: Color(0x6250b8), amber: Color(0x9a6410), teal: Color(0x0b766a), rose: Color(0xb82c55))
  func tone(_ label: String) -> Color {
    switch label { case "home": teal; case "work": sky; case "health": rose; case "design": violet; default: amber }
  }
}

@Observable final class Store {
  var todos: [Todo]
  var draft = ""
  var show = 0
  var dark = true
  var look: Look { dark ? .dark : .light }
  var done: Int { todos.count { $0.done } }
  var canAdd: Bool { !draft.trimmingCharacters(in: .whitespaces).isEmpty }

  init(many: Int) {
    let labels = ["home", "work", "health", "design"]
    todos = many > 0 ? (0..<many).map { Todo(title: "Task \($0 + 1)", label: labels[$0 % 4], done: $0 % 3 == 0) } : [
      Todo(title: "Water the plants", label: "home"), Todo(title: "Run five kilometers", label: "health"),
      Todo(title: "Pick new colors for the cover", label: "design"), Todo(title: "Draw everything with the GPU", label: "work", done: true),
      Todo(title: "Style windows with real CSS", label: "work", done: true),
    ]
  }
  func add() {
    let words = draft.split(separator: " ")
    let labels = words.filter { $0.hasPrefix("#") && $0.count > 1 }
    let title = words.filter { !($0.hasPrefix("#") && $0.count > 1) }.joined(separator: " ")
    if title.isEmpty { return }
    todos.insert(Todo(title: title, label: labels.last.map { String($0.dropFirst()) } ?? ""), at: 0)
    draft = ""
  }
}

struct Press: ButtonStyle {
  let color, background, over, border: Color
  var height = 38.0, padding = 16.0, radius = 14.0
  @State private var hovers = false
  @Environment(\.isEnabled) private var enabled
  func makeBody(configuration: Configuration) -> some View {
    configuration.label
      .font(.system(size: 13, weight: .medium)).foregroundStyle(color).padding(.horizontal, padding).frame(height: height)
      .background(hovers && enabled ? over : background, in: .rect(cornerRadius: radius))
      .overlay { RoundedRectangle(cornerRadius: radius).strokeBorder(border) }
      .opacity(enabled ? 1 : 0.52)
      .scaleEffect(configuration.isPressed ? 0.97 : 1)
      .animation(.easeOut(duration: 0.14), value: hovers).animation(.spring(duration: 0.24), value: configuration.isPressed)
      .onHover { hovers = $0 }
  }
}

struct Row: View {
  @Binding var todo: Todo
  let look: Look
  let remove: () -> Void
  @State private var hovers = false

  var body: some View {
    HStack(spacing: 11) {
      RoundedRectangle(cornerRadius: 5).fill(todo.done ? look.accent : look.surface)
        .overlay { RoundedRectangle(cornerRadius: 5).strokeBorder(todo.done ? look.accent : hovers ? look.third : look.strong) }
        .overlay {
          Path { $0.move(to: CGPoint(x: 4.25, y: 9.25)); $0.addLine(to: CGPoint(x: 7.25, y: 12.25)); $0.addLine(to: CGPoint(x: 13.75, y: 5.75)) }
            .trim(from: 0, to: todo.done ? 1 : 0).stroke(.white, lineWidth: 1.75)
        }
        .frame(width: 18, height: 18)
      Text(todo.title).font(.system(size: 14, weight: .medium)).strikethrough(todo.done).lineLimit(1)
        .foregroundStyle(todo.done ? look.third : look.foreground).frame(maxWidth: .infinity, alignment: .leading)
      if !todo.label.isEmpty {
        let tone = look.tone(todo.label)
        Text(todo.label).font(.system(size: 12, weight: .medium)).foregroundStyle(tone).padding(.horizontal, 8).frame(height: 22)
          .background(tone.opacity(0.12), in: .capsule).overlay { Capsule().strokeBorder(tone.opacity(0.22)) }.opacity(todo.done ? 0.55 : 1)
      }
      if hovers {
        Button(action: remove) { Image(systemName: "xmark").font(.system(size: 11, weight: .medium)) }
          .buttonStyle(Press(color: look.second, background: .clear, over: look.hover, border: .clear, padding: 13)).accessibilityLabel("Delete \(todo.title)")
          .transition(.opacity)
      }
    }
    .padding(.horizontal, 12).frame(height: 46)
    .background(hovers ? look.hover : .clear, in: .rect(cornerRadius: 14))
    .contentShape(.rect)
    .onTapGesture { todo.done.toggle() }
    .onHover { hovers = $0 }
    .animation(.easeOut(duration: 0.18), value: hovers).animation(.easeOut(duration: 0.18), value: todo.done)
    .accessibilityElement(children: .combine).accessibilityAddTraits(.isButton)
  }
}

struct Content: View {
  @Bindable var store: Store
  @FocusState private var writes: Bool
  @Namespace private var space
  static let views = ["All", "Active", "Done"]

  var body: some View {
    let look = store.look
    let (done, all) = (store.done, store.todos.count)
    let share = all == 0 ? 0 : done * 100 / all
    VStack(alignment: .leading, spacing: 16) {
      HStack(alignment: .top) {
        VStack(alignment: .leading, spacing: 2) {
          Text("Today").font(.system(size: 22, weight: .semibold)).tracking(-0.44)
          Text(done == all ? "Everything is done." : "\(all - done) \(all - done == 1 ? "task" : "tasks") to go").foregroundStyle(look.third)
        }
        Spacer()
        Button { store.dark.toggle() } label: { Image(systemName: "circle.lefthalf.filled") }
          .buttonStyle(Press(color: look.second, background: look.surface, over: look.hover, border: look.border, padding: 11)).keyboardShortcut("d")
      }
      HStack(spacing: 8) {
        TextField("", text: $store.draft, prompt: Text("Add a task, #home").foregroundStyle(look.third)).textFieldStyle(.plain).focused($writes)
          .onSubmit { store.add(); writes = true }
          .padding(.horizontal, 12).frame(height: 38).background(look.surface, in: .rect(cornerRadius: 14))
          .overlay { RoundedRectangle(cornerRadius: 14).strokeBorder(writes ? look.accent : look.strong) }
        Button { store.add() } label: { Label("Add task", systemImage: "plus") }
          .buttonStyle(Press(color: .white, background: look.accent, over: look.link, border: .clear)).disabled(!store.canAdd)
      }
      VStack(spacing: 8) {
        HStack { Text("Progress"); Spacer(); Text("\(share)%") }.foregroundStyle(look.second)
        GeometryReader { room in
          Capsule().fill(look.border)
          Capsule().fill(share == 100 ? look.success : look.accent).frame(width: room.size.width * Double(share) / 100)
        }.frame(height: 6).animation(.easeOut(duration: 0.36), value: share)
      }
      HStack(spacing: 0) {
        ForEach(0..<3) { i in
          Text(Self.views[i]).font(.system(size: 13, weight: .medium)).foregroundStyle(store.show == i ? look.link : look.third)
            .frame(maxWidth: .infinity).frame(height: 30)
            .background {
              if store.show == i {
                RoundedRectangle(cornerRadius: 10).fill(look.surface).strokeBorder(look.border).matchedGeometryEffect(id: "selection", in: space)
              }
            }
            .contentShape(.rect).onTapGesture { withAnimation(.spring(duration: 0.24)) { store.show = i } }.accessibilityAddTraits(.isButton)
        }
      }
      .padding(4).background(look.muted, in: .rect(cornerRadius: 14)).overlay { RoundedRectangle(cornerRadius: 14).strokeBorder(look.border) }
      ScrollView {
        LazyVStack(spacing: 0) {
          ForEach($store.todos) { $todo in
            if store.show == 0 || (store.show == 2) == todo.done {
              Row(todo: $todo, look: look) { store.todos.removeAll { $0.id == todo.id } }
            }
          }
        }.padding(7)
      }
      .frame(maxHeight: .infinity).background(look.surface, in: .rect(cornerRadius: 20)).clipShape(.rect(cornerRadius: 20))
      .overlay { RoundedRectangle(cornerRadius: 20).strokeBorder(look.border) }
      .overlay {
        if done == all && store.show == 1 || all == 0 || done == 0 && store.show == 2 {
          VStack(spacing: 4) {
            Image(systemName: "checkmark.circle").font(.system(size: 22)).foregroundStyle(look.link).padding(.bottom, 8)
            Text(store.show == 2 ? "Nothing done yet" : "All clear").font(.system(size: 14, weight: .medium))
            Text(store.show == 2 ? "Finish a task and it shows up here." : "Add a task above to get going.").foregroundStyle(look.second)
          }
        }
      }
      HStack(spacing: 3) {
        ForEach(["⌘", "D"], id: \.self) { key in
          Text(key).font(.system(size: 12, weight: .medium)).foregroundStyle(look.second).frame(width: 22, height: 22)
            .background(look.muted, in: .rect(cornerRadius: 8)).overlay { RoundedRectangle(cornerRadius: 8).strokeBorder(look.strong) }
        }
        Text("theme").foregroundStyle(look.third).padding(.leading, 5)
        Spacer()
        Button("Clear done") { store.todos.removeAll { $0.done } }
          .buttonStyle(Press(color: look.second, background: .clear, over: look.hover, border: .clear, height: 32, padding: 12, radius: 13)).disabled(done == 0)
      }
    }
    .font(.system(size: 13)).foregroundStyle(look.foreground).padding(24).frame(minWidth: 440, minHeight: 660).background(look.background)
    .onAppear {
      NSApplication.shared.activate(ignoringOtherApps: true)
      writes = true
    }
  }
}

@main struct TodoApp: App {
  @State private var store = Store(many: CommandLine.arguments.last.flatMap { Int($0) } ?? 0)
  init() {
    // Without a bundle, a program is no app with windows of its own.
    NSApplication.shared.setActivationPolicy(.regular)
  }
  var body: some Scene { Window("Todo", id: "todo") { Content(store: store) }.defaultSize(width: 440, height: 660) }
}
