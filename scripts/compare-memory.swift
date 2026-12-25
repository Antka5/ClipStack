// Compares the memory of Copylatch and Maccy: same history, same use, one at a time.
// docs/comparison.md explains the method and has the results.
//
//   swiftc -O scripts/compare-memory.swift -o compare-memory
//   ./compare-memory Copylatch.app Maccy.app 999 100 pictures
//
// The numbers are how many clips to copy and how many of them are images. The folder
// receives a picture of the screen for each app, to see that it was really in use.
//
// It copies a thousand things, clicks and types: run it on a Mac nobody is using, in an
// account where neither app was ever opened. It refuses to start otherwise. The terminal
// needs the Accessibility and Screen Recording permissions. On GitHub,
// .github/workflows/compare-memory.yml does all of this.

import AppKit
import SQLite3

setvbuf(stdout, nil, _IOLBF, 0)

struct App {
    let name: String
    let id: String
    let bundle: URL
    let history: URL
    /// Counts the clips, and the images whose text is still to be read.
    let count: String
    let unread: String

    var running: NSRunningApplication? {
        NSRunningApplication.runningApplications(withBundleIdentifier: id).first { !$0.isTerminated }
    }

    func start() {
        shell("/usr/bin/open", bundle.path)
        wait(30, "\(name) starts") { running?.isFinishedLaunching == true }
    }

    func quit() {
        running?.terminate()
        wait(30, "\(name) quits") { running == nil }
    }

    /// The number Activity Monitor shows, in MB.
    func memory() -> Double {
        var info = rusage_info_v4()
        let done = withUnsafeMutablePointer(to: &info) {
            $0.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) {
                proc_pid_rusage(running!.processIdentifier, RUSAGE_INFO_V4, $0)
            }
        }
        guard done == 0 else { fail("cannot read the memory of \(name)") }
        return Double(info.ri_phys_footprint) / 1_048_576
    }

    /// Looks in the history without changing it.
    func ask(_ query: String) -> Int {
        var (base, statement): (OpaquePointer?, OpaquePointer?)
        defer {
            sqlite3_finalize(statement)
            sqlite3_close(base)
        }
        guard sqlite3_open_v2(history.path, &base, SQLITE_OPEN_READONLY, nil) == SQLITE_OK,
            sqlite3_prepare_v2(base, query, -1, &statement, nil) == SQLITE_OK,
            sqlite3_step(statement) == SQLITE_ROW
        else { return -1 }
        return Int(sqlite3_column_int(statement, 0))
    }

    /// Where its icon is in the menu bar.
    func icon() -> CGPoint? {
        let app = AXUIElementCreateApplication(running!.processIdentifier)
        guard let bar = value(app, kAXExtrasMenuBarAttribute),
            let items = value(bar as! AXUIElement, kAXChildrenAttribute) as? [AXUIElement], let item = items.first,
            let at = value(item, kAXPositionAttribute), let size = value(item, kAXSizeAttribute)
        else { return nil }
        var (p, s) = (CGPoint.zero, CGSize.zero)
        AXValueGetValue(at as! AXValue, .cgPoint, &p)
        AXValueGetValue(size as! AXValue, .cgSize, &s)
        return CGPoint(x: p.x + s.width / 2, y: p.y + s.height / 2)
    }

    /// Whether its list is on the screen. The icon is a window too, but a small one.
    func isOpen() -> Bool {
        let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
        return all.contains { w in
            let frame = w[kCGWindowBounds as String] as? [String: CGFloat] ?? [:]
            return w[kCGWindowOwnerPID as String] as? pid_t == running?.processIdentifier
                && frame["Height"] ?? 0 > 200 && w[kCGWindowAlpha as String] as? Double ?? 0 > 0
        }
    }
}

func value(_ element: AXUIElement, _ name: String) -> CFTypeRef? {
    var found: CFTypeRef?
    return AXUIElementCopyAttributeValue(element, name as CFString, &found) == .success ? found : nil
}

func fail(_ why: String) -> Never {
    print("FAIL \(why)")
    exit(1)
}

