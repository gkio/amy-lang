// Starts a program, and says from outside how it does: `measure SECONDS PICTURE.png PROGRAM ARGUMENTS...`
// Until its window is on the screen, then the work of all its processes while everything moves, and the pictures the screen got.
import AppKit
import ScreenCaptureKit

let given = CommandLine.arguments
let seconds = Double(given[1])!

func pids() -> Set<pid_t> {
    var all = [pid_t](repeating: 0, count: 8192)
    let size = proc_listallpids(&all, Int32(all.count * 4))
    return Set(all.prefix(Int(size)).filter { $0 > 0 })
}
func parent(_ pid: pid_t) -> pid_t {
    var info = proc_bsdinfo()
    return proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &info, Int32(MemoryLayout<proc_bsdinfo>.size)) > 0 ? pid_t(info.pbi_ppid) : 0
}
func path(_ pid: pid_t) -> String {
    var text = [CChar](repeating: 0, count: 4096)
    return proc_pidpath(pid, &text, 4096) > 0 ? String(cString: text) : ""
}
func usage(_ pid: pid_t) -> rusage_info_v4 {
    var info = rusage_info_v4()
    _ = withUnsafeMutablePointer(to: &info) { $0.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) { proc_pid_rusage(pid, RUSAGE_INFO_V4, $0) } }
    return info
}
/// Nanoseconds on the graphics processor, as its driver counts them for each process.
func graphics() -> [pid_t: Double] {
    var out: [pid_t: Double] = [:], all = io_iterator_t()
    IOServiceGetMatchingServices(kIOMainPortDefault, IOServiceMatching("IOAccelerator"), &all)
    while case let service = IOIteratorNext(all), service != 0 {
        var children = io_iterator_t()
        IORegistryEntryGetChildIterator(service, kIOServicePlane, &children)
        while case let child = IOIteratorNext(children), child != 0 {
            var read: Unmanaged<CFMutableDictionary>?
            IORegistryEntryCreateCFProperties(child, &read, kCFAllocatorDefault, 0)
            if let all = read?.takeRetainedValue() as? [String: Any], let who = all["IOUserClientCreator"] as? String, let pid = pid_t(who.dropFirst(4).prefix { $0.isNumber }) {
                for each in all["AppUsage"] as? [[String: Any]] ?? [] { out[pid, default: 0] += (each["accumulatedGPUTime"] as? NSNumber)?.doubleValue ?? 0 }
            }
            IOObjectRelease(child)
        }
        IOObjectRelease(service)
    }
    return out
}

/// The window server puts the windows together, and does all that moves for programs that leave it to the system. Nobody else may ask it
/// for its numbers, so `ps` has to: hundredths of a second.
let server = pids().first { path($0).hasSuffix("/WindowServer") } ?? 0
func serverWork() -> (cpu: Double, gpu: Double) {
    let ask = Process(), pipe = Pipe()
    ask.executableURL = URL(fileURLWithPath: "/bin/ps")
    ask.arguments = ["-o", "time=", "-p", "\(server)"]
    ask.standardOutput = pipe
    try! ask.run()
    let text = String(decoding: pipe.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
    return (text.split(separator: ":").reduce(0) { $0 * 60 + (Double($1) ?? 0) } * 1000, (graphics()[server] ?? 0) / 1e6)
}

var base = mach_timebase_info()
mach_timebase_info(&base)
let ticks = Double(base.numer) / Double(base.denom)
let before = pids()
// What it does without this program.
let idle = serverWork(), idleFrom = DispatchTime.now().uptimeNanoseconds
usleep(3_000_000)
let calm = serverWork(), calmFor = Double(DispatchTime.now().uptimeNanoseconds - idleFrom) / 1e9
let program = Process()
program.executableURL = URL(fileURLWithPath: given[3])
program.arguments = Array(given.dropFirst(4))
program.standardError = FileHandle.nullDevice
let start = DispatchTime.now().uptimeNanoseconds
try program.run()
let own = program.processIdentifier
var window: CGWindowID = 0
while window == 0 && program.isRunning && DispatchTime.now().uptimeNanoseconds - start < 15_000_000_000 {
    for each in CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as! [[String: Any]] where each[kCGWindowOwnerPID as String] as? pid_t == own {
        let size = each[kCGWindowBounds as String] as! [String: Double]
        if size["Width"]! > 1000 && (each[kCGWindowAlpha as String] as? Double ?? 1) > 0 { window = each[kCGWindowNumber as String] as! CGWindowID }
    }
    usleep(1000)
}
let shown = Double(DispatchTime.now().uptimeNanoseconds - start) / 1e6

/// The program, its children, and what the system started for it, such as the processes of WebKit.
func family() -> Set<pid_t> {
    Set(pids().subtracting(before).filter { pid in
        var up = pid
        while up > 1 && up != own { up = parent(up) }
        return up == own || path(pid).contains("WebKit")
    })
}
func work(_ all: Set<pid_t>) -> (cpu: Double, code: Double, gpu: Double, memory: Double) {
    let drawn = graphics()
    return all.reduce(into: (0, 0, 0, 0)) { sum, pid in
        let one = usage(pid)
        sum.0 += Double(one.ri_user_time + one.ri_system_time) * ticks / 1e6
        sum.1 += Double(one.ri_instructions) / 1e6
        sum.2 += (drawn[pid] ?? 0) / 1e6
        sum.3 += Double(one.ri_phys_footprint) / 1048576
    }
}
final class Counter: NSObject, SCStreamOutput {
    var times: [Double] = []
    func stream(_ stream: SCStream, didOutputSampleBuffer sample: CMSampleBuffer, of type: SCStreamOutputType) {
        guard let all = CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]], let status = all.first?[.status] as? Int, status == SCFrameStatus.complete.rawValue else { return }
        times.append(sample.presentationTimeStamp.seconds)
    }
}

