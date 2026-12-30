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
func grow(_ w: NSWindow, _ h: CGFloat, buttons: Bool) {
  guard let close = w.standardWindowButton(.closeButton), let frame = w.contentView!.ancestorShared(with: close),
    let box = frame.subviews.first(where: { close.isDescendant(of: $0) }) else { print("no box"); return }
  box.setFrameSize(NSSize(width: box.frame.width, height: h)); box.setFrameOrigin(NSPoint(x: 0, y: frame.bounds.height - h))
  if buttons { moveButtons(w, h) }
}
var kept: [NSLayoutConstraint] = []
func hold(_ w: NSWindow, _ h: CGFloat, own: Bool, content: Bool) {
  guard let close = w.standardWindowButton(.closeButton), let mini = w.standardWindowButton(.miniaturizeButton), let bar = close.ancestorShared(with: mini) else { print("none"); return }
  for k in [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton] {
    let b = w.standardWindowButton(k)!
    let top = content ? w.contentView!.topAnchor : bar.topAnchor
    var c = [b.centerYAnchor.constraint(equalTo: top, constant: h / 2)]
    if own {
      c.append(b.leftAnchor.constraint(equalTo: bar.leftAnchor, constant: b.frame.minX))
      b.translatesAutoresizingMaskIntoConstraints = false
    }
    c.forEach { $0.isActive = true }; kept += c
  }
}
// What is on the screen: looked at right after every frame is handed over.
var watched: NSWindow?; var wrong: [String] = []; var frames = 0; var target: CGFloat = 26
let late = CFRunLoopObserverCreateWithHandler(nil, CFRunLoopActivity.beforeWaiting.rawValue, true, 2_000_001) { _, _ in
  guard let w = watched, let b = w.standardWindowButton(.closeButton), b.window === w else { return }
  frames += 1; let y = w.frame.height - b.convert(b.bounds, to: nil).midY
  if abs(y - target) > 0.6 { wrong.append(String(format: "%.0f", y)) }
}
CFRunLoopAddObserver(CFRunLoopGetMain(), late, .commonModes)
func seen(_ what: String) { print("   seen after \(what): \(frames) looks, wrong \(wrong.count) \(wrong.prefix(8))"); wrong = []; frames = 0 }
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
  ("held, own, bar", { bar($0); hold($0, 64, own: true, content: false) }, nil),
  ("held, own, content", { bar($0); hold($0, 64, own: true, content: true) }, nil),
  ("held, y only", { bar($0); hold($0, 64, own: false, content: false) }, nil),
  ("held late, own, bar", { bar($0) }, nil),
  ("held, own, bar 100", { bar($0); hold($0, 100, own: true, content: false) }, nil),
  ("unified, box 64", { bar($0) }, { grow($0, 64, buttons: false) }),
  ("unified, box and buttons 64", { bar($0) }, { grow($0, 64, buttons: true) }),
  ("unified, box and buttons 100", { bar($0) }, { grow($0, 100, buttons: true) }),
  ("plain, box and buttons 64", { _ in }, { grow($0, 64, buttons: true) }),
]
let only = CommandLine.arguments.dropFirst().first
print(ProcessInfo.processInfo.operatingSystemVersionString)
app.finishLaunching(); app.activate(ignoringOtherApps: true)
for (name, make, move) in all where only == nil || name == only {
  print("\n==", name)
  let w = window(100); make(w)
  target = name.hasSuffix("100") ? 50 : name == "unified" ? 26 : 32; watched = w
  w.makeKeyAndOrderFront(nil); spin(0.6); seen("showing")
  if name.hasPrefix("held late") { hold(w, 64, own: true, content: false); spin(0.2); wrong = [] }
  print("shown        ", at(w))
  if name == "unified" || name.hasPrefix("right accessory, pinned") || name.hasPrefix("unified, right accessory, pinned") { tree(w.contentView!.superview!) }
  // Moved once at the start, and then only looked at: what puts them back?
  func step(_ what: String, _ wait: Double = 0.4, _ f: () -> Void) {
    move?(w); if move != nil { print("  moved      ", at(w)) }
    f(); print(what.padding(toLength: 13, withPad: " ", startingAt: 0), at(w)); spin(wait); print("  later      ", at(w)); seen(what)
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
  // As a hand does it, on the corner. Is it put back while it goes, before what is drawn?
  if name.hasPrefix("unified") || name.hasPrefix("held") {
    step("before drag") {}
    let screen = NSScreen.screens[0].frame.height, f = w.frame
    let from = CGPoint(x: f.maxX - 2, y: screen - f.minY - 2)
    func post(_ t: CGEventType, _ p: CGPoint) { CGEvent(mouseEventSource: nil, mouseType: t, mouseCursorPosition: p, mouseButton: .left)?.post(tap: .cghidEventTap) }
    var drags: [String] = []
    let o = NotificationCenter.default.addObserver(forName: NSWindow.didResizeNotification, object: w, queue: nil) { _ in
      let a = at(w); move?(w); drags.append(String(format: "%.0f ", w.frame.width) + a + " -> " + at(w))
    }
    DispatchQueue.global().async {
      post(.mouseMoved, from); usleep(100_000); post(.leftMouseDown, from)
      for i in 1...8 { usleep(60_000); post(.leftMouseDragged, CGPoint(x: from.x - CGFloat(i * 6), y: from.y - CGFloat(i * 4))) }
      usleep(60_000); post(.leftMouseUp, CGPoint(x: from.x - 48, y: from.y - 32))
    }
    spin(1.5); NotificationCenter.default.removeObserver(o)
    print("dragged", drags.count); drags.prefix(2).forEach { print("  ", $0) }; print("after drag   ", at(w)); seen("drag")
    // A real press where the zoom button is drawn.
    move?(w); let z = w.standardWindowButton(.closeButton)!; let r = w.convertToScreen(z.convert(z.bounds, to: nil))
    let p = CGPoint(x: r.midX, y: screen - r.minY - 2); var closed = false
    let c = NotificationCenter.default.addObserver(forName: NSWindow.willCloseNotification, object: w, queue: nil) { _ in closed = true }
    DispatchQueue.global().async { post(.mouseMoved, p); usleep(200_000); post(.leftMouseDown, p); usleep(80_000); post(.leftMouseUp, p) }; spin(1.2)
    print("closed by a press at its lower edge:", closed); NotificationCenter.default.removeObserver(c)
  }
  w.orderOut(nil); spin(0.2)
}
