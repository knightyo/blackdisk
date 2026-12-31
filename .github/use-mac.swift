// Uses Blackdisk on a Mac like a person would: finds buttons by their name, clicks
// them with the mouse and checks what happened. Only for the test machines of GitHub,
// because it deletes a file and empties the Trash.
//
// swiftc use-mac.swift -o use-mac && ./use-mac <process id> <folder with film.mkv>
import AppKit
import ApplicationServices

let pid = pid_t(CommandLine.arguments[1])!
let folder = CommandLine.arguments[2]
let film = folder + "/blackdisk-film.mkv"
let blackdisk = AXUIElementCreateApplication(pid)
var failed = 0

func value(_ e: AXUIElement, _ name: String) -> AnyObject? {
    var v: AnyObject?
    return AXUIElementCopyAttributeValue(e, name as CFString, &v) == .success ? v : nil
}
func text(_ e: AXUIElement, _ name: String) -> String { value(e, name) as? String ?? "" }

/// Every element of an app, from the outside in
func all(_ root: AXUIElement) -> [AXUIElement] {
    var found: [AXUIElement] = [], next = [root]
    while let e = next.popLast(), found.count < 20_000 {
        found.append(e)
        next += ((value(e, "AXChildren") as? [AXUIElement]) ?? []).reversed()
    }
    return found
}
func names(_ e: AXUIElement) -> [String] { ["AXTitle", "AXDescription", "AXValue"].map { text(e, $0) }.filter { !$0.isEmpty } }

func find(_ role: String, _ name: String, exact: Bool = false, in app: AXUIElement = blackdisk) -> AXUIElement? {
    // A button that can be on or off is a checkbox to a Mac
    let roles = role == "AXButton" ? [role, "AXCheckBox"] : [role]
    return all(app).first { e in roles.contains(text(e, "AXRole")) && names(e).contains { exact ? $0 == name : $0.hasPrefix(name) } }
}
func wait<T>(_ seconds: Double, _ look: () -> T?) -> T? {
    let end = Date().addingTimeInterval(seconds)
    while true {
        if let found = look() { return found }
        if Date() > end { return nil }
        usleep(250_000)
    }
}
func frame(_ e: AXUIElement) -> CGRect {
    var at = CGPoint.zero, size = CGSize.zero
    if let p = value(e, "AXPosition") { AXValueGetValue(p as! AXValue, .cgPoint, &at) }
    if let s = value(e, "AXSize") { AXValueGetValue(s as! AXValue, .cgSize, &size) }
    return CGRect(origin: at, size: size)
}
func mouse(_ e: AXUIElement, right: Bool = false) {
    let f = frame(e), at = CGPoint(x: f.midX, y: f.midY)
    let steps: [CGEventType] = right ? [.mouseMoved, .rightMouseDown, .rightMouseUp] : [.mouseMoved, .leftMouseDown, .leftMouseUp]
    for step in steps {
        CGEvent(mouseEventSource: nil, mouseType: step, mouseCursorPosition: at, mouseButton: right ? .right : .left)?.post(tap: .cghidEventTap)
        usleep(80_000)
    }
}
func key(_ code: CGKeyCode, _ flags: CGEventFlags = []) {
    for down in [true, false] {
        let e = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down)
        e?.flags = flags
        e?.post(tap: .cghidEventTap)
        usleep(50_000)
    }
}
func type(_ words: String) {
    for c in words.utf16 {
        for down in [true, false] {
            let e = CGEvent(keyboardEventSource: nil, virtualKey: 0, keyDown: down)
            e?.flags = []
            e?.keyboardSetUnicodeString(stringLength: 1, unicodeString: [c])
            e?.post(tap: .cghidEventTap)
        }
        usleep(20_000)
    }
}
@discardableResult func run(_ tool: String, _ args: String...) -> Int32 {
    let p = Process()
    p.executableURL = URL(fileURLWithPath: tool)
    p.arguments = args
    try? p.run()
    p.waitUntilExit()
    return p.terminationStatus
}
func shot(_ name: String) { run("/usr/sbin/screencapture", "-x", "shots/\(name).png") }
func check(_ what: String, _ ok: Bool) {
    print(ok ? "ok    \(what)" : "WRONG \(what)")
    if !ok {
        failed += 1
        shot("wrong-\(failed)")
        print("      on screen: " + all(blackdisk).filter { ["AXButton", "AXStaticText"].contains(text($0, "AXRole")) }.compactMap { names($0).first }.prefix(60).joined(separator: " | "))
    }
}
func click(_ name: String, exact: Bool = false, seconds: Double = 6) {
    let button = wait(seconds) { find("AXButton", name, exact: exact) }
    if let button { mouse(button) }
    check("click \(name)", button != nil)
}
/// macOS asks whether the app may look into Documents and so on. Says yes, like most people.
var asked = 0
func answer() {
    for app in NSWorkspace.shared.runningApplications where ["com.apple.UserNotificationCenter", "com.apple.CoreServicesUIAgent"].contains(app.bundleIdentifier ?? "") {
        let there = AXUIElementCreateApplication(app.processIdentifier)
        if let yes = find("AXButton", "Allow", exact: true, in: there) ?? find("AXButton", "OK", exact: true, in: there) {
            asked += 1
            print("      macOS asks: " + all(there).filter { text($0, "AXRole") == "AXStaticText" }.compactMap { names($0).first }.joined(separator: " / "))
            shot("asked-\(asked)")
            mouse(yes)
            usleep(700_000)
        }
    }
}
func exists(_ path: String) -> Bool { FileManager.default.fileExists(atPath: path) }

