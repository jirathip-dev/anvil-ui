import AnvilFFI
import SwiftUI

/// A rounded surface that is raised from the page or sunk into it. The core owns the shadows.
struct SoftSurface: View {
    enum Depth { case raised, sunk }

    private static let dark = surfaceDepth(dark: true)
    private static let light = surfaceDepth(dark: false)
    static let cardRadius = CGFloat(light.cardRadius)
    static let controlRadius = CGFloat(light.controlRadius)

    @Environment(\.anvilPalette) private var palette
    let depth: Depth
    let radius: CGFloat

    static func layers(_ depth: Depth, dark isDark: Bool) -> [FfiShadow] {
        let all = isDark ? dark : light
        return depth == .raised ? all.raised : all.sunk
    }

    var body: some View {
        let layers = Self.layers(depth, dark: palette.isDark)
        ZStack {
            ForEach(Array(layers.filter { !$0.inset }.enumerated()), id: \.offset) { _, layer in
                let shape = RoundedRectangle(cornerRadius: radius, style: .continuous).inset(by: -CGFloat(layer.spread))
                if layer.blur == 0 {
                    shape.fill(layer.tint).offset(y: CGFloat(layer.y))
                } else {
                    shape.fill(palette.raisedBottom.shadow(
                        .drop(color: layer.tint, radius: CGFloat(layer.blur) / 2, y: CGFloat(layer.y))
                    ))
                }
            }
            RoundedRectangle(cornerRadius: radius, style: .continuous).fill(fill(layers.filter(\.inset)))
        }
        .accessibilityHidden(true)
    }

    private func fill(_ inner: [FfiShadow]) -> AnyShapeStyle {
        let base = switch depth {
        case .raised: AnyShapeStyle(LinearGradient(colors: [palette.raisedTop, palette.raisedBottom],
                                                   startPoint: .top, endPoint: .bottom))
        case .sunk: AnyShapeStyle(Color.gray.opacity(0.1))
        }
        return inner.reduce(base) { style, layer in
            AnyShapeStyle(style.shadow(.inner(color: layer.tint, radius: CGFloat(layer.blur) / 2, y: CGFloat(layer.y))))
        }
    }
}

private extension FfiShadow {
    var tint: Color { Color(hex: rgb, opacity: Double(opacity)) }
}

/// A slightly raised button with neutral text.
struct SoftButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        Face(configuration: configuration)
    }

    private struct Face: View {
        @Environment(\.anvilPalette) private var palette
        @Environment(\.isEnabled) private var enabled
        let configuration: Configuration

        var body: some View {
            configuration.label
                .foregroundStyle(enabled ? palette.fg : palette.mute)
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
                .raised()
                .opacity(configuration.isPressed ? 0.7 : 1)
                .contentShape(Rectangle())
        }
    }
}

extension ButtonStyle where Self == SoftButtonStyle {
    static var soft: SoftButtonStyle { SoftButtonStyle() }
}

extension View {
    func raised(_ radius: CGFloat = SoftSurface.controlRadius) -> some View {
        background { SoftSurface(depth: .raised, radius: radius) }
    }

    func sunk(_ radius: CGFloat = SoftSurface.controlRadius) -> some View {
        background { SoftSurface(depth: .sunk, radius: radius) }
    }

    /// Text or controls on one soft card. `highlighted` outlines a result that must not be missed.
    func anvilCard(_ palette: AnvilPalette, highlighted: Color? = nil) -> some View {
        padding(14)
            .raised(SoftSurface.cardRadius)
            .overlay {
                if let highlighted {
                    RoundedRectangle(cornerRadius: SoftSurface.cardRadius, style: .continuous)
                        .strokeBorder(highlighted, lineWidth: 1)
                }
            }
    }

    /// Rows on one soft card.
    func anvilRows() -> some View {
        padding(.horizontal, 14)
            .padding(.vertical, 3)
            .frame(maxWidth: .infinity)
            .raised(SoftSurface.cardRadius)
    }

    /// Lets content fade out under the title and the tab bar.
    @ViewBuilder
    func softEdges() -> some View {
        if #available(iOS 26.0, macOS 26.0, *) {
            scrollEdgeEffectStyle(.soft, for: [.top, .bottom])
        } else {
            self
        }
    }

    /// Keeps the edges of a box that scrolls sideways inside a page sharp.
    @ViewBuilder
    func sharpEdges() -> some View {
        if #available(iOS 26.0, macOS 26.0, *) {
            scrollEdgeEffectHidden(true, for: .all)
        } else {
            self
        }
    }

    /// Source code on a flat card. A file can be too tall to draw soft shadows around it.
    func sourceCard(_ palette: AnvilPalette) -> some View {
        let shape = RoundedRectangle(cornerRadius: SoftSurface.controlRadius, style: .continuous)
        return padding(.vertical, 8)
            .background(palette.card, in: shape)
            .overlay { shape.strokeBorder(palette.line, lineWidth: 1) }
    }

    /// Keeps `bar` above the content, which fades out under it.
    @ViewBuilder
    func softTopBar(_ palette: AnvilPalette, @ViewBuilder bar: () -> some View) -> some View {
        if #available(iOS 26.0, macOS 26.0, *) {
            safeAreaBar(edge: .top, content: bar)
        } else {
            let content = bar().background(palette.bg)
            safeAreaInset(edge: .top, spacing: 0) { content }
        }
    }

    /// Shrinks the floating tab bar while scrolling down. The system brings it back on the way up.
    @ViewBuilder
    func shrinkingTabBar() -> some View {
        #if os(iOS)
        if #available(iOS 26.0, *) {
            tabBarMinimizeBehavior(.onScrollDown)
        } else {
            self
        }
        #else
        self
        #endif
    }
}
