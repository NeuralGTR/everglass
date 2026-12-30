import AppKit
let app = NSApplication.shared
app.setActivationPolicy(.regular)
setvbuf(stdout, nil, _IONBF, 0)
func spin(_ s: Double) {
  let end = Date().addingTimeInterval(s)
  while Date() < end {
    if let e = app.nextEvent(matching: .any, until: Date().addingTimeInterval(0.02), inMode: .default, dequeue: true) { app.sendEvent(e) }
  }
}
func window(_ x: CGFloat) -> NSWindow {
  let w = NSWindow(contentRect: NSRect(x: x, y: 200, width: 700, height: 400), styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView], backing: .buffered, defer: false)
  w.titlebarAppearsTransparent = true; w.titleVisibility = .hidden; w.isReleasedWhenClosed = false
  w.collectionBehavior = [.fullScreenPrimary]
  return w
}
func bar(_ w: NSWindow) { w.toolbar = NSToolbar(); w.toolbarStyle = .unified; w.titlebarSeparatorStyle = .none }
func accessory(_ w: NSWindow, _ at: NSLayoutConstraint.Attribute, _ h: CGFloat, pin: Bool, adjusts: Bool = true) {
  let c = NSTitlebarAccessoryViewController(); let v = NSView(frame: NSRect(x: 0, y: 0, width: 1, height: h))
  if pin { v.translatesAutoresizingMaskIntoConstraints = false; v.heightAnchor.constraint(equalToConstant: h).isActive = true; v.widthAnchor.constraint(equalToConstant: 1).isActive = true }
  c.view = v; c.layoutAttribute = at; c.automaticallyAdjustsSize = adjusts; w.addTitlebarAccessoryViewController(c)
}
func at(_ w: NSWindow) -> String {
  [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton].map { k in
    guard let b = w.standardWindowButton(k), b.window != nil else { return "none" }
    let r = b.convert(b.bounds, to: nil), top = b.window!.frame.height
    let frame = w.contentView!.superview!
    let deep = NSPoint(x: r.midX, y: r.minY + 2)
    let hit = b.window === w ? frame.hitTest(frame.superview?.convert(deep, from: nil) ?? deep) : nil
    return String(format: "%.1f,%.1f %.0fx%.0f %@", r.midX, top - r.midY, r.width, r.height, hit === b ? "hit" : "MISS \(hit.map { String(describing: type(of: $0)) } ?? "-")")
  }.joined(separator: " | ") + String(format: "  content top %.1f", w.frame.height - w.contentLayoutRect.maxY)
}
func tree(_ v: NSView, _ d: Int = 0) {
  if d > 5 { return }
  print(String(repeating: "  ", count: d), type(of: v), v.frame, "auto", v.translatesAutoresizingMaskIntoConstraints, "constraints", v.constraints.count, "clips", v.clipsToBounds)
  v.subviews.forEach { tree($0, d + 1) }
}
var moves: [String: (NSWindow) -> Void] = [:]
let H: CGFloat = 64
func moveButtons(_ w: NSWindow, _ h: CGFloat) {
  for k in [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton] {
    guard let b = w.standardWindowButton(k), let s = b.superview else { continue }
    let y = w.frame.height - h / 2
    let p = s.convert(NSPoint(x: 0, y: y), from: nil).y
    b.setFrameOrigin(NSPoint(x: b.frame.minX, y: p - b.frame.height / 2))
  }
}
let all: [(String, (NSWindow) -> Void, ((NSWindow) -> Void)?)] = [
  ("plain", { _ in }, nil),
  ("unified", { bar($0) }, nil),
  ("right accessory, frame", { accessory($0, .right, H, pin: false) }, nil),
  ("right accessory, pinned", { accessory($0, .right, H, pin: true) }, nil),
  ("left accessory, pinned", { accessory($0, .left, H, pin: true) }, nil),
  ("unified, right accessory, frame", { bar($0); accessory($0, .right, H, pin: false) }, nil),
  ("unified, right accessory, pinned", { bar($0); accessory($0, .right, H, pin: true) }, nil),
  ("unified, right accessory, pinned, not adjusted", { bar($0); accessory($0, .right, H, pin: true, adjusts: false) }, nil),
  ("unified, moved 64", { bar($0) }, { moveButtons($0, 64) }),
  ("unified, moved 100", { bar($0) }, { moveButtons($0, 100) }),
]
let only = CommandLine.arguments.dropFirst().first
print(ProcessInfo.processInfo.operatingSystemVersionString)
app.finishLaunching(); app.activate(ignoringOtherApps: true)
for (name, make, move) in all where only == nil || name == only {
  print("\n==", name)
  let w = window(100); make(w)
  w.makeKeyAndOrderFront(nil); spin(0.6)
  print("shown        ", at(w))
  if name == "unified" || name.hasPrefix("right accessory, pinned") || name.hasPrefix("unified, right accessory, pinned") { tree(w.contentView!.superview!) }
  // Moved once at the start, and then only looked at: what puts them back?
  func step(_ what: String, _ wait: Double = 0.4, _ f: () -> Void) {
    move?(w); if move != nil { print("  moved      ", at(w)) }
    f(); print(what.padding(toLength: 13, withPad: " ", startingAt: 0), at(w)); spin(wait); print("  later      ", at(w))
  }
  step("nothing") {}
  step("size") { w.setContentSize(NSSize(width: 800, height: 450)) }
  step("title") { w.title = "Another" }
  step("dark") { w.appearance = NSAppearance(named: .darkAqua) }
  step("light") { w.appearance = NSAppearance(named: .aqua) }
  let other = window(400)
  step("focus lost") { other.makeKeyAndOrderFront(nil) }
  step("focus back") { other.orderOut(nil); w.makeKeyAndOrderFront(nil) }
  step("full screen", 2.5) { w.toggleFullScreen(nil) }
  step("and back", 2.5) { w.toggleFullScreen(nil) }
  step("zoomed", 1) { w.zoom(nil) }
  w.orderOut(nil); spin(0.2)
}
