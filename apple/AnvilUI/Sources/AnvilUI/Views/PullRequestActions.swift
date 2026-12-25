import SwiftUI

/// Swipe actions of a pull request in a list. A full swipe runs none of them.
struct PullRequestActions: ViewModifier {
    let files: () -> Void
    /// Opens the confirmation. Nil while merging is not offered.
    let merge: (() -> Void)?

    func body(content: Content) -> some View {
        content.swipeActions(edge: .trailing, allowsFullSwipe: false) {
            Button(action: files) { Label("Files", systemImage: "doc.text") }
                .tint(AnvilPalette.cleanLight.mute)
            if let merge {
                Button(action: merge) { Label("Merge", systemImage: "arrow.triangle.merge") }
                    .tint(AnvilPalette.cleanLight.green)
            }
        }
    }
}
