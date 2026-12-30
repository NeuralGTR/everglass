// Looks from outside whether the buttons of macOS are in the middle of an app's top row, whatever happens to its window, and
// whether they answer a press where they are drawn. Usage: buttons path/to/buttons. It needs to be allowed to use
// accessibility, and moves the mouse: it is for a machine that no one is at.
import AppKit

setvbuf(stdout, nil, _IONBF, 0)
let app = Process(), said = Pipe()
app.executableURL = URL(fileURLWithPath: CommandLine.arguments[1])
app.standardInput = said
try app.run()
let it = AXUIElementCreateApplication(app.processIdentifier)
var bad = 0

func tell(_ line: String) { said.fileHandleForWriting.write(Data((line + "\n").utf8)); rest(0.8) }
func rest(_ seconds: Double) { RunLoop.main.run(until: Date().addingTimeInterval(seconds)) }
func check(_ what: String, _ right: Bool, _ found: String) {
  print(right ? "ok   " : "WRONG", what, found)
  if !right { bad += 1 }
}
func ask(_ e: AXUIElement, _ name: String) -> CFTypeRef? {
  var v: CFTypeRef?
  return AXUIElementCopyAttributeValue(e, name as CFString, &v) == .success ? v : nil
}
func rect(_ e: AXUIElement) -> CGRect {
  var at = CGPoint.zero, size = CGSize.zero
  if let v = ask(e, kAXPositionAttribute) { AXValueGetValue(v as! AXValue, .cgPoint, &at) }
  if let v = ask(e, kAXSizeAttribute) { AXValueGetValue(v as! AXValue, .cgSize, &size) }
  return CGRect(origin: at, size: size)
}
func windows() -> [AXUIElement] { ask(it, kAXWindowsAttribute) as? [AXUIElement] ?? [] }
func window(_ title: String? = nil) -> AXUIElement? {
  windows().first { title == nil ? ask($0, kAXTitleAttribute) as? String != "Second" : ask($0, kAXTitleAttribute) as? String == title }
}
let names = [kAXCloseButtonAttribute, kAXMinimizeButtonAttribute, kAXZoomButtonAttribute]
func buttons(_ w: AXUIElement) -> [CGRect] { names.compactMap { ask(w, $0) }.map { rect($0 as! AXUIElement) } }
func set(_ w: AXUIElement, size: CGSize) {
  var s = size
  AXUIElementSetAttributeValue(w, kAXSizeAttribute as CFString, AXValueCreate(.cgSize, &s)!); rest(0.6)
}
func set(_ w: AXUIElement, at: CGPoint) {
  var p = at
  AXUIElementSetAttributeValue(w, kAXPositionAttribute as CFString, AXValueCreate(.cgPoint, &p)!); rest(1)
}
/// All three as far from the top edge as wanted, and as far from the side as the system has them.
func look(_ what: String, _ w: AXUIElement?, _ middle: CGFloat) {
  guard let w else { return check(what, false, "no window") }
  let frame = rect(w), all = buttons(w).map { CGPoint(x: $0.midX - frame.minX, y: $0.midY - frame.minY) }
  let right = all.count == 3 && zip(all, [26, 49, 72] as [CGFloat]).allSatisfy { abs($0.y - middle) < 0.6 && abs($0.x - $1) < 1.6 }
  check(what, right, "wanted \(middle), found " + all.map { String(format: "%.1f,%.1f", $0.x, $0.y) }.joined(separator: " "))
}
func mouse(_ kind: CGEventType, _ p: CGPoint) {
  CGEvent(mouseEventSource: nil, mouseType: kind, mouseCursorPosition: p, mouseButton: .left)?.post(tap: .cghidEventTap)
}
func press(_ p: CGPoint) { mouse(.mouseMoved, p); rest(0.2); mouse(.leftMouseDown, p); rest(0.1); mouse(.leftMouseUp, p); rest(1) }
func dark(_ on: Bool) {
  let s = NSAppleScript(source: "tell application \"System Events\" to tell appearance preferences to set dark mode to \(on)")
  var e: NSDictionary?
  s?.executeAndReturnError(&e); rest(1.5)
  let now = UserDefaults.standard.persistentDomain(forName: UserDefaults.globalDomain)?["AppleInterfaceStyle"] as? String == "Dark"
  check("the system is \(on ? "dark" : "light")", e == nil && now == on, "\(e ?? [:])")
}

for _ in 0..<60 where window() == nil { rest(0.25) }
rest(1)
print(ProcessInfo.processInfo.operatingSystemVersionString, NSScreen.screens.map { "\($0.frame) x\($0.backingScaleFactor)" })
look("the first showing", window(), 32)
guard let w = window() else { app.terminate(); exit(1) }
set(w, at: CGPoint(x: 80, y: 90)); set(w, size: CGSize(width: 640, height: 420)); look("another size", w, 32)

