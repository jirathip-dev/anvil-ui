import AnvilFFI
import SwiftUI

/// The PR that was on screen when the merge sheet opened, and what was known about its checks. A later refresh
/// never changes the PR or its commit.
public struct MergeTarget: Identifiable, Sendable {
    public let pr: FfiPullRequest
    public let checks: HeadChecks

    public init(pr: FfiPullRequest, checks: HeadChecks) {
        self.pr = pr
        self.checks = checks
    }

    public var id: String { "\(pr.repo)#\(pr.number)@\(pr.headSha)" }
}

public enum MergeOutcome: Equatable, Sendable {
    case merged(FfiPullRequest)
    /// New commits were pushed after the sheet opened; nothing was merged.
    case headMoved(String)
    case failed(String)
}

/// Merge confirmation sheet enforcing typed branch-name confirmation for protected bases via `AnvilFFI`.
struct MergePullRequestSheet: View {
    @Environment(\.anvilPalette) private var palette
    @Environment(\.dismiss) private var dismiss
    let store: AnvilAppStore
    let target: MergeTarget
    let onMerged: (FfiPullRequest) -> Void
    let onLoadNewCommits: () -> Void
    /// Runs when a merge is refused, because the PR on the screen below may have changed.
    var onRefused: () -> Void = {}

    @State private var typed = ""
    @State private var isBusy = false
    @State private var headMoved = false
    @State private var errorMessage: String?

    var body: some View {
        let pr = target.pr
        let isProtected = isProtectedMergeBase(branch: pr.baseBranch)
        let ready = !isProtected || typed == pr.baseBranch

        NavigationStack {
            VStack(alignment: .leading, spacing: 14) {
                Label("Merge #\(pr.number) into \(pr.baseBranch)", systemImage: isProtected ? "lock" : "arrow.triangle.merge")
                    .font(.system(size: 15, weight: .bold))
                    .foregroundStyle(palette.fg)

                ConfirmChecks(store: store, repo: pr.repo, sha: pr.headSha, known: target.checks)

                Text("\(pr.headBranch) → \(pr.baseBranch)")
                    .anvilMono(12)
                    .foregroundStyle(palette.cyan)

                if isProtected && !headMoved {
                    ProtectedConfirmField(baseBranch: pr.baseBranch, typed: $typed)
                }

                if let errorMessage {
                    AnvilErrorBanner(errorMessage)
                }

                Spacer()

                HStack {
                    Spacer()
                    if isBusy {
                        ProgressView().controlSize(.small)
                    }
                    if headMoved {
                        Button("Load new commits") {
                            dismiss()
                            onLoadNewCommits()
                        }
                        .font(.subheadline.weight(.semibold))
                        .anvilPrimary()
                    } else {
                        Button(isProtected ? "Merge into \(pr.baseBranch)" : "Merge") {
                            Task { await confirmMerge() }
                        }
                        .font(.subheadline.weight(.semibold))
                        .anvilPrimary()
                        .disabled(!ready || isBusy)
                    }
                }
            }
            .padding(20)
            .background(palette.bg)
            .modifier(SheetEdits(dirty: !typed.isEmpty, pending: isBusy))
            .navigationTitle("Confirm Merge")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
        }
        .presentationDetents([.medium, .large])
    }

    private func confirmMerge() async {
        isBusy = true
        errorMessage = nil
        defer { isBusy = false }
        switch await store.merge(target, typedConfirmation: typed) {
        case let .merged(merged):
            onMerged(merged)
            dismiss()
        case let .headMoved(message):
            typed = ""
            headMoved = true
            errorMessage = message
            onRefused()
        case let .failed(message):
            errorMessage = message
            onRefused()
        }
    }
}
