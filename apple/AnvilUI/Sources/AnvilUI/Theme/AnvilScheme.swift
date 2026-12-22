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
        bg: Color(hex: 0x191B1E),
        card: Color(hex: 0x22262B),
        edge: Color(hex: 0x474D55),
        line: Color(hex: 0x363A40),
        fg: Color(hex: 0xF1F2F3),
        mute: Color(hex: 0xA6AFB8),
        accent: Color(hex: 0xF1F2F3),
        link: Color(hex: 0x8BBCFF),
        green: Color(hex: 0x86D0A2),
        amber: Color(hex: 0xEBBD7D),
        red: Color(hex: 0xFB998E),
        purple: Color(hex: 0xBBAAFA),
        cyan: Color(hex: 0x76C6C8)
    )

    public static let cleanLight = AnvilPalette(
        isDark: false,
        bg: Color(hex: 0xFDFDFE),
        card: Color(hex: 0xF2F4F7),
        edge: Color(hex: 0xCAD3DD),
        line: Color(hex: 0xDCE2E7),
        fg: Color(hex: 0x1C222B),
        mute: Color(hex: 0x55616D),
        accent: Color(hex: 0x1C222B),
        link: Color(hex: 0x205DB1),
        green: Color(hex: 0x186A41),
        amber: Color(hex: 0x8C5209),
        red: Color(hex: 0xB4352F),
        purple: Color(hex: 0x694BAE),
        cyan: Color(hex: 0x00696D)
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
