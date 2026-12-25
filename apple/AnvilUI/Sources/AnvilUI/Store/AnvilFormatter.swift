import AnvilFFI
import Foundation

/// Pure display-formatting utilities matching `dist/@/lib/fmt.js`, `events.js`, and `stats.js`.
/// Domain logic (diff parsing, check classification/sorting, merge protection, leak hits, settings lists)
/// lives exclusively in `AnvilFFI`.
public enum AnvilFormatter {
    private static let numberFormatter: NumberFormatter = {
        let f = NumberFormatter()
        f.numberStyle = .decimal
        f.locale = Locale(identifier: "en_US_POSIX")
        return f
    }()

    private static let utcDayFormatter: DateFormatter = {
        let f = DateFormatter()
        f.calendar = Calendar(identifier: .gregorian)
        f.timeZone = TimeZone(secondsFromGMT: 0)
        f.locale = Locale(identifier: "en_US_POSIX")
        f.dateFormat = "yyyy-MM-dd"
        return f
    }()

    /// Relative age matching `dist/@/lib/fmt.js` `ago()`.
    public static func ago(_ unixSecs: Int64, now: Int64 = Int64(Date().timeIntervalSince1970)) -> String {
        guard unixSecs > 0 else { return "" }
        let delta = max(Int64(0), now - unixSecs)
        if delta < 60 { return "now" }
        if delta < 3600 { return "\(delta / 60)m" }
        if delta < 86400 { return "\(delta / 3600)h" }
        if delta < 86400 * 30 { return "\(delta / 86400)d" }
        if delta < 86400 * 365 { return "\(delta / (86400 * 30))mo" }
        return "\(delta / (86400 * 365))y"
    }

    public static func shortSha(_ sha: String?) -> String {
        guard let sha else { return "" }
        return String(sha.prefix(7))
    }

    public static func plural(_ n: UInt64, _ one: String, many: String? = nil) -> String {
        "\(n) \(n == 1 ? one : (many ?? "\(one)s"))"
    }

    public static func plural(_ n: Int, _ one: String, many: String? = nil) -> String {
        "\(n) \(n == 1 ? one : (many ?? "\(one)s"))"
    }

    public static func count(_ n: UInt64) -> String {
        numberFormatter.string(from: NSNumber(value: n)) ?? "\(n)"
    }

    public static func count(_ n: Int) -> String {
        numberFormatter.string(from: NSNumber(value: n)) ?? "\(n)"
    }

    public static func byteSize(_ bytes: UInt64) -> String {
        if bytes < 1024 { return "\(bytes) B" }
        if bytes < 1024 * 1024 {
            return String(format: "%.1f KB", Double(bytes) / 1024.0)
        }
        return String(format: "%.1f MB", Double(bytes) / (1024.0 * 1024.0))
    }

    public static func utcDay(_ unixSecs: Int64) -> String {
        utcDayFormatter.string(from: Date(timeIntervalSince1970: TimeInterval(unixSecs)))
    }

    /// Formats a 0..100 percentage matching `dist/@/lib/stats.js` `pct()`.
    public static func percent(_ value: Double) -> String {
        guard value.isFinite, value > 0 else { return "0%" }
        if value < 0.1 { return "<0.1%" }
        if value < 10 {
            let formatted = String(format: "%.1f", value)
            let trimmed = formatted.hasSuffix(".0") ? String(formatted.dropLast(2)) : formatted
            return "\(trimmed)%"
        }
        return "\(Int(value.rounded()))%"
    }

    public static func isMarkdownFile(_ name: String) -> Bool {
        let lower = name.lowercased()
        return lower.hasSuffix(".md") || lower.hasSuffix(".markdown")
    }

    /// Splits `text` around case-insensitive matches of `query` for search highlighting.
    public static func highlightSegments(text: String, query: String) -> [(part: String, isHit: Bool)] {
        let needle = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !needle.isEmpty else { return [(text, false)] }
        var out: [(String, Bool)] = []
        var cursor = text.startIndex
        while cursor < text.endIndex,
              let range = text.range(of: needle, options: [.caseInsensitive], range: cursor..<text.endIndex)
        {
            if range.lowerBound > cursor {
                out.append((String(text[cursor..<range.lowerBound]), false))
            }
            out.append((String(text[range]), true))
            cursor = range.upperBound
        }
        if cursor < text.endIndex || out.isEmpty {
            out.append((String(text[cursor...]), false))
        }
        return out
    }

