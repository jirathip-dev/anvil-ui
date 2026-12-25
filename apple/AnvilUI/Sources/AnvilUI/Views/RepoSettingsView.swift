import AnvilFFI
import SwiftUI

/// Repository settings: Branch protection + Mirror push (with leak-check details),
/// matching `dist/@/views/settings.js` and delegating list/leak parsing to `AnvilFFI`.
public struct RepoSettingsView: View {
    @Environment(\.anvilPalette) private var palette
    let store: AnvilAppStore
    let repo: String

    @State private var mirrorURL = ""
    @State private var mirrorBranch = ""
    @State private var isPushingMirror = false
    @State private var mirrorSuccess: (branch: String, sha: String)?
    @State private var mirrorError: String?
    @State private var mirrorLeakHits: [String]?

    public init(store: AnvilAppStore, repo: String) {
        self.store = store
        self.repo = repo
    }

    public var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                protectionSection
                mirrorSection
            }
            .padding(16)
        }
        .background(palette.bg)
        .onAppear {
            if mirrorBranch.isEmpty {
                mirrorBranch = store.repoInfo(named: repo)?.defaultBranch ?? "main"
            }
        }
    }

    private var protectionSection: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("BRANCH PROTECTION")
                .font(.system(size: 11, weight: .bold))
                .foregroundStyle(palette.mute)

            if store.capabilities.supportsProtection {
                ProtectionForm(store: store, repo: repo)
            } else {
                AnvilEmptyState("not available on this server")
            }
        }
        .anvilCard(palette)
    }

    @ViewBuilder
    private var mirrorSection: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("MIRROR PUSH")
                .font(.system(size: 11, weight: .bold))
                .foregroundStyle(palette.mute)

            LabeledField(label: "Remote URL", placeholder: "git@example.com:owner/repo.git", text: $mirrorURL)
            LabeledField(label: "Branch", placeholder: store.repoInfo(named: repo)?.defaultBranch ?? "main", text: $mirrorBranch)

            Text("secret leak check runs before every push")
                .font(.system(size: 11))
                .foregroundStyle(palette.mute)

            if let ok = mirrorSuccess {
                HStack(spacing: 6) {
                    Text("✓ leak check passed")
                        .foregroundStyle(palette.green)
                    Text("· pushed \(ok.branch) at \(AnvilFormatter.shortSha(ok.sha))")
                        .foregroundStyle(palette.cyan)
                }
                .anvilMono(12, weight: .semibold)
                .frame(maxWidth: .infinity, alignment: .leading)
                .anvilCard(palette, highlighted: palette.green.opacity(0.6))
            }

            if let hits = mirrorLeakHits, !hits.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    Text("✕ leak check refused the push")
                        .anvilMono(12, weight: .bold)
                        .foregroundStyle(palette.red)
                    ForEach(hits, id: \.self) { hit in
                        Text(hit)
                            .anvilMono(11)
                            .foregroundStyle(palette.mute)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .anvilCard(palette, highlighted: palette.red.opacity(0.7))
            } else if let mirrorError {
                AnvilErrorBanner(mirrorError)
            }

            HStack {
                Spacer()
                if isPushingMirror {
                    ProgressView().controlSize(.small)
                }
                Button("Push") {
                    Task { await pushMirror() }
                }
                .anvilMono(12, weight: .semibold)
                .anvilPrimary()
                .disabled(isPushingMirror || mirrorURL.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }
        .anvilCard(palette)
    }

    private func pushMirror() async {
        let remote = mirrorURL.trimmingCharacters(in: .whitespacesAndNewlines)
        let branch = mirrorBranch.trimmingCharacters(in: .whitespacesAndNewlines)
        let targetBranch = branch.isEmpty ? (store.repoInfo(named: repo)?.defaultBranch ?? "main") : branch
        guard !remote.isEmpty else { return }

        isPushingMirror = true
        mirrorSuccess = nil
        mirrorError = nil
        mirrorLeakHits = nil
        defer { isPushingMirror = false }
        do {
            let res = try await store.haptics.action(nil) {
                try await store.mirrorPush(repo: repo, remoteUrl: remote, branch: targetBranch)
            }
            mirrorSuccess = (branch: targetBranch, sha: res.sha)
        } catch {
            let msg = AnvilFormatter.errorMessage(error)
            if let hits = parseMirrorLeakHits(message: msg), !hits.isEmpty {
                mirrorLeakHits = hits
            } else {
                mirrorError = msg
            }
        }
    }
}

