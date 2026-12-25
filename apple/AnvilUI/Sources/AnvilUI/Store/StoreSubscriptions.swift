import AnvilFFI
import Foundation

/// Thread-safe holder so `AnvilAppStore.deinit` can cancel UniFFI subscriptions cleanly under Swift 6.
final class SubscriptionBag: @unchecked Sendable {
    private let lock = NSLock()
    private var stateSub: StreamSubscription?
    private var streamSub: StreamSubscription?

    func setState(_ sub: StreamSubscription?) {
        let old: StreamSubscription? = lock.withLock {
            let prev = stateSub
            stateSub = sub
            return prev
        }
        old?.cancel()
    }

    func setStream(_ sub: StreamSubscription?) {
        let old: StreamSubscription? = lock.withLock {
            let prev = streamSub
            streamSub = sub
            return prev
        }
        old?.cancel()
    }

    func cancelAll() {
        let (s1, s2): (StreamSubscription?, StreamSubscription?) = lock.withLock {
            let a = stateSub
            let b = streamSub
            stateSub = nil
            streamSub = nil
            return (a, b)
        }
        s1?.cancel()
        s2?.cancel()
    }

    deinit {
        cancelAll()
    }
}

final class WeakStateObserverProxy: StateObserver, @unchecked Sendable {
    weak var store: AnvilAppStore?
    let generation: UInt64

    init(store: AnvilAppStore, generation: UInt64) {
        self.store = store
        self.generation = generation
    }

    func onSnapshot(snapshot: FfiAppSnapshot) {
        let generation = self.generation
        Task { @MainActor [weak store] in
            store?.applySnapshot(snapshot, generation: generation)
        }
    }
}

final class WeakEventListenerProxy: AnvilEventListener, @unchecked Sendable {
    weak var store: AnvilAppStore?
    let generation: UInt64

    init(store: AnvilAppStore, generation: UInt64) {
        self.store = store
        self.generation = generation
    }

    func onStateChange(state: FfiConnectionState) {
        let generation = self.generation
        Task { @MainActor [weak store] in
            store?.handleConnectionState(state, generation: generation)
        }
    }

    func onUpdate(update: FfiStreamUpdate) {
        let generation = self.generation
        Task { @MainActor [weak store] in
            store?.handleStreamUpdate(update, generation: generation)
        }
    }

    func onEnd(error: FfiError?) {
        let generation = self.generation
        Task { @MainActor [weak store] in
            store?.handleStreamEnd(error, generation: generation)
        }
    }
}

final class PromoteProgressProxy: PromoteListener, @unchecked Sendable {
    private let handler: @Sendable (FfiPromotionStep) -> Void

    init(_ handler: @escaping @Sendable (FfiPromotionStep) -> Void) {
        self.handler = handler
    }

    func onStep(step: FfiPromotionStep) {
        handler(step)
    }
}
