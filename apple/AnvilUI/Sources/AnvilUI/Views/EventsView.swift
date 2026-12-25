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
                        Task { await store.refreshLists() }
                    }
                }

                if store.isLoadingEvents && store.events.isEmpty {
                    AnvilLoadingView("loading events…")
                } else if store.events.isEmpty {
                    AnvilEmptyState("no events")
                } else {
                    VStack(spacing: 0) {
                        ForEach(store.events, id: \.seq) { event in
                            EventRowView(event: event, canBrowse: store.capabilities.supportsBrowse) { route in
                                onNavigate(route)
                            }
                            if event.seq != store.events.last?.seq {
                                Divider().overlay(palette.line)
                            }
                        }
                    }
                    .anvilRows()
                }
            }
            .padding(16)
        }
        .background(palette.bg)
        .refreshable {
            await store.refreshLists()
        }
    }
}

struct EventRowView: View {
    @Environment(\.anvilPalette) private var palette
    let event: FfiForgeEvent
    let canBrowse: Bool
    let onNavigate: (RepoRoute) -> Void

    var body: some View {
        let row = activityRow(event: event, canBrowse: canBrowse)
        if let route = row.route(repo: event.repo) {
            Button { onNavigate(route) } label: { content(row) }.buttonStyle(.plain)
        } else {
            content(row)
        }
    }

    private func content(_ row: FfiActivityRow) -> some View {
        HStack(spacing: Metrics.inline) {
            StateIcon(mark: row.mark).font(.body).frame(minWidth: Metrics.slot, alignment: .leading)
            VStack(alignment: .leading, spacing: 4) {
                Text(event.repo).font(.subheadline.weight(.semibold)).foregroundStyle(palette.fg)
                Text([row.mark.words, row.text, row.actor.map { "· \($0)" }].compactMap(\.self).joined(separator: " "))
                    .font(.caption)
                    .foregroundStyle(row.mark.tone == .failed ? palette.red : palette.mute)
                    .lineLimit(2)
            }
            .multilineTextAlignment(.leading)
            Spacer(minLength: 0)
            Text(AnvilFormatter.ago(event.ts)).font(.caption).monospacedDigit()
                .foregroundStyle(palette.mute).fixedSize()
        }
        .padding(.vertical, Metrics.row)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}
