import AnvilFFI
import SwiftUI
import WebKit

/// The server connection and refresh that images on screen were asked for in.
struct ImageRound: Hashable {
    let connection: UInt64
    let refresh: UInt64
}

/// A drawn Markdown image and its size in points.
public struct DrawnImage: Sendable {
    let pixels: CGImage
    let size: CGSize

    func fitted(to width: CGFloat) -> CGSize {
        guard width > 0, size.width > width else { return size }
        return CGSize(width: width, height: size.height * width / size.width)
    }

    func image(width: CGFloat, label: String) -> Image {
        let scale = CGFloat(pixels.width) / fitted(to: width).width
        return label.isEmpty
            ? Image(decorative: pixels, scale: scale)
            : Image(pixels, scale: scale, label: Text(label))
    }
}

/// Draws checked SVG one image at a time, so a page of badges shares a single web view.
@MainActor
final class ImageRasterizer {
    static let shared = ImageRasterizer()

    private let limit: Duration
    private var canvas: ImageCanvas?
    private var last: Task<DrawnImage?, Never>?

    init(limit: Duration = .seconds(10)) {
        self.limit = limit
    }

    func draw(_ image: FfiImage) async -> DrawnImage? {
        let previous = last
        let next = Task { () -> DrawnImage? in
            _ = await previous?.value
            return await self.render(image)
        }
        last = next
        return await next.value
    }

    private func render(_ image: FfiImage) async -> DrawnImage? {
        let current = canvas ?? ImageCanvas()
        canvas = current
        let drawn = await current.draw(image, limit: limit)
        if current.isStuck { canvas = nil }
        return drawn
    }
}

/// A web view without scripts, storage or network access that draws SVG as an image element.
/// Its callbacks hold it weakly: dropping a stuck canvas closes the web view and ends its work.
@MainActor
private final class ImageCanvas: NSObject, WKNavigationDelegate {
    private let web: WKWebView
    private var size = CGSize.zero
    private var waiting: CheckedContinuation<DrawnImage?, Never>?
    /// The last image ran out of time or crashed the page; draw the next one on a new canvas.
    private(set) var isStuck = false

    override init() {
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .nonPersistent()
        config.defaultWebpagePreferences.allowsContentJavaScript = false
        web = WKWebView(frame: .zero, configuration: config)
        super.init()
        web.navigationDelegate = self
        #if os(iOS)
        web.isOpaque = false
        web.backgroundColor = .clear
        web.scrollView.contentInsetAdjustmentBehavior = .never
        #endif
    }

    /// Loading, decoding and the snapshot share one limit, since a hostile image can hang any of them.
    func draw(_ image: FfiImage, limit: Duration) async -> DrawnImage? {
        size = CGSize(width: CGFloat(image.width.rounded(.up)), height: CGFloat(image.height.rounded(.up)))
        web.frame = CGRect(origin: .zero, size: size)
        let timer = Task { [weak self] in
            try await Task.sleep(for: limit)
            self?.abandon()
        }
        defer { timer.cancel() }
        return await withCheckedContinuation { continuation in
            waiting = continuation
            web.loadHTMLString(Self.page(image, size: size), baseURL: nil)
        }
    }

    private static func page(_ image: FfiImage, size: CGSize) -> String {
        """
        <!doctype html><meta name="viewport" content="width=\(Int(size.width)),initial-scale=1">
        <meta http-equiv="Content-Security-Policy" content="default-src 'none';img-src data:;style-src 'unsafe-inline'">
        <style>html,body{margin:0;background:transparent;overflow:hidden}
        img{display:block;object-fit:contain;width:\(Int(size.width))px;height:\(Int(size.height))px}</style>
        <img src="\(image.dataUrl)">
        """
    }

    private func check() {
        web.evaluateJavaScript("document.images[0].naturalWidth > 0") { [weak self] decoded, _ in
            if decoded as? Bool == true { self?.snapshot() } else { self?.finish(nil) }
        }
    }

    private func snapshot() {
        let config = WKSnapshotConfiguration()
        config.rect = web.bounds
        web.takeSnapshot(with: config) { [weak self] shot, _ in
            guard let self else { return }
            #if os(iOS)
            let pixels = shot?.cgImage
            #else
            let pixels = shot?.cgImage(forProposedRect: nil, context: nil, hints: nil)
            #endif
            finish(pixels.map { DrawnImage(pixels: $0, size: self.size) })
        }
    }

    private func finish(_ drawn: DrawnImage?) {
        waiting?.resume(returning: drawn)
        waiting = nil
    }

    private func abandon() {
        guard waiting != nil else { return }
        isStuck = true
        finish(nil)
    }

    func webView(_: WKWebView, didFinish _: WKNavigation!) { check() }
    func webView(_: WKWebView, didFail _: WKNavigation!, withError _: any Error) { finish(nil) }
    func webView(_: WKWebView, didFailProvisionalNavigation _: WKNavigation!, withError _: any Error) { finish(nil) }
    func webViewWebContentProcessDidTerminate(_: WKWebView) { abandon() }
}

/// Places text and linked images in rows, centred on each row.
struct InlineFlow: Layout {
    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache _: inout ()) -> CGSize {
        let rows = rows(width: proposal.width ?? .infinity, subviews: subviews)
        return CGSize(width: rows.map(\.width).max() ?? 0, height: rows.map(\.height).reduce(0, +))
    }

    func placeSubviews(in bounds: CGRect, proposal _: ProposedViewSize, subviews: Subviews, cache _: inout ()) {
        var y = bounds.minY
        for row in rows(width: bounds.width, subviews: subviews) {
            var x = bounds.minX
            for (index, size) in row.items {
                subviews[index].place(at: CGPoint(x: x, y: y + row.height / 2), anchor: .leading,
                                      proposal: ProposedViewSize(size))
                x += size.width
            }
            y += row.height
        }
    }

    private struct Row {
        var items: [(Int, CGSize)] = []
        var width: CGFloat = 0
        var height: CGFloat = 0
    }

    private func rows(width: CGFloat, subviews: Subviews) -> [Row] {
        var rows = [Row()]
        for index in subviews.indices {
            let size = subviews[index].sizeThatFits(ProposedViewSize(width: width, height: nil))
            if !rows[rows.count - 1].items.isEmpty, rows[rows.count - 1].width + size.width > width {
                rows.append(Row())
            }
            rows[rows.count - 1].items.append((index, size))
            rows[rows.count - 1].width += size.width
            rows[rows.count - 1].height = max(rows[rows.count - 1].height, size.height)
        }
        return rows
    }
}