print("may use the mouse and keyboard: \(AXIsProcessTrusted())")
let window = wait(20) { (value(blackdisk, "AXWindows") as? [AXUIElement])?.first }
check("the window opens", window != nil && wait(15) { find("AXButton", "Scan", exact: true) } != nil)
shot("1-home")
if let window, let screen = NSScreen.main {
    let f = frame(window), s = screen.frame, v = screen.visibleFrame
    let room = CGRect(x: v.minX, y: s.height - v.maxY, width: v.width, height: v.height)
    check("the window \(f) fits in \(room)", room.insetBy(dx: -1, dy: -1).contains(f))
}

let start = Date()
click("Scan", exact: true)
let done: Bool? = wait(300) { answer(); return find("AXButton", "Rescan") != nil ? true : nil }
check("the whole drive is scanned in \(Int(Date().timeIntervalSince(start))) s", done == true)
sleep(2)
shot("2-rings")
for (i, name) in ["What grew", "Folder tree", "File types", "Biggest files"].enumerated() {
    click(name, exact: true)
    sleep(2)
    check("\(name) shows its title", find("AXHeading", name) != nil || find("AXStaticText", name) != nil)
    shot("\(i + 3)-\(name.replacingOccurrences(of: " ", with: "-").lowercased())")
}

let finder = NSWorkspace.shared.runningApplications.first { $0.bundleIdentifier == "com.apple.finder" }!
func inFinder(_ name: String) -> Bool {
    let there = AXUIElementCreateApplication(finder.processIdentifier)
    return wait(8) { ((value(there, "AXWindows") as? [AXUIElement]) ?? []).contains { text($0, "AXTitle").hasSuffix(name) } ? true : nil } == true
}

/// Finds the film in the list and puts it in the bar
func pick() {
    let field = wait(5) { find("AXTextField", "Search files") ?? all(blackdisk).first { text($0, "AXSubrole") == "AXSearchField" || text($0, "AXRole") == "AXTextField" } }
    check("the search field is there", field != nil)
    if let field { mouse(field) }
    key(0, .maskCommand)
    type("blackdisk-film")
    // The rows still move until only the film is left
    let alone = wait(8) { all(blackdisk).filter { names($0).contains { $0.hasPrefix("Add to the basket") } }.count == 1 ? true : nil }
    check("the search leaves only the film", alone == true)
    click("Add to the basket: blackdisk-film.mkv")
}
func delete() {
    click("Delete ")
    sleep(1)
    shot("7-question")
    click("Delete", exact: true)
    check("the film is gone from its folder", wait(8) { exists(film) ? nil : true } == true)
}
pick()
delete()
click("Undo", exact: true)
check("undo brings the film back", wait(8) { exists(film) ? true : nil } == true)
sleep(1)
shot("8-undone")

if let row = wait(6, { find("AXStaticText", "blackdisk-film.mkv") }) {
    mouse(row, right: true)
    click("Show in Finder", exact: true)
    check("Finder opens the folder", inFinder((folder as NSString).lastPathComponent))
    shot("9-finder")
} else {
    check("the film is in the list again", false)
}
NSRunningApplication(processIdentifier: pid)?.activate()
sleep(1)

pick()
delete()
click("Empty Trash", seconds: 12)
click("Empty", exact: true)
check("the Trash is empty", wait(10) { find("AXButton", "Empty Trash") == nil && find("AXStaticText", "Emptying") == nil ? true : nil } == true)
sleep(1)
shot("10-emptied")

// A normal Mac keeps apps out of the Trash. These machines don't, so close it by hand
let trash = NSHomeDirectory() + "/.Trash"
run("/bin/chmod", "311", trash)
finder.activate()
sleep(1)
NSRunningApplication(processIdentifier: pid)?.activate()
check("a closed Trash gets another button", wait(8) { find("AXButton", "Open Trash") } != nil)
// Finder may always look inside, so it is open again for the click
run("/bin/chmod", "700", trash)
click("Open Trash", exact: true)
check("Finder opens the Trash", inFinder("Trash"))
shot("10-open-trash")
NSRunningApplication(processIdentifier: pid)?.activate()
sleep(1)

click("Drives", exact: true)
click("Choose", exact: true)
sleep(3)
shot("11-choose")
key(5, [.maskCommand, .maskShift])
sleep(1)
type(folder)
sleep(1)
key(36)
sleep(2)
shot("12-chosen")
key(36)
check("one folder is scanned", wait(20) { answer(); return find("AXButton", "Rescan") != nil && find("AXButton", "Add to the basket: second.bin") != nil ? true : nil } == true)

try? FileManager.default.copyItem(atPath: folder + "/second.bin", toPath: folder + "/copy of second.bin")
click("Rescan", exact: true)
check("the copy is seen", wait(20) { find("AXButton", "Add to the basket: copy of second.bin") != nil ? true : nil } == true)
click("Duplicates", exact: true)
click("Look for duplicates", exact: true)
check("the duplicate is found", wait(30) { find("AXButton", "Keep one of each", exact: true) } != nil)
sleep(1)
shot("13-duplicates")
click("Free up space", exact: true)
sleep(1)
shot("14-how-much")
click("5 GB", exact: true)
check("one of the two copies is marked", wait(20) { all(blackdisk).filter { names($0).contains { $0.hasPrefix("Take out of the basket") } }.count == 1 ? true : nil } == true)
sleep(1)
shot("15-free-up-space")
shot("13-folder")

run("/bin/ps", "-axo", "rss,comm")
if let window, let close = value(window, "AXCloseButton") { mouse(close as! AXUIElement) }
check("the red button closes the app", wait(8) { kill(pid, 0) != 0 ? true : nil } == true)
print(failed == 0 ? "everything works" : "\(failed) things went wrong")
exit(failed == 0 ? 0 : 1)