_ = Task {
    // What it did until everything had come in.
    try await Task.sleep(for: .seconds(3))
    let all = family(), first = work(all), serverFirst = serverWork(), from = DispatchTime.now().uptimeNanoseconds
    try await Task.sleep(for: .seconds(seconds))
    let took = Double(DispatchTime.now().uptimeNanoseconds - from) / 1e9, last = work(all), serverLast = serverWork()
    var line = String(format: "window %.0f ms | first 3 s: %.0f ms cpu | then in a second: %.0f ms cpu, %.0f M instructions, %.0f ms gpu | %.0f MB in %d processes", shown, first.cpu, (last.cpu - first.cpu) / took, (last.code - first.code) / took, (last.gpu - first.gpu) / took, last.memory, all.count)
    line += String(format: " | window server: %+.0f ms cpu, %+.0f ms gpu", (serverLast.cpu - serverFirst.cpu) / took - (calm.cpu - idle.cpu) / calmFor, (serverLast.gpu - serverFirst.gpu) / took - (calm.gpu - idle.gpu) / calmFor)
    if CGPreflightScreenCaptureAccess(), let found = try await SCShareableContent.current.windows.first(where: { $0.windowID == window }) {
        let filter = SCContentFilter(desktopIndependentWindow: found), how = SCStreamConfiguration(), counter = Counter()
        how.minimumFrameInterval = CMTime(value: 1, timescale: 240)
        how.width = 400
        how.height = 232
        let stream = SCStream(filter: filter, configuration: how, delegate: nil)
        try stream.addStreamOutput(counter, type: .screen, sampleHandlerQueue: DispatchQueue(label: "pictures"))
        try await stream.startCapture()
        try await Task.sleep(for: .seconds(4))
        try await stream.stopCapture()
        let gaps = zip(counter.times.dropFirst(), counter.times).map { ($0 - $1) * 1000 }.sorted()
        if !gaps.isEmpty { line += String(format: " | %.0f pictures a second, slowest 1 %%: %.1f ms", Double(gaps.count) / (counter.times.last! - counter.times.first!), gaps[gaps.count * 99 / 100]) }
        how.width = 1624 * 2
        how.height = 942 * 2
        let picture = try await SCScreenshotManager.captureImage(contentFilter: SCContentFilter(desktopIndependentWindow: found), configuration: how)
        try NSBitmapImageRep(cgImage: picture).representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: given[2]))
    } else { line += " | no right to look at the screen" }
    print(line)
    program.terminate()
    exit(0)
}
dispatchMain()
