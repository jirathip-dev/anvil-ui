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



    private var symbol: String {
        switch event.kind {
        case "pr.merged": "arrow.triangle.merge"
        case "pr.commented", "issue.commented": "bubble.left"
        case "pr.opened", "pr.synchronize", "pr.edited": "arrow.triangle.pull"
        case "issue.opened", "issue.updated": "circle.circle"
        case "check.updated": "checkmark.circle"
        default: "waveform.path.ecg"
        }
    }

    var body: some View {
        let described = AnvilFormatter.describeEvent(event)
        let rowContent = HStack(alignment: .top, spacing: Metrics.inline) {
            Image(systemName: symbol)
                .foregroundStyle(described.checkClass == nil ? palette.link : palette.runColor(described.checkClass))
                .font(.subheadline)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 4) {
                HStack(alignment: .firstTextBaseline) {
                    if showRepo { Text(event.repo).font(.subheadline.weight(.semibold)) }
                    if !described.detail.isEmpty {
                        Text(described.detail).font(.subheadline)
                            .foregroundStyle(palette.runColor(described.checkClass))
                    }
                    if let sha = described.sha {
                        Text(sha)
                            .anvilMono(12)
                            .foregroundStyle(palette.runColor(described.checkClass))
                    }
                }
                Text("\(event.kind) · \(event.actor)").font(.caption).foregroundStyle(palette.mute)
            }
            .multilineTextAlignment(.leading)
            Spacer(minLength: 0)
            Text(AnvilFormatter.ago(event.ts)).font(.caption).foregroundStyle(palette.mute).fixedSize()
        }
        .padding(.vertical, Metrics.row)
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

extension AnvilPalette {
    func runColor(_ checkClass: FfiCheckClass?) -> Color {
        switch checkClass {
        case .ok: green
        case .warn: amber
        case .bad: red
        case .other, nil: fg
        }
    }
}