func wait(_ seconds: Double, _ what: String, _ until: () -> Bool) {
    let end = Date(timeIntervalSinceNow: seconds)
    while !until() {
        if Date() > end { fail("\(what): not after \(Int(seconds)) seconds") }
        pause(0.1)
    }
}

/// The run loop keeps the list of running apps up to date.
func pause(_ seconds: Double) {
    RunLoop.current.run(until: Date(timeIntervalSinceNow: seconds))
}

@discardableResult
func shell(_ tool: String, _ arguments: String...) -> Int32 {
    let p = Process()
    p.executableURL = URL(fileURLWithPath: tool)
    p.arguments = arguments
    try! p.run()
    p.waitUntilExit()
    return p.terminationStatus
}

func click(_ at: CGPoint) {
    for kind in [CGEventType.mouseMoved, .leftMouseDown, .leftMouseUp] {
        CGEvent(mouseEventSource: nil, mouseType: kind, mouseCursorPosition: at, mouseButton: .left)!
            .post(tap: .cghidEventTap)
        pause(0.05)
    }
}

func press(_ key: CGKeyCode) {
    for down in [true, false] {
        CGEvent(keyboardEventSource: nil, virtualKey: key, keyDown: down)!.post(tap: .cghidEventTap)
        pause(0.015)
    }
}

/// A made-up screenshot, different every time.
func screenshot(_ n: Int) -> Data {
    let (w, h) = (2560, 1440)
    let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil, pixelsWide: w, pixelsHigh: h, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true,
        isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    NSColor(hue: CGFloat(n % 20) / 20, saturation: 0.1, brightness: 1, alpha: 1).setFill()
    NSRect(x: 0, y: 0, width: w, height: h).fill()
    NSColor(hue: CGFloat(n % 20) / 20, saturation: 0.7, brightness: 0.6, alpha: 1).setFill()
    NSRect(x: 0, y: h - 160, width: w, height: 160).fill()
    for bar in 0..<8 {
        NSRect(x: 1500 + bar * 120, y: 200, width: 80, height: 100 + (n * 37 + bar * 91) % 800).fill()
    }
    for line in 0..<5 {
        "Line \(line) of screenshot \(n), with some made-up words".draw(
            at: NSPoint(x: 80, y: 1100 - line * 120), withAttributes: [.font: NSFont.systemFont(ofSize: 40)])
    }
    NSGraphicsContext.current = nil
    return rep.representation(using: .png, properties: [:])!
}

/// Copies the clip number n, a text or an image. Returns the size of the image.
func copy(_ n: Int, clips: Int, images: Int) -> Int {
    autoreleasepool {
        let board = NSPasteboard.general
        board.clearContents()
        if images > 0, n % (clips / images) == clips / images - 1, n / (clips / images) < images {
            let png = screenshot(n)
            board.setData(png, forType: .png)
            return png.count
        }
        let text = "Note number \(n). " + String(repeating: "Some made-up words, long enough. ", count: 20)
        board.setString(text, forType: .string)
        return 0
    }
}

func fill(_ apps: [App], clips: Int, images: Int) {
    var weight = 0
    for start in stride(from: 0, to: clips, by: 20) {
        let end = min(start + 20, clips)
        // A busy app can miss a copy. Then the last twenty are copied again: the ones it
        // already has only move to the top, in the same order.
        for turn in 1... {
            for n in start..<end {
                let size = copy(n, clips: clips, images: images)
                if turn == 1 { weight += size }
                // Both look at the pasteboard twice a second.
                pause(0.65)
            }
            let limit = Date(timeIntervalSinceNow: 5)
            while apps.contains(where: { $0.ask($0.count) < end }), Date() < limit { pause(0.1) }
            let late = apps.filter { $0.ask($0.count) < end }
            if late.isEmpty { break }
            print("\(late.map(\.name).joined(separator: " and ")) missed some of the clips up to \(end)")
            if turn == 6 { fail("not the same history") }
        }
    }
    if images > 0 { print("images: \(images), \(weight / images / 1000) KB each") }
    pause(5)
    for app in apps {
        let found = app.ask(app.count)
        print("\(app.name) has \(found) clips")
        if found != clips { fail("not the same history") }
        // Both read the text in images. They must be done, or it would count as use.
        wait(1800, "\(app.name) reads the images") { app.ask(app.unread) == 0 }
    }
}

