import AnvilFFI
import SwiftUI

/// Scheme choices matching the Rust core (`anvil_client::SchemeChoice`).
public enum AnvilSchemeChoice: String, CaseIterable, Identifiable, Sendable {
    public static let allCases: [Self] = [.auto, .cleanLight, .cleanDark]
    case auto
    case cleanDark = "clean-dark"
    case cleanLight = "clean-light"
    case githubDark = "github-dark"
    case paper

    public var id: String { rawValue }

    /// Migrate retired palettes without changing the user's light/dark preference.
    public var appearance: AnvilSchemeChoice {
        AnvilSchemeChoice(rawValue: normalizeSchemeChoice(raw: rawValue)) ?? .auto
    }

    public var displayName: String {
        schemeDisplayName(raw: rawValue)
    }

    public var preferredColorScheme: ColorScheme? {
        switch self {
        case .auto: nil
        case .cleanDark, .githubDark: .dark
        case .cleanLight, .paper: .light
        }
    }

    public func next() -> AnvilSchemeChoice {
        AnvilSchemeChoice(rawValue: nextSchemeChoice(raw: rawValue)) ?? .auto
    }
}

/// Resolved palette tokens mirroring `dist/@/schemes/{clean,github-dark,paper}.json`.
public struct AnvilPalette: Equatable, Sendable {
    public let isDark: Bool
    public let bg: Color
    public let card: Color
    public let edge: Color
    public let line: Color
    public let fg: Color
    public let mute: Color
    public let accent: Color
    public let link: Color
    public let green: Color
    public let open: Color
    public let checking: Color
    public let needsYou: Color
    public let red: Color
    public let purple: Color
    public let cyan: Color
    public let raisedTop: Color
    public let raisedBottom: Color
    public let addBackground: Color
    public let addEmphasis: Color
    public let delBackground: Color
    public let delEmphasis: Color
    public let hit: Color
    public let codeKeyword: Color
    public let codeType: Color
    public let codeString: Color
    public let codeNumber: Color
    public let codeMacro: Color

    public static let cleanDark = AnvilPalette(
        isDark: true,
        bg: Color(hex: 0x161616),
        card: Color(hex: 0x212121),
        edge: Color(hex: 0x4A4A4A),
        line: Color(hex: 0x2E2E2E),
        fg: Color(hex: 0xF4F4F4),
        mute: Color(hex: 0xA6A6A6),
        accent: Color(hex: 0xF4F4F4),
        link: Color(hex: 0xC2CAD3),
        green: Color(hex: 0x8FD09B),
        open: Color(hex: 0x8AB8F2),
        checking: Color(hex: 0x6DD0C6),
        needsYou: Color(hex: 0xF0B45C),
        red: Color(hex: 0xFB998E),
        purple: Color(hex: 0xB9A6F7),
        cyan: Color(hex: 0xB4C0C0),
        raisedTop: Color(hex: 0x262626),
        raisedBottom: Color(hex: 0x1F1F1F),
        addBackground: Color(hex: 0x1B2C20),
        addEmphasis: Color(hex: 0x21412B),
        delBackground: Color(hex: 0x33211F),
        delEmphasis: Color(hex: 0x552A26),
        hit: Color(hex: 0x33383D),
        codeKeyword: Color(hex: 0xBBAAFA),
        codeType: Color(hex: 0x76C6C8),
        codeString: Color(hex: 0x86D0A2),
        codeNumber: Color(hex: 0xEBBD7D),
        codeMacro: Color(hex: 0x8BBCFF)
    )

    public static let cleanLight = AnvilPalette(
        isDark: false,
        bg: Color(hex: 0xF6F5F4),
        card: Color(hex: 0xF5F5F5),
        edge: Color(hex: 0xD2D2D2),
        line: Color(hex: 0xE6E6E6),
        fg: Color(hex: 0x1C1C1C),
        mute: Color(hex: 0x5C5C5C),
        accent: Color(hex: 0x1C1C1C),
        link: Color(hex: 0x44525F),
        green: Color(hex: 0x2B7040),
        open: Color(hex: 0x1F5FB0),
        checking: Color(hex: 0x0B6B6B),
        needsYou: Color(hex: 0x94580D),
        red: Color(hex: 0xB4352F),
        purple: Color(hex: 0x6846B8),
        cyan: Color(hex: 0x455D5D),
        raisedTop: Color(hex: 0xFFFFFF),
        raisedBottom: Color(hex: 0xFBFBFB),
        addBackground: Color(hex: 0xE3F2E6),
        addEmphasis: Color(hex: 0xC9E8D0),
        delBackground: Color(hex: 0xFBE9E7),
        delEmphasis: Color(hex: 0xF8D3CE),
        hit: Color(hex: 0xDFE3E8),
        codeKeyword: Color(hex: 0x694BAE),
        codeType: Color(hex: 0x00696D),
        codeString: Color(hex: 0x186A41),
        codeNumber: Color(hex: 0x8C5209),
        codeMacro: Color(hex: 0x205DB1)
    )

