#if os(macOS)
import AppKit
import SwiftUI

/// Shows a view in a window that is never on screen, with its accessibility tree built.
@MainActor
func hosted(_ view: some View) -> NSWindow {
    let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 600, height: 900), styleMask: [.borderless],
                          backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    window.contentView = NSHostingView(rootView: view)
    NSApplication.shared.accessibilitySetValue(true, forAttribute: .init(rawValue: "AXEnhancedUserInterface"))
    return window
}

@MainActor
func element(in window: NSWindow, named name: String) -> NSObject? {
    var open: [NSObject] = window.contentView.map { [$0] } ?? []
    while let node = open.popLast() {
        let texts = ["accessibilityLabel", "accessibilityTitle", "accessibilityValue"]
            .filter { node.responds(to: Selector($0)) }
            .compactMap { node.value(forKey: $0) }
        if texts.contains(where: { "\($0)".contains(name) }) { return node }
        guard node.responds(to: Selector(("accessibilityChildren"))) else { continue }
        open += node.value(forKey: "accessibilityChildren") as? [NSObject] ?? []
    }
    return nil
}

@MainActor
func settle(_ window: NSWindow, until condition: () -> Bool) async -> Bool {
    let deadline = ContinuousClock.now + .seconds(10)
    while !condition() {
        if ContinuousClock.now >= deadline { return false }
        window.layoutIfNeeded()
        await Task.yield()
    }
    return true
}
#endif
