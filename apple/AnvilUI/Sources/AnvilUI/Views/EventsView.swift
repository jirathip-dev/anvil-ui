import AnvilFFI
import SwiftUI

/// Live forge events feed matching `dist/@/views/events.js`.
public struct EventsView: View {
    @Environment(\.anvilPalette) private var palette
    let store: AnvilAppStore
    let onNavigate: (RepoRoute) -> Void

    public init(store: AnvilAppStore, onNavigate: @escaping (RepoRoute) -> Void) {
        self.store = store
        self.onNavigate = onNavigate
    }

    public var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 10) {
                if let error = store.lastError {
                    AnvilErrorBanner(error) {
                        Task { await store.refreshTopLevel() }
                    }
                }

                if store.isLoadingEvents && store.events.isEmpty {
                    AnvilLoadingView("loading events…")
                } else if store.events.isEmpty {
                    AnvilEmptyState("no events")
                } else {
                    VStack(spacing: 0) {
                        ForEach(store.events, id: \.seq) { event in
                            EventRowView(event: event, showRepo: true) { route in
                                onNavigate(route)
                            }
                            if event.seq != store.events.last?.seq {
                                Divider().overlay(palette.line)
                            }
                        }
                    }
                    .anvilCard(palette)
                }
            }
            .padding(16)
        }
        .background(palette.bg)
        .refreshable {
            await store.refreshTopLevel()
        }
    }
}

struct EventRowView: View {
    @Environment(\.anvilPalette) private var palette
    let event: FfiForgeEvent
    let showRepo: Bool
    let onNavigate: (RepoRoute) -> Void

    private func detailColor(_ checkClass: FfiCheckClass?) -> Color {
        switch checkClass {
        case .ok: palette.green
        case .warn: palette.amber
        case .bad: palette.red
        case .other, nil: palette.fg
        }
    }

    var body: some View {
        let described = AnvilFormatter.describeEvent(event)
        let rowContent = HStack(alignment: .top, spacing: 10) {
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 5) {
                    if showRepo {
                        Text(event.repo)
                            .anvilMono(12, weight: .bold)
                            .foregroundStyle(palette.fg)
                    }
                    Text(event.kind)
                        .anvilMono(12, weight: .semibold)
                        .foregroundStyle(palette.cyan)
                    if !described.detail.isEmpty {
                        Text(described.detail)
                            .font(.system(size: 12))
                            .foregroundStyle(detailColor(described.checkClass))
                            .lineLimit(2)
                    }
                    if let sha = described.sha {
                        Text(sha)
                            .anvilMono(12)
                            .foregroundStyle(detailColor(described.checkClass))
                    }
                }
                Text(event.actor)
                    .anvilMono(11)
                    .foregroundStyle(palette.mute)
            }
            Spacer()
            Text(AnvilFormatter.ago(event.ts))
                .anvilMono(11)
                .foregroundStyle(palette.mute)
        }
        .padding(.vertical, 9)
        .contentShape(Rectangle())

        if let target = described.target {
            Button {
                switch target {
                case let .issue(repo, number):
                    onNavigate(.issue(repo: repo, number: number))
                case let .pullRequest(repo, number):
                    onNavigate(.pullRequest(repo: repo, number: number))
                }
            } label: {
                rowContent
            }
            .buttonStyle(.plain)
        } else {
            rowContent
        }
    }
}
