import AnvilFFI
@testable import AnvilUI
import CoreGraphics
import Foundation
import SwiftUI
import Testing

#if os(macOS)
/// Wakes a waiting test when the view or its client does something.
private final class Changes: Sendable {
    private let stream: AsyncStream<Void>
    private let continuation: AsyncStream<Void>.Continuation

    init() {
        (stream, continuation) = AsyncStream.makeStream(bufferingPolicy: .bufferingNewest(1))
    }

    func notify() { continuation.yield() }

    /// Returns false once the test is cancelled.
    func next() async -> Bool {
        for await _ in stream { return true }
        return false
    }
}

/// Reports each layout SwiftUI asks for, since a window that is never shown does not lay itself out.
private final class WatchedHost: NSHostingView<AnyView> {
    var onLayoutRequest: (() -> Void)?

    override var needsLayout: Bool {
        didSet { if needsLayout { onLayoutRequest?() } }
    }
}
#endif

@Suite("Markdown images")
@MainActor
struct ImageTests {
    private func store(_ mock: MockAnvilClient? = nil) async -> AnvilAppStore {
        let defaults = UserDefaults(suiteName: "images-\(UUID().uuidString)")!
        let store = AnvilAppStore(defaults: defaults, secretStore: InMemorySecretStore()) { url, actor, token in
            mock ?? MockAnvilClient(baseUrl: url, actor: actor, token: token)
        }
        await store.connect(startLiveStream: false)
        return store
    }

    private func image(_ path: String) -> FfiMdImage {
        FfiMdImage(repo: "demo", gitRef: "abcdef1", path: path, width: nil, height: nil)
    }

