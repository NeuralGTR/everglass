import AppKit
// The same with an app of the system, and by asking for the menu.
func rest(_ s: Double) { RunLoop.main.run(until: Date().addingTimeInterval(s)) }
let p = Process(); p.executableURL = URL(fileURLWithPath: "/usr/bin/open"); p.arguments = ["-a", "TextEdit", "/etc/hosts"]; try p.run(); rest(6)
let t = NSRunningApplication.runningApplications(withBundleIdentifier: "com.apple.TextEdit").first!; t.activate(); rest(1)
func ask(_ e: AXUIElement, _ n: String) -> CFTypeRef? { var v: CFTypeRef?; return AXUIElementCopyAttributeValue(e, n as CFString, &v) == .success ? v : nil }
let ax = AXUIElementCreateApplication(t.processIdentifier)
let w = (ask(ax, "AXWindows") as! [AXUIElement])[0], z = ask(w, "AXZoomButton") as! AXUIElement
var at = CGPoint.zero, size = CGSize.zero
AXValueGetValue(ask(z, "AXPosition") as! AXValue, .cgPoint, &at); AXValueGetValue(ask(z, "AXSize") as! AXValue, .cgSize, &size)
func list() -> Set<String> { Set((CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]]).map { "\($0["kCGWindowNumber"]!) \($0["kCGWindowOwnerName"] ?? "")" }) }
let had = list()
for i in 0..<20 { CGEvent(mouseEventSource: nil, mouseType: .mouseMoved, mouseCursorPosition: CGPoint(x: at.x + 2 + CGFloat(i) / 3, y: at.y + size.height / 2), mouseButton: .left)?.post(tap: .cghidEventTap); rest(0.05) }
rest(3); print("TextEdit, resting:", list().subtracting(had))
var names: CFArray?; AXUIElementCopyActionNames(z, &names); print("actions", names as Any)
print("show", AXUIElementPerformAction(z, "AXShowMenu" as CFString).rawValue); rest(2); print("TextEdit, asked:", list().subtracting(had))
