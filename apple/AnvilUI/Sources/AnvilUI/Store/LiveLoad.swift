import Foundation
import SwiftUI

/// Orders overlapping loads of one list so an older reply never replaces a newer one.
struct LoadOrder {
    private var asked: UInt64 = 0
    private var shown: UInt64 = 0

    mutating func begin() -> UInt64 {
        asked &+= 1
        return asked
    }

    mutating func accept(_ ticket: UInt64) -> Bool {
        guard ticket > shown else { return false }
        shown = ticket
        return true
    }
}

/// Tells open screens that a refresh is due; signals that arrive while a screen is busy become one.
@MainActor
final class RefreshSignals {
    private var screens: [UUID: AsyncStream<Void>.Continuation] = [:]

    func subscribe() -> AsyncStream<Void> {
        let id = UUID()
        let (signals, screen) = AsyncStream.makeStream(of: Void.self, bufferingPolicy: .bufferingNewest(1))
        screens[id] = screen
        screen.onTermination = { [weak self] _ in
            Task { @MainActor [weak self] in self?.screens[id] = nil }
        }
        return signals
    }

    func send() {
        screens.values.forEach { $0.yield() }
    }
}

extension View {
    /// Loads now, when `id` changes and when the app connects again, then refreshes on every live update without cutting a running load short.
    func liveLoad(
        _ store: AnvilAppStore,
        id: String,
        load: @escaping @MainActor () async -> Void,
        refresh: (@MainActor () async -> Void)? = nil
    ) -> some View {
        task(id: "\(store.connection):\(id)") {
            let signals = store.refreshSignals.subscribe()
            await load()
            for await _ in signals {
                await (refresh ?? load)()
            }
        }
    }
}
