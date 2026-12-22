import SwiftUI
#if os(iOS)
import UIKit
#endif

struct SheetEdits: ViewModifier {
    @Environment(\.dismiss) private var dismiss
    @State private var confirm = false
    var dirty: Bool
    var pending: Bool
    var label = "Cancel"

    func body(content: Content) -> some View {
        content
            .interactiveDismissDisabled(dirty || pending)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(label) {
                        if dirty { confirm = true } else { dismiss() }
                    }
                    .keyboardShortcut(.cancelAction)
                    .disabled(pending)
                }
            }
            #if os(iOS)
            .background {
                if dirty && !pending {
                    DismissAttempt { confirm = true }.frame(width: 0, height: 0)
                }
            }
            #endif
            .confirmationDialog("Discard unsaved changes?", isPresented: $confirm, titleVisibility: .visible) {
                Button("Discard", role: .destructive) { if !pending { dismiss() } }
                Button("Keep editing", role: .cancel) {}
            }
    }
}

#if os(iOS)
private struct DismissAttempt: UIViewControllerRepresentable {
    let attempt: () -> Void

    func makeUIViewController(context: Context) -> Observer { Observer() }
    func updateUIViewController(_ controller: Observer, context: Context) {
        controller.attempt = attempt
        controller.install()
    }
    static func dismantleUIViewController(_ controller: Observer, coordinator: ()) {
        controller.restore()
    }

    final class Observer: UIViewController, UIAdaptivePresentationControllerDelegate {
        var attempt: (() -> Void)?
        private weak var presentation: UIPresentationController?
        private weak var previous: (any UIAdaptivePresentationControllerDelegate)?

        override func viewDidAppear(_ animated: Bool) {
            super.viewDidAppear(animated)
            install()
        }

        func install() {
            guard viewIfLoaded?.window != nil else { return }
            var host = parent
            while host?.parent != nil { host = host?.parent }
            guard let sheet = host?.presentationController, sheet.delegate !== self else { return }
            presentation = sheet
            previous = sheet.delegate
            sheet.delegate = self
        }

        func restore() {
            if presentation?.delegate === self { presentation?.delegate = previous }
        }

        func presentationControllerShouldDismiss(_ presentationController: UIPresentationController) -> Bool { false }
        func presentationControllerDidAttemptToDismiss(_ presentationController: UIPresentationController) { attempt?() }
        func presentationControllerDidDismiss(_ presentationController: UIPresentationController) {
            previous?.presentationControllerDidDismiss?(presentationController)
        }
    }
}
#endif
