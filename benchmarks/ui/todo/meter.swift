// Measures a program with a window from outside, so that no program has to know about it.
//
//   meter start 5 PROGRAM ARGS    milliseconds from its start until its window shows something blue, five times
//   meter use PROGRAM ARGS        memory, what it costs while nothing happens, and how long a key takes to be seen
//   meter picture FILE PROGRAM   what it looks like after some letters were typed
//   meter scroll PROGRAM ARGS     how even a long list scrolls, and what that costs
//
// It records the screen, and sends keys and turns of the wheel to that program only. All numbers of a program are those of
// its whole tree of processes, with the ones that WebKit starts for it.
import AppKit
import CoreMedia
import ScreenCaptureKit

func fail(_ message: String) -> Never { FileHandle.standardError.write(Data("meter: \(message)\n".utf8)); exit(1) }
func say(_ values: [String: Any]) { print(String(data: try! JSONSerialization.data(withJSONObject: values, options: [.sortedKeys]), encoding: .utf8)!) }

let base = { var info = mach_timebase_info(); mach_timebase_info(&info); return Double(info.numer) / Double(info.denom) / 1e6 }()
func now() -> Double { Double(mach_absolute_time()) * base }
func part(_ values: [Double], _ share: Double) -> Double { values.isEmpty ? -1 : values.sorted()[min(Int(Double(values.count) * share), values.count - 1)] }
func short(_ value: Double) -> Double { (value * 100).rounded() / 100 }

// ---- processes ----

typealias Disclaim = @convention(c) (UnsafeMutablePointer<posix_spawnattr_t?>, Int32) -> Int32
typealias Responsible = @convention(c) (pid_t) -> pid_t
let everywhere = UnsafeMutableRawPointer(bitPattern: -2)
let disclaim = dlsym(everywhere, "responsibility_spawnattrs_setdisclaim").map { unsafeBitCast($0, to: Disclaim.self) }
let responsible = dlsym(everywhere, "responsibility_get_pid_responsible_for_pid").map { unsafeBitCast($0, to: Responsible.self) }

typealias Place = @convention(c) (CGEvent, CGPoint) -> Void
let place = dlsym(everywhere, "CGEventSetWindowLocation").map { unsafeBitCast($0, to: Place.self) }
/// Says which window is under the pointer and where in it, since the real pointer stays where it is.
func aim(_ event: CGEvent, at point: CGPoint, _ window: (id: CGWindowID, place: CGRect)) {
  event.location = point
  for field in [51, 91, 92] as [UInt32] { event.setIntegerValueField(CGEventField(rawValue: field)!, value: Int64(window.id)) }
  place?(event, CGPoint(x: point.x - window.place.minX, y: point.y - window.place.minY))
}

struct Cost { var cpu = 0.0, instructions = 0.0, energy = 0.0, wakeups = 0.0, memory = 0.0, processes = 0 }
func - (a: Cost, b: Cost) -> Cost {
  Cost(cpu: a.cpu - b.cpu, instructions: a.instructions - b.instructions, energy: a.energy - b.energy, wakeups: a.wakeups - b.wakeups, memory: a.memory, processes: a.processes)
}

final class Program {
  let pid: pid_t
  let began: Double

  init(_ words: [String]) {
    var attributes: posix_spawnattr_t?
    posix_spawnattr_init(&attributes)
    // So that what WebKit starts belongs to the program, and not to the terminal.
    _ = disclaim?(&attributes, 1)
    var actions: posix_spawn_file_actions_t?
    posix_spawn_file_actions_init(&actions)
    for file in [1, 2] as [Int32] { posix_spawn_file_actions_addopen(&actions, file, "/dev/null", O_WRONLY, 0) }
    var arguments = words.map { strdup($0) } + [nil]
    var child: pid_t = 0
    began = now()
    if posix_spawn(&child, words[0], &actions, &attributes, &arguments, environ) != 0 { fail("cannot start \(words[0])") }
    pid = child
  }

  func all() -> [pid_t] {
    var pids = [pid_t](repeating: 0, count: 8192)
    let count = Int(proc_listallpids(&pids, Int32(pids.count * 4)))
    var parents: [pid_t: pid_t] = [:]
    for each in pids.prefix(count) {
      var info = proc_bsdshortinfo()
      if proc_pidinfo(each, PROC_PIDT_SHORTBSDINFO, 0, &info, Int32(MemoryLayout<proc_bsdshortinfo>.size)) > 0 { parents[each] = pid_t(info.pbsi_ppid) }
    }
    return parents.keys.filter { each in
      if responsible?(each) == pid { return true }
      var at = each
      while at > 1 { if at == pid { return true }; at = parents[at] ?? 0 }
      return false
    }
  }

