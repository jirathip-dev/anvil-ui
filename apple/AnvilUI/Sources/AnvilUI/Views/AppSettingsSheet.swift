import AnvilFFI
import SwiftUI

/// Global app settings sheet: Anvil server URL, Bearer token, actor name, colour scheme, app icon,
/// diff mode, collapse threshold, and FFI version.
public struct AppSettingsSheet: View {
    @Environment(\.anvilPalette) private var palette
    @Environment(\.dismiss) private var dismiss
    let store: AnvilAppStore
    private let appIcon = AppIconSetting.system

    @State private var serverURL = ""
    @State private var actor = ""
    @State private var tokenInput = ""
    @State private var clearExistingToken = false
    @State private var scheme: AnvilSchemeChoice = .auto
    @State private var icon: AppIconChoice = .matchPhone
    @State private var iconFailed = false
    @State private var diffMode: AnvilDiffMode = .unified
    @State private var collapseLines = AnvilPreferences.defaultCollapseLines
    @State private var testStatus: String?
    @State private var testFailed = false
    @State private var isTesting = false
    @State private var isSaving = false

    public init(store: AnvilAppStore) {
        self.store = store
    }

    public var body: some View {
        NavigationStack {
            Form {
                Section("Server") {
                    TextField("http://127.0.0.1:7781", text: $serverURL)
                        .font(.system(size: 13))
                        .autocorrectionDisabled()
                        #if os(iOS)
                        .textInputAutocapitalization(.never)
                        .keyboardType(.URL)
                        #endif

                    SecureField(
                        store.hasToken ? "Bearer token saved in Keychain (enter to replace)" : "Optional Bearer token",
                        text: $tokenInput
                    )
                    .anvilMono(13)

                    if store.hasToken {
                        Toggle("Remove saved token", isOn: $clearExistingToken)
                            .font(.subheadline)
                    }

                    HStack {
                        Button {
                            Task { await runConnectionTest() }
                        } label: {
                            if isTesting {
                                ProgressView().controlSize(.small)
                            } else {
                                Text("Test Connection")
                                    .font(.system(size: 12, weight: .semibold))
                            }
                        }
                        .disabled(isTesting)

                        Spacer()
                        LiveStatusDot(state: store.connectionState)
                    }

                    if let testStatus {
                        Text(testStatus)
                            .font(.subheadline)
                            .foregroundStyle(testFailed ? palette.red : palette.green)
                    }
                }

                Section("Identity") {
                    TextField("Name on comments", text: $actor)
                        .font(.system(size: 13))
                        .autocorrectionDisabled()
                        #if os(iOS)
                        .textInputAutocapitalization(.never)
                        #endif
                }

                Section("Appearance & Diff") {
                    Picker("Colour Scheme", selection: $scheme) {
                        ForEach(AnvilSchemeChoice.allCases) { choice in
                            Text(choice.displayName).tag(choice)
                        }
                    }

                    if appIcon.isAvailable {
                        Picker("App Icon", selection: $icon) {
                            ForEach(AppIconChoice.allCases) { choice in
                                Text(choice.label).tag(choice)
                            }
                        }
                        if iconFailed {
                            Text("The app icon could not be changed. Try again.")
                                .font(.subheadline)
                                .foregroundStyle(palette.red)
                        }
                    }

                    Picker("Wide Diff Mode", selection: $diffMode) {
                        ForEach(AnvilDiffMode.allCases) { mode in
                            Text(mode.label).tag(mode)
                        }
                    }

                    Stepper(
                        value: $collapseLines,
                        in: AnvilPreferences.minCollapseLines...2000,
                        step: 20
                    ) {
                        Text("Collapse files over \(collapseLines) lines")
                            .font(.system(size: 12))
                    }
                }

                Section("Capabilities & Runtime") {
                    LabeledContent("anvil-ffi", value: store.ffiLibraryVersion)
                        .font(.subheadline)
                    if let ver = store.serverVersion {
                        LabeledContent("Server", value: ver)
                            .font(.subheadline)
                    }
                    LabeledContent("Browse", value: store.capabilities.supportsBrowse ? "yes" : "no")
                        .font(.subheadline)
                    LabeledContent("Stats", value: store.capabilities.supportsStats ? "yes" : "no")
                        .font(.subheadline)
                    LabeledContent("Protection", value: store.capabilities.supportsProtection ? "yes" : "no")
                        .font(.subheadline)
                }
            }
            .disabled(isSaving)
            .navigationTitle("Settings")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .modifier(SheetEdits(
                dirty: serverURL != store.preferences.serverURL || actor != store.preferences.actor
                    || !tokenInput.isEmpty || clearExistingToken || scheme != store.preferences.scheme
                    || icon != appIcon.current || diffMode != store.preferences.diffMode
                    || collapseLines != store.preferences.collapseLines,
                pending: isSaving || isTesting
            ))
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") {
                        Task { await saveAndClose() }
                    }
                    .disabled(isSaving)
                }
            }
            .onAppear {
                showSavedPreferences()
                icon = appIcon.current
            }
        }
    }

    private func showSavedPreferences() {
        serverURL = store.preferences.serverURL
        actor = store.preferences.actor
        scheme = store.preferences.scheme
        diffMode = store.preferences.diffMode
        collapseLines = store.preferences.collapseLines
    }

    private func effectiveTokenForProbe() -> String? {
        if clearExistingToken { return nil }
        let trimmed = tokenInput.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : trimmed
    }

    private func runConnectionTest() async {
        isTesting = true
        testStatus = nil
        testFailed = false
        defer { isTesting = false }
        do {
            let health = try await store.testConnection(
                url: serverURL,
                actor: actor,
                token: effectiveTokenForProbe()
            )
            let ver = health.version.map { " (\($0))" } ?? ""
            testStatus = health.ok ? "Connected to \(health.service)\(ver)" : "Server reported not ok"
            testFailed = !health.ok
        } catch {
            testStatus = AnvilFormatter.errorMessage(error)
            testFailed = true
        }
        if testFailed { store.haptics.play(.failed) }
    }

    private func saveAndClose() async {
        isSaving = true
        defer { isSaving = false }

        let tokenUpdate: String??
        if clearExistingToken {
            tokenUpdate = .some(nil)
        } else {
            let trimmed = tokenInput.trimmingCharacters(in: .whitespacesAndNewlines)
            tokenUpdate = trimmed.isEmpty ? nil : .some(trimmed)
        }

        await store.updatePreferences({ prefs in
            prefs.serverURL = serverURL.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                ? AnvilPreferences.defaultServerURL : serverURL.trimmingCharacters(in: .whitespacesAndNewlines)
            prefs.actor = actor.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                ? AnvilPreferences.defaultActor : actor.trimmingCharacters(in: .whitespacesAndNewlines)
            prefs.scheme = scheme
            prefs.diffMode = diffMode
            prefs.collapseLines = collapseLines
        }, tokenUpdate: tokenUpdate)
        showSavedPreferences()
        tokenInput = ""
        clearExistingToken = false
        do {
            iconFailed = false
            try await appIcon.apply(icon)
            dismiss()
        } catch {
            iconFailed = true
            store.haptics.play(.failed)
        }
    }
}
