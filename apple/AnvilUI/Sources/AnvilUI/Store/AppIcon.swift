import Foundation
#if os(iOS)
import UIKit
#endif

/// The Home Screen icon: the default icon follows the phone, the two alternates stay fixed.
public enum AppIconChoice: String, CaseIterable, Identifiable, Sendable {
    case matchPhone
    case light
    case dark

    public var id: String { rawValue }

    public var label: String {
        switch self {
        case .matchPhone: "Match iPhone"
        case .light: "Light"
        case .dark: "Dark"
        }
    }

    public var alternateName: String? {
        switch self {
        case .matchPhone: nil
        case .light: "AppIconLight"
        case .dark: "AppIconDark"
        }
    }

    public init(alternateName: String?) {
        self = Self.allCases.first { $0.alternateName == alternateName } ?? .matchPhone
    }
}

/// The part of `UIApplication` that owns the icon.
@MainActor
public protocol AppIconHost: AnyObject {
    var supportsAlternateIcons: Bool { get }
    var alternateIconName: String? { get }
    func setAlternateIconName(_ name: String?) async throws
}

#if os(iOS)
extension UIApplication: AppIconHost {}
#endif

/// Reads and changes the icon. The system keeps the choice across restarts, so no second copy is saved.
@MainActor
public struct AppIconSetting {
    private let host: (any AppIconHost)?

    public init(host: (any AppIconHost)?) {
        self.host = host
    }

    public static var system: AppIconSetting {
        #if os(iOS)
        AppIconSetting(host: UIApplication.shared)
        #else
        AppIconSetting(host: nil)
        #endif
    }

    public var isAvailable: Bool { host?.supportsAlternateIcons ?? false }

    public var current: AppIconChoice { AppIconChoice(alternateName: host?.alternateIconName) }

    public func apply(_ choice: AppIconChoice) async throws {
        guard isAvailable, choice != current else { return }
        try await host?.setAlternateIconName(choice.alternateName)
    }
}