  func cost() -> Cost {
    var sum = Cost()
    for each in all() {
      var usage = rusage_info_v6()
      let got = withUnsafeMutablePointer(to: &usage) { $0.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) { proc_pid_rusage(each, RUSAGE_INFO_V6, $0) } }
      if got != 0 { continue }
      sum.cpu += Double(usage.ri_user_time + usage.ri_system_time) * base
      sum.instructions += Double(usage.ri_instructions)
      sum.energy += Double(usage.ri_energy_nj) / 1e6
      sum.wakeups += Double(usage.ri_pkg_idle_wkups + usage.ri_interrupt_wkups)
      sum.memory += Double(usage.ri_phys_footprint) / 1048576
      sum.processes += 1
    }
    return sum
  }

  func window() -> (id: CGWindowID, place: CGRect)? {
    for each in CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? [] {
      guard each[kCGWindowOwnerPID as String] as? pid_t == pid, each[kCGWindowLayer as String] as? Int == 0, let bounds = each[kCGWindowBounds as String] as? NSDictionary,
        let place = CGRect(dictionaryRepresentation: bounds), place.width >= 400, place.height >= 600 else { continue }
      return (each[kCGWindowNumber as String] as! CGWindowID, place)
    }
    return nil
  }

  func end() {
    let mine = all()
    kill(pid, SIGTERM)
    for _ in 0..<100 { if waitpid(pid, nil, WNOHANG) != 0 { break }; usleep(10000) }
    if kill(pid, 0) == 0 { kill(pid, SIGKILL); waitpid(pid, nil, 0) }
    for _ in 0..<100 where mine.contains(where: { kill($0, 0) == 0 }) { usleep(20000) }
  }
}

// ---- the screen ----

final class Recorder: NSObject, SCStreamOutput {
  var stream: SCStream?
  let queue = DispatchQueue(label: "frames", qos: .userInteractive)
  /// Gets every new picture with the time when it was on the screen.
  var look: (Double, UnsafePointer<UInt8>, Int, Int, Int) -> Void = { _, _, _, _, _ in }

  static func content() -> SCShareableContent {
    let done = DispatchSemaphore(value: 0)
    var found: SCShareableContent?
    SCShareableContent.getExcludingDesktopWindows(false, onScreenWindowsOnly: true) { found = $0; _ = $1; done.signal() }
    done.wait()
    return found ?? { fail("the screen cannot be recorded") }()
  }

  func begin(_ filter: SCContentFilter, width: Int, height: Int) {
    let settings = SCStreamConfiguration()
    (settings.width, settings.height) = (width, height)
    settings.minimumFrameInterval = CMTime(value: 1, timescale: 240)
    settings.pixelFormat = kCVPixelFormatType_32BGRA
    settings.colorSpaceName = CGColorSpace.sRGB
    settings.showsCursor = false
    settings.queueDepth = 8
    settings.ignoreShadowsSingleWindow = true
    let stream = SCStream(filter: filter, configuration: settings, delegate: nil)
    try! stream.addStreamOutput(self, type: .screen, sampleHandlerQueue: queue)
    let done = DispatchSemaphore(value: 0)
    stream.startCapture { if let error = $0 { fail("\(error)") }; done.signal() }
    done.wait()
    self.stream = stream
  }
  func end() { let done = DispatchSemaphore(value: 0); stream?.stopCapture { _ in done.signal() }; done.wait(); stream = nil }

  func stream(_ stream: SCStream, didOutputSampleBuffer sample: CMSampleBuffer, of type: SCStreamOutputType) {
    guard let info = (CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]])?.first, info[.status] as? Int == SCFrameStatus.complete.rawValue,
      let time = info[.displayTime] as? UInt64, let buffer = sample.imageBuffer else { return }
    CVPixelBufferLockBaseAddress(buffer, .readOnly)
    look(Double(time) * base, CVPixelBufferGetBaseAddress(buffer)!.assumingMemoryBound(to: UInt8.self), CVPixelBufferGetBytesPerRow(buffer), CVPixelBufferGetWidth(buffer), CVPixelBufferGetHeight(buffer))
    CVPixelBufferUnlockBaseAddress(buffer, .readOnly)
  }
}

/// Records one window, and notes when something in a part of it changed. The part is in points of its content.
final class Watch {
  let recorder = Recorder()
  let lock = NSLock()
  private var before: [UInt8] = []
  private var times: [Double] = []