/// Exists only while protection is supported, so it starts from the server's values each time support arrives.
private struct ProtectionForm: View {
    @Environment(\.anvilPalette) private var palette
    let store: AnvilAppStore
    let repo: String

    @State private var protection: FfiBranchProtection?
    @State private var branchesText = ""
    @State private var checksText = ""
    @State private var rejectCoAuthoredBy = false
    @State private var isSaving = false
    @State private var errorMessage: String?
    @State private var saved = false

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if let protection {
                form(protection)
            } else if let errorMessage {
                AnvilErrorBanner(errorMessage) {
                    Task { await load() }
                }
            } else {
                AnvilLoadingView("loading protection…")
            }
        }
        .task { await load() }
    }

    @ViewBuilder
    private func form(_ loaded: FfiBranchProtection) -> some View {
        let updated = loaded.updatedAt.map { "updated \(AnvilFormatter.ago($0))" } ?? "defaults"
        let owner = loaded.ownerTokenSet ? "owner token set" : "no owner token"
        Text("\(updated) · \(owner)")
            .anvilMono(11)
            .foregroundStyle(palette.mute)

        LabeledField(label: "Protected branches", placeholder: "main, release/*", text: $branchesText)
        LabeledField(label: "Required checks", placeholder: "none", text: $checksText)

        Toggle(isOn: $rejectCoAuthoredBy) {
            Text("Reject Co-Authored-By trailers")
                .font(.system(size: 12))
                .foregroundStyle(palette.fg)
        }

        if let errorMessage {
            AnvilErrorBanner(errorMessage)
        }

        HStack {
            if saved {
                Text("✓ saved")
                    .anvilMono(12, weight: .semibold)
                    .foregroundStyle(palette.green)
            }
            Spacer()
            if isSaving {
                ProgressView().controlSize(.small)
            }
            Button("Save") {
                Task { await save() }
            }
            .anvilMono(12, weight: .semibold)
            .anvilPrimary()
            .disabled(isSaving)
        }
    }

    private func show(_ loaded: FfiBranchProtection) {
        protection = loaded
        branchesText = loaded.protectedBranches.joined(separator: ", ")
        checksText = loaded.requireChecks.joined(separator: ", ")
        rejectCoAuthoredBy = loaded.rejectCoAuthoredBy
    }

    private func load() async {
        errorMessage = nil
        do {
            show(try await store.getProtection(repo: repo))
        } catch {
            errorMessage = AnvilFormatter.errorMessage(error)
        }
    }

    private func save() async {
        isSaving = true
        errorMessage = nil
        saved = false
        defer { isSaving = false }
        do {
            show(try await store.haptics.action(nil) {
                try await store.updateProtection(
                    repo: repo,
                    protectedBranches: parseProtectionList(text: branchesText),
                    requireChecks: parseProtectionList(text: checksText),
                    rejectCoAuthoredBy: rejectCoAuthoredBy
                )
            })
            saved = true
        } catch {
            errorMessage = AnvilFormatter.errorMessage(error)
        }
    }
}

private struct LabeledField: View {
    @Environment(\.anvilPalette) private var palette
    let label: String
    let placeholder: String
    @Binding var text: String

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(label)
                .anvilMono(11)
                .foregroundStyle(palette.mute)
            TextField(placeholder, text: $text)
                .anvilMono(13)
                .foregroundStyle(palette.fg)
                .autocorrectionDisabled()
                #if os(iOS)
                .textInputAutocapitalization(.never)
                #endif
                .padding(.horizontal, 10)
                .padding(.vertical, 8)
                .background(palette.bg, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .strokeBorder(palette.edge, lineWidth: 1)
                )
        }
    }
}