    public static let githubDark = AnvilPalette(
        isDark: true,
        bg: Color(hex: 0x0D1117),
        card: Color(hex: 0x161B22),
        edge: Color(hex: 0x30363D),
        line: Color(hex: 0x21262D),
        fg: Color(hex: 0xC9D1D9),
        mute: Color(hex: 0x8B949E),
        accent: Color(hex: 0x58A6FF),
        link: Color(hex: 0x58A6FF),
        green: Color(hex: 0x3FB950),
        open: Color(hex: 0x58A6FF),
        checking: Color(hex: 0x39C5CF),
        needsYou: Color(hex: 0xD29922),
        red: Color(hex: 0xF85149),
        purple: Color(hex: 0xBC8CFF),
        cyan: Color(hex: 0x39C5CF),
        raisedTop: Color(hex: 0x161B22),
        raisedBottom: Color(hex: 0x161B22),
        addBackground: Color(hex: 0x3FB950, opacity: 0.14),
        addEmphasis: Color(hex: 0x3FB950, opacity: 0.3),
        delBackground: Color(hex: 0xF85149, opacity: 0.14),
        delEmphasis: Color(hex: 0xF85149, opacity: 0.3),
        hit: Color(hex: 0xD29922, opacity: 0.18),
        codeKeyword: Color(hex: 0xBC8CFF),
        codeType: Color(hex: 0x39C5CF),
        codeString: Color(hex: 0x3FB950),
        codeNumber: Color(hex: 0xD29922),
        codeMacro: Color(hex: 0x58A6FF)
    )

    public static let paper = AnvilPalette(
        isDark: false,
        bg: Color(hex: 0xFBF8F1),
        card: Color(hex: 0xF3EEE2),
        edge: Color(hex: 0xD8D0BF),
        line: Color(hex: 0xE7E0D0),
        fg: Color(hex: 0x24292F),
        mute: Color(hex: 0x5B616A),
        accent: Color(hex: 0x0B5CAD),
        link: Color(hex: 0x0B5CAD),
        green: Color(hex: 0x197B35),
        open: Color(hex: 0x0B5CAD),
        checking: Color(hex: 0x0B7480),
        needsYou: Color(hex: 0x8A5A00),
        red: Color(hex: 0xC4202B),
        purple: Color(hex: 0x7C4DCF),
        cyan: Color(hex: 0x0B7480),
        raisedTop: Color(hex: 0xF3EEE2),
        raisedBottom: Color(hex: 0xF3EEE2),
        addBackground: Color(hex: 0x197B35, opacity: 0.14),
        addEmphasis: Color(hex: 0x197B35, opacity: 0.3),
        delBackground: Color(hex: 0xC4202B, opacity: 0.14),
        delEmphasis: Color(hex: 0xC4202B, opacity: 0.3),
        hit: Color(hex: 0x8A5A00, opacity: 0.18),
        codeKeyword: Color(hex: 0x7C4DCF),
        codeType: Color(hex: 0x0B7480),
        codeString: Color(hex: 0x197B35),
        codeNumber: Color(hex: 0x8A5A00),
        codeMacro: Color(hex: 0x0B5CAD)
    )

    public static func resolve(_ choice: AnvilSchemeChoice, system: ColorScheme) -> AnvilPalette {
        switch choice {
        case .auto: system == .dark ? .cleanDark : .cleanLight
        case .cleanDark: .cleanDark
        case .cleanLight: .cleanLight
        case .githubDark: .githubDark
        case .paper: .paper
        }
    }

    /// Chart colours. State colours stay out of charts, so amber, green and red keep one meaning.
    public func color(forSlot slot: String) -> Color {
        switch slot {
        case "a": mute
        case "p": edge
        case "link": link
        case "g": checking
        case "c": open
        case "r": purple
        default: mute.opacity(0.55)
        }
    }

    func color(_ tone: FfiTone) -> Color {
        switch tone {
        case .quiet: mute
        case .open: open
        case .checking: checking
        case .passed: green
        case .failed: red
        case .needsYou: needsYou
        }
    }
}

public extension Color {
    init(hex: UInt32, opacity: Double = 1.0) {
        let r = Double((hex >> 16) & 0xFF) / 255.0
        let g = Double((hex >> 8) & 0xFF) / 255.0
        let b = Double(hex & 0xFF) / 255.0
        self.init(.sRGB, red: r, green: g, blue: b, opacity: opacity)
    }
}

private struct AnvilPaletteKey: EnvironmentKey {
    static let defaultValue: AnvilPalette = .cleanDark
}

public extension EnvironmentValues {
    var anvilPalette: AnvilPalette {
        get { self[AnvilPaletteKey.self] }
        set { self[AnvilPaletteKey.self] = newValue }
    }
}

public extension View {
    func anvilMono(_ size: CGFloat = 13, weight: Font.Weight = .regular) -> some View {
        self.font(.system(size: size, weight: weight, design: .monospaced))
    }
}
