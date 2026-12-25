import Observation
import SwiftUI

/// Something a person can feel. Views name the event; `feedback` alone decides how it feels.
/// Pull to refresh has no event: the system refresh control plays its own light tick, and ours would double it.
public enum HapticEvent: CaseIterable, Sendable {
    case merged
    case commented
    case created
    case closedOrReopened
    case failed
    case tabChanged

    public var feedback: SensoryFeedback {
        switch self {
        case .merged, .commented, .created, .closedOrReopened: .success
        case .failed: .error
        case .tabChanged: .selection
        }
    }
}

/// Carries events from any screen or sheet to the one `sensoryFeedback` on the root view.
@MainActor
@Observable
public final class Haptics {
    public struct Pulse: Equatable, Sendable {
        public let count: Int
        public let event: HapticEvent
    }

    public private(set) var pulse: Pulse?

    public init() {}

    public func play(_ event: HapticEvent) {
        pulse = Pulse(count: (pulse?.count ?? 0) + 1, event: event)
    }

    /// Runs one user action and reports its outcome once the server has answered: `success` (nil stays
    /// silent) or `.failed`. Wrap every request of the action in one call so it is felt only once.
    public func action<T>(_ success: HapticEvent?, _ work: @MainActor () async throws -> T) async throws -> T {
        do {
            let result = try await work()
            if let success { play(success) }
            return result
        } catch {
            play(.failed)
            throw error
        }
    }

    /// The binding a tab control writes to, so only a person changing the tab is felt.
    public func tab<Value: Equatable & Sendable>(_ selection: Binding<Value>) -> Binding<Value> {
        Binding {
            selection.wrappedValue
        } set: { next in
            guard next != selection.wrappedValue else { return }
            selection.wrappedValue = next
            self.play(.tabChanged)
        }
    }
}

/// Plays haptics on iPhone only; the system decides whether they are felt.
struct HapticFeedback: ViewModifier {
    let haptics: Haptics

    func body(content: Content) -> some View {
        #if os(iOS)
        content.sensoryFeedback(trigger: haptics.pulse) { _, pulse in
            UIDevice.current.userInterfaceIdiom == .phone ? pulse?.event.feedback : nil
        }
        #else
        content
        #endif
    }
}