// As a hand does it, on the lower right corner. The upper left one stays, so what is seen while it goes is not out of step.
let before = rect(w), corner = CGPoint(x: before.maxX - 2, y: before.maxY - 2)
mouse(.mouseMoved, corner); rest(0.2); mouse(.leftMouseDown, corner)
var looks = 0, away: [CGFloat] = []
for i in 1...30 {
  mouse(.leftMouseDragged, CGPoint(x: corner.x + CGFloat(i * 4), y: corner.y + CGFloat(i * 2))); rest(0.02)
  let y = buttons(w).map { $0.midY - rect(w).minY }
  looks += 1; away += y.filter { abs($0 - 32) > 0.6 }
}
mouse(.leftMouseUp, CGPoint(x: corner.x + 120, y: corner.y + 60)); rest(0.6)
check("the hand made it larger", rect(w).width > before.width + 60, "\(before.width) to \(rect(w).width)")
check("while it was dragged", away.isEmpty, "\(looks) looks, away \(away.prefix(6))")
look("after that", w, 32)

for on in [true, false] {
  AXUIElementSetAttributeValue(w, "AXFullScreen" as CFString, on as CFBoolean); rest(3)
  check(on ? "in full screen" : "out of full screen", ask(w, "AXFullScreen") as? Bool == on, "")
}
look("full screen and back", w, 32)
tell("title"); check("the title", ask(w, kAXTitleAttribute) as? String == "Another title", ""); look("another title", w, 32)
dark(true); look("dark", w, 32); dark(false); look("light", w, 32)
tell("fixed"); look("of one size only", w, 32); tell("loose"); look("of any size again", w, 32)
tell("second"); look("a further window", window("Second"), 32); look("the first, without the focus", w, 32)
AXUIElementPerformAction(w, kAXRaiseAction as CFString); rest(0.6); look("with the focus again", w, 32)
AXUIElementSetAttributeValue(w, kAXMinimizedAttribute as CFString, true as CFBoolean); rest(1.5)
AXUIElementSetAttributeValue(w, kAXMinimizedAttribute as CFString, false as CFBoolean); rest(1.5); look("out of the Dock", w, 32)
if NSScreen.screens.count > 1 {
  let s = NSScreen.screens[1], main = NSScreen.screens[0].frame.height
  set(w, at: CGPoint(x: s.frame.minX + 60, y: main - s.frame.maxY + 60)); look("on a screen with a scale of \(s.backingScaleFactor)", w, 32)
  set(w, size: CGSize(width: 600, height: 380)); look("another size there", w, 32)
  set(w, at: CGPoint(x: 80, y: 90)); look("back on the first screen", w, 32)
} else {
  print("     There is only one screen, so another one was not tried.")
}
tell("40"); look("a lower row", w, 20)
tell("zoom"); look("everything larger", w, 25)
tell("usual"); look("as the system has it", w, 26)
tell("80"); look("100 on the screen", w, 50); look("100 in the further window", window("Second"), 50)

// Below where the title bar of the system's own apps ends.
if let second = window("Second"), let close = buttons(second).first {
  AXUIElementPerformAction(second, kAXRaiseAction as CFString); rest(0.6)
  let p = CGPoint(x: close.midX, y: close.maxY - 2)
  press(p); check("a press closes the further window", window("Second") == nil, "\(p.y - rect(second).minY) below the edge")
}
/// What comes to the screen while the mouse rests on the green button.
func menu(_ w: AXUIElement) -> [String] {
  guard let green = buttons(w).last else { return [] }
  func all() -> [Int: String] {
    let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
    return Dictionary(uniqueKeysWithValues: list.map { ($0["kCGWindowNumber"] as! Int, "\($0["kCGWindowOwnerName"] ?? "") \($0["kCGWindowLayer"] ?? "")") })
  }
  mouse(.mouseMoved, CGPoint(x: 300, y: 300)); rest(0.5)
  let had = all()
  for i in 0..<20 { mouse(.mouseMoved, CGPoint(x: green.midX - 5 + CGFloat(i) / 4, y: green.midY)); rest(0.05) }
  rest(3)
  let new = all().filter { had[$0.key] == nil }.map(\.value)
  mouse(.mouseMoved, CGPoint(x: 300, y: 300)); rest(1.5)
  return new
}
AXUIElementPerformAction(w, kAXRaiseAction as CFString); rest(0.6)
let here = menu(w)
tell("usual"); look("as the system has it, once more", w, 26)
let there = menu(w)
tell("80"); check("the green button shows its menu as usual", here.isEmpty == there.isEmpty, "\(here), and where the system has it \(there)")
if let close = buttons(w).first { press(CGPoint(x: close.midX, y: close.maxY - 2)) }
rest(1)
check("a press closes the app", !app.isRunning, "")
if app.isRunning { app.terminate() }
print(bad == 0 ? "The buttons stay in the middle." : "\(bad) wrong")
exit(bad == 0 ? 0 : 1)