  init(_ window: (id: CGWindowID, place: CGRect), _ part: CGRect) {
    guard let mine = Recorder.content().windows.first(where: { $0.windowID == window.id }) else { fail("the window is gone") }
    let top = window.place.height - 660
    recorder.look = { [self] time, bytes, row, width, height in
      let (left, right) = (Int(part.minX * 2) * 4, min(Int(part.maxX * 2), width) * 4)
      var seen = [UInt8]()
      for y in stride(from: Int((top + part.minY) * 2), to: min(Int((top + part.maxY) * 2), height), by: 1) { seen.append(contentsOf: UnsafeBufferPointer(start: bytes + y * row + left, count: right - left)) }
      lock.lock()
      if seen != before { times.append(time); before = seen }
      lock.unlock()
    }
    recorder.begin(SCContentFilter(desktopIndependentWindow: mine), width: Int(window.place.width * 2), height: Int(window.place.height * 2))
  }
  func changes(since time: Double) -> [Double] { lock.lock(); defer { lock.unlock() }; return times.filter { $0 >= time } }
}

func open(_ words: [String]) -> (Program, (id: CGWindowID, place: CGRect)) {
  let program = Program(words)
  let limit = now() + 20000
  while true {
    if let window = program.window() {
      // The rest is measured once it has settled.
      AXUIElementSetAttributeValue(AXUIElementCreateApplication(program.pid), kAXFrontmostAttribute as CFString, kCFBooleanTrue)
      usleep(2_500_000)
      return (program, program.window() ?? window)
    }
    if now() > limit { program.end(); fail("no window of \(words[0])") }
    usleep(5000)
  }
}

// ---- what is measured ----

func start(_ times: Int, _ words: [String]) {
  guard let display = Recorder.content().displays.first(where: { $0.displayID == CGMainDisplayID() }) else { fail("no display") }
  let recorder = Recorder()
  let lock = NSLock()
  // How much blue there is on the whole screen. Pictures come only when something changed, so the first one with the window
  // may be the only one: it counts even if nobody knew yet where the window is.
  var pictures: [(time: Double, blue: Int)] = []
  recorder.look = { time, bytes, row, width, height in
    var blue = 0
    for y in 0..<height {
      let line = bytes + y * row
      for x in 0..<width where line[x * 4] > 200 && line[x * 4 + 2] < 80 && line[x * 4 + 1] > 90 && line[x * 4 + 1] < 150 { blue += 1 }
    }
    lock.lock(); pictures.append((time, blue)); lock.unlock()
  }
  recorder.begin(SCContentFilter(display: display, excludingWindows: []), width: display.width, height: display.height)
  usleep(300_000)
  var all: [Double] = []
  for _ in 0..<times {
    lock.lock(); let before = pictures.last?.blue ?? 0; pictures.removeAll(); lock.unlock()
    let program = Program(words)
    var took = -1.0
    while took < 0, now() - program.began < 6000 {
      usleep(2000)
      lock.lock(); if let first = pictures.first(where: { $0.time > program.began && $0.blue > before + 300 }) { took = first.time - program.began }; lock.unlock()
    }
    usleep(300_000)
    program.end()
    all.append(took)
    usleep(500_000)
  }
  recorder.end()
  say(["what": "start", "ms": all.map(short)])
}

/// Clicks into the input, so that it gets the keys.
func enter(_ program: Program, _ window: (id: CGWindowID, place: CGRect)) {
  for kind in [CGEventType.mouseMoved, .leftMouseDown, .leftMouseUp] {
    let event = CGEvent(mouseEventSource: nil, mouseType: kind, mouseCursorPosition: .zero, mouseButton: .left)!
    aim(event, at: CGPoint(x: window.place.minX + 200, y: window.place.maxY - 660 + 107), window)
    event.setIntegerValueField(.mouseEventClickState, value: 1)
    event.postToPid(program.pid)
    usleep(100_000)
  }
}
let letters: [(CGKeyCode, String)] = [(0, "a"), (11, "b"), (8, "c"), (2, "d"), (14, "e"), (3, "f"), (5, "g"), (4, "h"), (34, "i"), (40, "k"), (46, "m"), (45, "n")]
func press(_ program: Program, _ code: CGKeyCode, _ text: String?) -> Double {
  let source = CGEventSource(stateID: .privateState)
  let (down, up) = (CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: true)!, CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: false)!)
  (down.flags, up.flags) = ([], [])
  if let text { let units = Array(text.utf16); down.keyboardSetUnicodeString(stringLength: units.count, unicodeString: units) }
  let time = now()
  down.postToPid(program.pid)
  up.postToPid(program.pid)
  return time
}