    private func centre(_ image: CGImage) -> [UInt8] {
        var pixel = [UInt8](repeating: 0, count: 4)
        let context = CGContext(data: &pixel, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4,
                                space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        context?.draw(image, in: CGRect(x: 0, y: 0, width: 1, height: 1))
        return pixel
    }

    @Test("An SVG draws at its size and its script does nothing", .timeLimit(.minutes(1)))
    func draws() async throws {
        let store = await store()
        let drawn = try #require(await store.drawImage(image("logo.svg")))
        #expect(drawn.size == CGSize(width: 20, height: 10))
        #expect(drawn.pixels.width >= 20)
        let pixel = centre(drawn.pixels)
        #expect(pixel[0] > 200 && pixel[1] < 80 && pixel[2] < 80)
        #expect(drawn.fitted(to: 10) == CGSize(width: 10, height: 5))
        #expect(drawn.fitted(to: 0) == drawn.size)
    }

    @Test("Broken and unsupported images fall back to alt text", .timeLimit(.minutes(1)))
    func fallsBack() async {
        let store = await store()
        #expect(await store.drawImage(image("broken.svg")) == nil)
        #expect(await store.drawImage(image("photo.png")) == nil)
        #expect(await store.drawImage(image("logo.svg")) != nil)
    }

    @Test("A branch image is asked for again and a commit image is not", .timeLimit(.minutes(1)))
    func branchMoves() async throws {
        let mock = MockAnvilClient()
        let store = await store(mock)
        let branch = FfiMdImage(repo: "demo", gitRef: "staging", path: "logo.svg", width: nil, height: nil)
        let commit = FfiMdImage(repo: "demo", gitRef: String(repeating: "a1", count: 20), path: "logo.svg",
                                width: nil, height: nil)
        for image in [branch, commit] {
            #expect(await store.drawImage(image)?.size.width == 20)
        }
        let unchanged = try #require(await store.drawImage(branch))
        #expect(await store.drawImage(branch)?.pixels === unchanged.pixels)
        mock.widened = ["logo.svg"]
        await store.refreshTopLevel()
        #expect(await store.drawImage(branch)?.size.width == 760)
        #expect(await store.drawImage(commit)?.size.width == 20)
        #expect(mock.requestedImages.filter { $0 == commit }.count == 1)
        #expect(mock.requestedImages.filter { $0 == branch }.count == 4)
    }

    @Test("An image from the old server is dropped after a server change", .timeLimit(.minutes(1)))
    func serverChanges() async {
        let (asked, continuation) = AsyncStream.makeStream(of: Void.self)
        let gate = RequestGate()
        let old = MockAnvilClient()
        old.imageGate = gate
        old.onImageRequest = { continuation.yield() }
        let new = MockAnvilClient()
        new.widened = ["logo.svg"]
        let defaults = UserDefaults(suiteName: "images-\(UUID().uuidString)")!
        let store = AnvilAppStore(defaults: defaults, secretStore: InMemorySecretStore()) { url, _, _ in
            url == "http://new.test" ? new : old
        }
        await store.connect(startLiveStream: false)
        let commit = FfiMdImage(repo: "demo", gitRef: String(repeating: "a1", count: 20), path: "logo.svg",
                                width: nil, height: nil)
        let late = Task { await store.drawImage(commit) }
        for await _ in asked { break }
        await store.updatePreferences { $0.serverURL = "http://new.test" }
        await gate.release()
        #expect(await late.value == nil)
        #expect(await store.drawImage(commit)?.size.width == 760)
        #expect(new.requestedImages == [commit])
    }

    @Test("The README logo crosses the bridge pinned to its commit")
    func bridge() {
        let blocks = markdownBlocks(text: "# <img src=\"assets/logo/anvil-light.svg\" width=\"48\" height=\"48\" alt=\"\"> anvil-ui",
                                    context: FfiMdContext(repo: "anvil-ui", gitRef: "staging", commit: "abcdef1",
                                                          commitsEnabled: true, source: .file))
        guard case let .heading(1, parts) = blocks.first else {
            Issue.record("Missing heading")
            return
        }
        #expect(parts.map(\.text).joined() == " anvil-ui")
        #expect(parts.first?.image == FfiMdImage(repo: "anvil-ui", gitRef: "abcdef1", path: "assets/logo/anvil-light.svg",
                                                 width: 48, height: 48))
    }

    @Test("A hostile image runs out of time and the next one still draws", .timeLimit(.minutes(1)))
    func recovers() async {
        var body = "%3Crect%20id=%22a0%22%20width=%229%22%20height=%229%22/%3E"
        for level in 1...9 {
            let copies = String(repeating: "%3Cuse%20href=%22%23a\(level - 1)%22/%3E", count: 10)
            body += "%3Cg%20id=%22a\(level)%22%3E\(copies)%3C/g%3E"
        }
        let bomb = "data:image/svg+xml,%3Csvg%20xmlns=%22http://www.w3.org/2000/svg%22%20width=%2220%22%20height=%2210%22%3E\(body)%3C/svg%3E"
            .replacingOccurrences(of: "\"", with: "%22")
        let rasterizer = ImageRasterizer(limit: .seconds(4))
        async let hostile = rasterizer.draw(FfiImage(dataUrl: bomb, width: 20, height: 10))
        let logo = FfiImage(dataUrl: "data:image/svg+xml,\(MockAnvilClient.svg)", width: 20, height: 10)
        #expect(await hostile == nil)
        #expect(await rasterizer.draw(logo) != nil)
        #expect(await rasterizer.draw(logo) != nil)
    }

    #if os(macOS)
    private func open(_ view: some View, width: CGFloat, changes: Changes) -> NSWindow {
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: width, height: 900),
                              styleMask: [.borderless], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        let host = WatchedHost(rootView: AnyView(view.frame(maxHeight: .infinity, alignment: .top)))
        host.sizingOptions = []
        host.onLayoutRequest = { changes.notify() }
        window.contentView = host
        return window
    }

    /// Lays the window out after each change; the test's time limit ends a wait that never comes true.
    private func settle(_ window: NSWindow, _ changes: Changes, until condition: () -> Bool) async -> Bool {
        window.layoutIfNeeded()
        while !condition() {
            guard await changes.next() else { return false }
            window.layoutIfNeeded()
        }
        return true
    }

    @Test("Images follow the window when it narrows and widens", .timeLimit(.minutes(1)), arguments: [
        "![a](wide.svg)",
        "[![a](wide.svg)](https://example.com)",
        "Before [![a](wide.svg)](https://example.com) after",
        "- [![a](wide.svg)](https://example.com)",
        "> [![a](wide.svg)](https://example.com)",
    ])
    func resizes(text: String) async {
        let store = await store()
        let changes = Changes()
        var size = CGSize.zero
        let view = MarkdownBlockView(text, scope: store.markdownScope(repo: "demo"))
            .environment(store)
            .onGeometryChange(for: CGSize.self) { $0.size } action: {
                size = $0
                changes.notify()
            }
        let window = open(view, width: 800, changes: changes)
        defer { window.close() }
        // The image is 760 x 380, so its height shows the width it was drawn at.
        #expect(await settle(window, changes) { size.width == 800 && size.height >= 360 }, "\(size)")
        window.setContentSize(NSSize(width: 400, height: 900))
        #expect(await settle(window, changes) { size.width == 400 && (170...260).contains(size.height) }, "\(size)")
        window.setContentSize(NSSize(width: 800, height: 900))
        #expect(await settle(window, changes) { size.width == 800 && size.height >= 360 }, "\(size)")
    }

    @Test("An open page redraws a branch image after a refresh and a server change", .timeLimit(.minutes(1)))
    func redraws() async {
        let mock = MockAnvilClient()
        let store = await store(mock)
        let changes = Changes()
        var height = CGFloat.zero
        let view = MarkdownBlockView("![a](logo.svg)", scope: store.markdownScope(repo: "demo"))
            .environment(store)
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: {
                height = $0
                changes.notify()
            }
        mock.onImageRequest = { changes.notify() }
        let window = open(view, width: 800, changes: changes)
        defer { window.close() }
        #expect(await settle(window, changes) { mock.requestedImages.count == 1 })
        mock.widened = ["logo.svg"]
        await store.refreshTopLevel()
        #expect(await settle(window, changes) { height >= 360 }, "\(height)")
        mock.widened = []
        await store.connect(startLiveStream: false)
        #expect(await settle(window, changes) { height < 60 }, "\(height)")
    }

    private func comment(_ body: String, line: UInt64? = nil) -> FfiIssueComment {
        FfiIssueComment(id: 7, repo: "demo", number: 1, author: "kai", body: body, createdAt: 1,
                        filePath: line.map { _ in "a.txt" }, line: line, side: line.map { _ in "new" })
    }

    @Test("Issue text loads images from the default branch", .timeLimit(.minutes(1)))
    func issueImages() async {
        let changes = Changes()
        let mock = MockAnvilClient()
        mock.onImageRequest = { changes.notify() }
        mock.sampleIssue.body = "![body](docs/body.svg)"
        mock.issueComments = [comment("![note](docs/note.svg)")]
        let store = await store(mock)
        let window = open(IssueDetailView(store: store, repo: "demo", number: 1).environment(store), width: 600,
                          changes: changes)
        defer { window.close() }
        let wanted = Set(["docs/body.svg", "docs/note.svg"].map {
            FfiMdImage(repo: "demo", gitRef: "staging", path: $0, width: nil, height: nil)
        })
        #expect(await settle(window, changes) { Set(mock.requestedImages) == wanted }, "\(mock.requestedImages)")
    }

    @Test("Inline diff comments load images from the head commit", .timeLimit(.minutes(1)))
    func diffImages() async {
        let changes = Changes()
        let mock = MockAnvilClient()
        mock.onImageRequest = { changes.notify() }
        let store = await store(mock)
        let config = DiffInlineCommentConfig(
            comments: [comment("![seen](docs/seen.svg)", line: 1), comment("![stray](docs/stray.svg)", line: 90)],
            scope: store.markdownScope(pr: mock.samplePR), canAdd: true, draftKeyPrefix: "t"
        ) { _, _ in }
        let line = FfiDiffLine(kind: .add, text: "x", oldLine: nil, newLine: 1, emphasis: nil)
        let hunk = FfiDiffHunk(header: "@@ -0,0 +1 @@", oldStart: 0, newStart: 1, section: "", lines: [line])
        let file = FfiDiffFile(oldPath: nil, newPath: "a.txt", path: "a.txt", status: .modified, binary: false,
                               oldMode: nil, newMode: nil, hunks: [hunk], additions: 1, deletions: 0)
        let window = open(DiffViewerView(store: store, files: [file], inlineConfig: config).environment(store), width: 600,
                          changes: changes)
        defer { window.close() }
        let wanted = Set(["docs/seen.svg", "docs/stray.svg"].map {
            FfiMdImage(repo: "demo", gitRef: "abcdef1234567", path: $0, width: nil, height: nil)
        })
        #expect(await settle(window, changes) { Set(mock.requestedImages) == wanted }, "\(mock.requestedImages)")
    }
    #endif
}