    /// Counts renderable lines in a diff file (used for collapse threshold).
    public static func diffLineCount(_ file: FfiDiffFile) -> Int {
        file.hunks.reduce(0) { $0 + $1.lines.count }
    }

    /// Assigns consistent scheme color slots to language names, matching `dist/@/lib/stats.js`.
    public static func languageSlots(_ names: [String]) -> [String] {
        let slots = ["a", "link", "g", "p", "c", "r"]
        let prefer: [String: String] = [
            "rust": "a", "swift": "r", "typescript": "link", "javascript": "g",
            "css": "p", "html": "r", "shell": "c", "python": "link",
            "go": "c", "markdown": "p", "toml": "c", "json": "c", "yaml": "c",
        ]
        var used = Set<String>()
        return names.map { name in
            if let want = prefer[name.lowercased()], !used.contains(want) {
                used.insert(want)
                return want
            }
            if let free = slots.first(where: { !used.contains($0) }) {
                used.insert(free)
                return free
            }
            return "o"
        }
    }

    public static func testCodePercent(_ loc: FfiLocSummary) -> Double? {
        let code = loc.prodLoc + loc.testLoc
        if code > 0 {
            return (Double(loc.testLoc) / Double(code)) * 100.0
        }
        return loc.testPct.isFinite ? loc.testPct : nil
    }

    /// Parsed display description and navigation target for one `FfiForgeEvent`.
    public struct EventDescription: Equatable, Sendable {
        public enum Target: Equatable, Hashable, Sendable {
            case issue(repo: String, number: UInt64)
            case pullRequest(repo: String, number: UInt64)
        }

        /// Human-readable detail text. Never contains a commit SHA; see `sha`.
        public let detail: String
        /// Shortened commit SHA shown after `detail`, rendered monospace by the views.
        public let sha: String?
        public let target: Target?
        public let checkClass: FfiCheckClass?

        public init(detail: String, sha: String? = nil, target: Target?, checkClass: FfiCheckClass?) {
            self.detail = detail
            self.sha = sha
            self.target = target
            self.checkClass = checkClass
        }
    }

    public static func describeEvent(_ event: FfiForgeEvent) -> EventDescription {
        let row = activityRow(event: event)
        let target = row.issue.map { EventDescription.Target.issue(repo: event.repo, number: $0) }
            ?? row.pull.map { EventDescription.Target.pullRequest(repo: event.repo, number: $0) }
        return EventDescription(detail: row.detail, sha: row.sha, target: target, checkClass: row.checkClass)
    }

    /// Computes latest event timestamp per repo for dashboard sorting (`dist/@/views/repos.js`).
    public static func lastActivityByRepo(_ events: [FfiForgeEvent]) -> [String: Int64] {
        var result: [String: Int64] = [:]
        for ev in events {
            if let existing = result[ev.repo] {
                if ev.ts > existing { result[ev.repo] = ev.ts }
            } else {
                result[ev.repo] = ev.ts
            }
        }
        return result
    }

    public static func sortedRepos(_ repos: [FfiRepoInfo], events: [FfiForgeEvent]) -> [FfiRepoInfo] {
        let last = lastActivityByRepo(events)
        return repos.sorted { a, b in
            let ta = last[a.name] ?? 0
            let tb = last[b.name] ?? 0
            if ta != tb { return ta > tb }
            return a.name.localizedCompare(b.name) == .orderedAscending
        }
    }

    /// Formats an `Error` cleanly, extracting the verbatim server message from `FfiError`.
    public static func errorMessage(_ error: Error) -> String {
        if let ffi = error as? FfiError {
            switch ffi {
            case let .BadUrl(url): return "Invalid Anvil server URL: \(url)"
            case let .Http(status, message): return message.isEmpty ? "HTTP \(status)" : message
            case let .Network(message, offline):
                return offline ? "Offline: \(message)" : message
            case let .Decode(message): return "Decode error: \(message)"
            case let .InvalidInput(message): return message
            case let .Local(message): return message
            case let .HeadChanged(message): return message
            }
        }
        return error.localizedDescription
    }

    public static func isHttpNotFound(_ error: Error) -> Bool {
        if case let .Http(status, _) = error as? FfiError {
            return status == 404
        }
        return false
    }
}