/// Types something and takes a picture, to see whether the program does what it should.
func picture(_ path: String, _ words: [String]) {
  let (program, window) = open(words)
  enter(program, window)
  for (code, text) in letters { _ = press(program, code, text); usleep(60000) }
  usleep(500_000)
  let camera = Process()
  camera.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
  camera.arguments = ["-x", "-o", "-l\(window.id)", path]
  try! camera.run()
  camera.waitUntilExit()
  program.end()
}

func use(_ words: [String]) {
  let (program, window) = open(words)
  // With a blinking cursor, as somebody leaves it.
  enter(program, window)
  usleep(1_000_000)
  let calm = program.cost()
  usleep(3_000_000)
  let idle = program.cost() - calm
  let watch = Watch(window, CGRect(x: 30, y: 84, width: 255, height: 48))
  usleep(500_000)
  var times: [Double] = []
  var missed = 0
  let first = program.cost()
  var sent = 0
  for round in 0..<2 {
    for i in 0..<24 {
      let time = round % 2 == 0 ? press(program, letters[i % letters.count].0, letters[i % letters.count].1) : press(program, 51, nil)
      sent += 1
      // Not in step with the screen.
      usleep(UInt32(90000 + i * 1370 % 8300))
      if let seen = watch.changes(since: time).first { times.append(seen - time) } else { missed += 1 }
    }
  }
  let typed = program.cost() - first
  watch.recorder.end()
  let last = program.cost()
  program.end()
  say([
    "what": "use", "memory_mb": short(calm.memory), "memory_after_mb": short(last.memory), "processes": calm.processes, "idle_cpu_ms_per_s": short(idle.cpu / 3), "idle_wakeups_per_s": short(idle.wakeups / 3),
    "key_ms_p50": short(part(times, 0.5)), "key_ms_p95": short(part(times, 0.95)), "key_ms_p99": short(part(times, 0.99)), "keys_unseen": missed,
    "cpu_ms_per_key": short(typed.cpu / Double(sent)), "energy_mj_per_key": short(typed.energy / Double(sent)),
  ])
}

func scroll(_ words: [String]) {
  let (program, window) = open(words)
  let watch = Watch(window, CGRect(x: 40, y: 260, width: 360, height: 310))
  usleep(500_000)
  let middle = CGPoint(x: window.place.midX, y: window.place.maxY - 220)
  func turn(_ by: Int32) {
    let event = CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1, wheel1: by, wheel2: 0, wheel3: 0)!
    aim(event, at: middle, window)
    event.setIntegerValueField(.scrollWheelEventIsContinuous, value: 1)
    event.postToPid(program.pid)
  }
  let before = program.cost()
  let began = now()
  for i in 0..<480 {
    turn(i < 240 ? -9 : 9)
    let wait = began + Double(i + 1) * 1000 / 120 - now()
    if wait > 0 { usleep(UInt32(wait * 1000)) }
  }
  let ended = now()
  usleep(100_000)
  let cost = program.cost() - before
  let seen = watch.changes(since: began).filter { $0 <= ended + 50 }
  watch.recorder.end()
  let gaps = zip(seen.dropFirst(), seen).map { $0 - $1 }
  program.end()
  say([
    "what": "scroll", "pictures_per_s": short(Double(seen.count) / (ended - began) * 1000), "gap_ms_p50": short(part(gaps, 0.5)), "gap_ms_p95": short(part(gaps, 0.95)), "gap_ms_p99": short(part(gaps, 0.99)),
    "late": gaps.filter { $0 > 12.5 }.count, "cpu_ms_per_s": short(cost.cpu / (ended - began) * 1000), "energy_mj_per_s": short(cost.energy / (ended - began) * 1000), "memory_mb": short(cost.memory),
  ])
}

let words = Array(CommandLine.arguments.dropFirst())
_ = NSApplication.shared
switch words.first {
case "start" where words.count > 2: start(Int(words[1]) ?? 5, Array(words.dropFirst(2)))
case "use" where words.count > 1: use(Array(words.dropFirst()))
case "picture" where words.count > 2: picture(words[1], Array(words.dropFirst(2)))
case "scroll" where words.count > 1: scroll(Array(words.dropFirst()))
default: fail("meter picture FILE PROGRAM | start TIMES PROGRAM | use PROGRAM | scroll PROGRAM")
}
