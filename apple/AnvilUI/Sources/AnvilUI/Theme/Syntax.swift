import AnvilFFI
import SwiftUI

extension AnvilPalette {
    /// Rust owns tokenization and emphasis offsets, including combining characters.
    func source(_ text: String, path: String, emphasis: FfiEmphasisSpan? = nil, added: Bool = false) -> AttributedString {
        guard !text.isEmpty else { return AttributedString(" ") }
        var result = AttributedString()
        for run in syntaxRuns(path: path, text: text, emphasis: emphasis) {
            var span = AttributedString(run.text)
            let color: Color = switch run.role {
            case .plain: fg
            case .keyword: codeKeyword
            case .typeName: codeType
            case .literal: codeString
            case .comment: mute
            case .number: codeNumber
            case .macro: codeMacro
            }
            span.foregroundColor = color
            if run.emphasized {
                span.backgroundColor = added ? addEmphasis : delEmphasis
            }
            result += span
        }
        return result
    }
}
