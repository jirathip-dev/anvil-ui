import AnvilFFI
import SwiftUI

/// The failing pull requests of one connection, so another server never shows them.
struct FailingPulls {
    let connection: UInt64
    let known: FfiFailingPrs
}

extension AnvilAppStore {
    /// Changes when the app connects again, possibly to another server.
    var connection: UInt64 { imageRound.connection }

    /// Loads the failing pull requests of every repository; nil before the first connection.
    func loadFailingPulls() async -> FailingPulls? {
        let asked = connection
        guard let known = await (try? requireClient())?.failingPrs(), asked == connection else { return nil }
        return FailingPulls(connection: asked, known: known)
    }
}

/// Starts Repos with the pull requests whose checks failed. Draws nothing when there are none.
struct NeedsLookSection: View {
    @Environment(\.anvilPalette) private var palette
    let failing: FfiFailingPrs
    let retry: () -> Void
    let onOpen: (RepoRoute) -> Void

    @State private var showAll = false

    var body: some View {
        if let problem = failing.problem {
            AnvilErrorBanner(problem, retry: retry)
        }
        if let look = needsLook(pulls: failing.pulls, showAll: showAll) {
            VStack(spacing: 4) {
                Text(look.title).font(.title.weight(.semibold)).foregroundStyle(palette.fg)
                    .accessibilityAddTraits(.isHeader)
                Text(look.summary).font(.subheadline).foregroundStyle(palette.mute)
            }
            .multilineTextAlignment(.center)
            .frame(maxWidth: .infinity)
            .padding(.top, 14)
            .padding(.bottom, 10)

            VStack(spacing: 0) {
                ForEach(look.rows, id: \.name) { row in
                    Button {
                        onOpen(.pullRequest(repo: row.repo, number: row.number))
                    } label: {
                        WorkRow(mark: pullMark(state: "open"), name: row.name, title: row.title,
                                age: AnvilFormatter.ago(row.updatedAt), checksMark: row.checks) {
                            Label(row.branches, systemImage: "arrow.triangle.branch").truncationMode(.middle)
                        }
                    }
                    .buttonStyle(.plain)

                    if row.name != look.rows.last?.name {
                        Divider().overlay(palette.line)
                    }
                }
            }
            .anvilRows()

            if let label = look.showAll {
                Button(label) { showAll = true }
                    .buttonStyle(.soft)
                    .frame(maxWidth: .infinity)
            }
            Spacer(minLength: 8)
        }
    }
}
