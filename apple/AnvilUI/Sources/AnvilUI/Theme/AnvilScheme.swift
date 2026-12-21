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
    public let amber: Color
    public let red: Color
    public let purple: Color
    public let cyan: Color

    public var addBackground: Color { green.opacity(0.14) }
    public var delBackground: Color { red.opacity(0.14) }
    public var addEmphasis: Color { green.opacity(0.32) }
    public var delEmphasis: Color { red.opacity(0.32) }

    public static let brandNavy = Color(hex: 0x152336)

    public static let cleanDark = AnvilPalette(
        isDark: true,
        bg: Color(hex: 0x161616),
        card: Color(hex: 0x1F1F1F),
        edge: Color(hex: 0x3A3A3A),
        line: Color(hex: 0x2A2A2A),
        fg: Color(hex: 0xECECEC),
        mute: Color(hex: 0xA3A3A3),
        accent: Color(hex: 0xECECEC),
        link: Color(hex: 0x8AB4F8),
        green: Color(hex: 0x769672),
        amber: Color(hex: 0xC5A370),
        red: Color(hex: 0xBB776E),
        purple: Color(hex: 0xA295BB),
        cyan: Color(hex: 0x6DA1A5)
    )

    public static let cleanLight = AnvilPalette(
        isDark: false,
        bg: Color(hex: 0xF6F6F6),
        card: Color(hex: 0xFFFFFF),
        edge: Color(hex: 0xD0D0D0),
        line: Color(hex: 0xE4E4E4),
        fg: Color(hex: 0x1C1C1C),
        mute: Color(hex: 0x5E5E5E),
        accent: Color(hex: 0x1C1C1C),
        link: Color(hex: 0x1D4ED8),
        green: Color(hex: 0x547850),
        amber: Color(hex: 0x927236),
        red: Color(hex: 0xA75953),
        purple: Color(hex: 0x74678E),
        cyan: Color(hex: 0x3C797D)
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
        amber: Color(hex: 0xD29922),
        red: Color(hex: 0xF85149),
        purple: Color(hex: 0xBC8CFF),
        cyan: Color(hex: 0x39C5CF)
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
        amber: Color(hex: 0x8A5A00),
        red: Color(hex: 0xC4202B),
        purple: Color(hex: 0x7C4DCF),
        cyan: Color(hex: 0x0B7480)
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

    public func color(forSlot slot: String) -> Color {
        switch slot {
        case "a": amber
        case "link": link
        case "g": green
        case "p": purple
        case "c": cyan
        case "r": red
        default: mute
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

/// Liquid Glass chrome on iOS 26 / macOS 26 with graceful material fallback on iOS 18–25.
public struct AnvilGlassModifier: ViewModifier {
    @Environment(\.anvilPalette) private var palette
    let cornerRadius: CGFloat
    let interactive: Bool

    public func body(content: Content) -> some View {
        if #available(iOS 26.0, macOS 26.0, *) {
            content
                .glassEffect(
                    interactive ? .regular.interactive() : .regular,
                    in: RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
                )
        } else {
            content
                .background(
                    .ultraThinMaterial,
                    in: RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
                )
                .overlay(
                    RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
                        .strokeBorder(palette.edge, lineWidth: 1)
                )
        }
    }
}

public extension View {
    func anvilGlassSurface(cornerRadius: CGFloat = 14, interactive: Bool = false) -> some View {
        modifier(AnvilGlassModifier(cornerRadius: cornerRadius, interactive: interactive))
    }

    func anvilCard(_ palette: AnvilPalette, highlighted: Color? = nil) -> some View {
        self
            .padding(12)
            .background(
                palette.card,
                in: RoundedRectangle(cornerRadius: 10, style: .continuous)
            )
            .overlay(
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .strokeBorder(highlighted ?? palette.line, lineWidth: 1)
            )
    }

    func anvilMono(_ size: CGFloat = 13, weight: Font.Weight = .regular) -> some View {
        self.font(.system(size: size, weight: weight, design: .monospaced))
    }
}
