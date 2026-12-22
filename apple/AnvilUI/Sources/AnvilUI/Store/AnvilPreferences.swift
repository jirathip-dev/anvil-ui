import Foundation
import Security

/// Diff presentation preference on wide screens (iPad / regular horizontal size class).
public enum AnvilDiffMode: String, CaseIterable, Identifiable, Sendable {
    case unified
    case split

    public var id: String { rawValue }

    public var label: String {
        switch self {
        case .unified: "Unified"
        case .split: "Split"
        }
    }
}

/// Persistent user preferences mirroring `dist/@/store/prefs.js` plus server connection settings.
public struct AnvilPreferences: Equatable, Sendable {
    public static let defaultServerURL = "http://127.0.0.1:7781"
    public static let defaultActor = "ui"
    public static let defaultCollapseLines = 400
    public static let minCollapseLines = 20

    public var serverURL: String
    public var actor: String
    public var scheme: AnvilSchemeChoice
    public var diffMode: AnvilDiffMode
    public var collapseLines: Int

    public init(
        serverURL: String = Self.defaultServerURL,
        actor: String = Self.defaultActor,
        scheme: AnvilSchemeChoice = .auto,
        diffMode: AnvilDiffMode = .unified,
        collapseLines: Int = Self.defaultCollapseLines
    ) {
        self.serverURL = serverURL.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            ? Self.defaultServerURL : serverURL.trimmingCharacters(in: .whitespacesAndNewlines)
        self.actor = actor.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            ? Self.defaultActor : actor.trimmingCharacters(in: .whitespacesAndNewlines)
        self.scheme = scheme
        self.diffMode = diffMode
        self.collapseLines = max(Self.minCollapseLines, collapseLines)
    }

    private enum Keys {
        static let serverURL = "anvil.serverURL"
        static let actor = "anvil.actor"
        static let scheme = "anvil.scheme"
        static let diffMode = "anvil.diff"
        static let collapseLines = "anvil.collapse"
    }

    public static func load(from defaults: UserDefaults = .standard) -> AnvilPreferences {
        let url = defaults.string(forKey: Keys.serverURL) ?? defaultServerURL
        let actor = defaults.string(forKey: Keys.actor) ?? defaultActor
        let scheme = defaults.string(forKey: Keys.scheme).flatMap(AnvilSchemeChoice.init) ?? .auto
        let diff = defaults.string(forKey: Keys.diffMode).flatMap(AnvilDiffMode.init) ?? .unified
        let storedCollapse = defaults.integer(forKey: Keys.collapseLines)
        let collapse = storedCollapse >= minCollapseLines ? storedCollapse : defaultCollapseLines
        return AnvilPreferences(
            serverURL: url,
            actor: actor,
            scheme: scheme.appearance,
            diffMode: diff,
            collapseLines: collapse
        )
    }

    public func save(to defaults: UserDefaults = .standard) {
        defaults.set(serverURL, forKey: Keys.serverURL)
        defaults.set(actor, forKey: Keys.actor)
        defaults.set(scheme.rawValue, forKey: Keys.scheme)
        defaults.set(diffMode.rawValue, forKey: Keys.diffMode)
        defaults.set(max(Self.minCollapseLines, collapseLines), forKey: Keys.collapseLines)
    }
}

/// Abstract secret store for the optional Bearer token (Keychain in production, in-memory in tests).
public protocol AnvilSecretStore: Sendable {
    func loadToken() -> String?
    func saveToken(_ token: String?)
}

/// Keychain-backed secret store for the optional Anvil Bearer token.
public struct KeychainSecretStore: AnvilSecretStore, Sendable {
    private let service: String
    private let account: String

    public init(service: String = "com.jirathip.anvil", account: String = "bearer-token") {
        self.service = service
        self.account = account
    }

    public func loadToken() -> String? {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
            kSecReturnData as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne,
        ]
        var item: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &item) == errSecSuccess,
              let data = item as? Data,
              let str = String(data: data, encoding: .utf8),
              !str.isEmpty
        else {
            return nil
        }
        return str
    }

    public func saveToken(_ token: String?) {
        let baseQuery: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
        ]
        SecItemDelete(baseQuery as CFDictionary)
        guard let trimmed = token?.trimmingCharacters(in: .whitespacesAndNewlines),
              !trimmed.isEmpty,
              let data = trimmed.data(using: .utf8)
        else {
            return
        }
        var addQuery = baseQuery
        addQuery[kSecValueData as String] = data
        addQuery[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        SecItemAdd(addQuery as CFDictionary, nil)
    }
}