func measure(_ app: App, pictures: URL) -> [Double] {
    app.start()
    pause(6)
    let quiet = app.memory()
    var open: [Double] = []
    for n in 1...10 {
        guard let icon = app.icon() else { fail("\(app.name) has no icon in the menu bar") }
        click(icon)
        wait(10, "\(app.name) opens") { app.isOpen() }
        // Out of the way, or it would point at a clip.
        CGWarpMouseCursorPosition(CGPoint(x: 5, y: CGDisplayBounds(CGMainDisplayID()).height - 5))
        pause(0.3)
        for _ in 0..<40 { press(125) }
        pause(2)
        open.append(app.memory())
        if n == 1 || n == 10 {
            shell("/usr/sbin/screencapture", "-x", pictures.appendingPathComponent("\(app.name)-\(n).png").path)
        }
        press(53)
        wait(10, "\(app.name) closes") { !app.isOpen() }
        pause(0.3)
    }
    pause(5)
    let after = app.memory()
    app.quit()
    print("\(app.name), while open: " + open.map { String(format: "%.1f", $0) }.joined(separator: " "))
    let sorted = open.sorted()
    return [quiet, (sorted[4] + sorted[5]) / 2, after]
}

let given = CommandLine.arguments
guard given.count == 6, let clips = Int(given[3]), let images = Int(given[4]) else {
    fail("usage: compare-memory Copylatch.app Maccy.app clips images folder")
}
let home = FileManager.default.homeDirectoryForCurrentUser
let copylatch = App(
    name: "Copylatch", id: "io.github.antka5.clipstack", bundle: URL(fileURLWithPath: given[1]),
    history: home.appendingPathComponent("Library/Application Support/Copylatch/history.sqlite"),
    count: "SELECT count(*) FROM clips",
    unread: "SELECT count(*) FROM thumbs WHERE clip NOT IN (SELECT clip FROM texts WHERE text IS NOT NULL)")
let maccy = App(
    name: "Maccy", id: "org.p0deje.Maccy", bundle: URL(fileURLWithPath: given[2]),
    history: home.appendingPathComponent(
        "Library/Containers/org.p0deje.Maccy/Data/Library/Application Support/Maccy/Storage.sqlite"),
    count: "SELECT count(*) FROM ZHISTORYITEM", unread: "SELECT count(*) FROM ZHISTORYITEM WHERE coalesce(ZTITLE, '') = ''")
let apps = [copylatch, maccy]
for app in apps {
    if app.running != nil || FileManager.default.fileExists(atPath: app.history.path) {
        fail("\(app.name) is in use here. This needs an account where it was never opened")
    }
}
guard AXIsProcessTrusted() else { fail("the terminal needs the Accessibility permission") }
let pictures = URL(fileURLWithPath: given[5])
try! FileManager.default.createDirectory(at: pictures, withIntermediateDirectories: true)

let mode = CGDisplayCopyDisplayMode(CGMainDisplayID())!
print("screen: \(mode.width) x \(mode.height) points, \(mode.pixelWidth) x \(mode.pixelHeight) pixels")
// Whatever an app does only once is done here, before measuring.
apps.forEach { $0.start() }
pause(5)
// The first time, Copylatch opens by itself.
if copylatch.isOpen() { press(53) }
maccy.quit()
// The most it allows, instead of the 200 it starts with, and no question about updates.
shell("/usr/bin/defaults", "write", maccy.id, "historySize", "-int", "\(max(200, clips))")
shell("/usr/bin/defaults", "write", maccy.id, "SUEnableAutomaticChecks", "-bool", "false")
maccy.start()
pause(3)
fill(apps, clips: clips, images: images)
apps.forEach { $0.quit() }

print("| \(clips) clips, \(images) images | Never opened | Open | Closed again |\n| --- | ---: | ---: | ---: |")
for app in apps {
    let row = measure(app, pictures: pictures).map { String(format: "%.1f MB", $0) }.joined(separator: " | ")
    print("| \(app.name) | \(row) |")
}
