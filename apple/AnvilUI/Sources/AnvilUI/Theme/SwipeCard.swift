import SwiftUI

/// A page with `header` above rows that can be swiped, on one soft card. Before iOS 27 only a system list
/// can swipe, so there the rows sit on the card of that list.
struct SwipeCard<Item, ID: Hashable, Header: View, Row: View>: View {
    @Environment(\.anvilPalette) private var palette
    let items: [Item]
    let id: KeyPath<Item, ID>
    @ViewBuilder let header: () -> Header
    @ViewBuilder let row: (Item) -> Row

    var body: some View {
        if #available(iOS 27.0, macOS 27.0, *) {
            card
        } else {
            list
        }
    }

    @available(iOS 27.0, macOS 27.0, *)
    private var card: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: Metrics.row) {
                header()
                if !items.isEmpty {
                    VStack(spacing: 0) {
                        ForEach(items, id: id) { item in
                            row(item)
                            if item[keyPath: id] != items.last?[keyPath: id] {
                                Divider().overlay(palette.line)
                            }
                        }
                    }
                    .clipShape(Rectangle().inset(by: -14))
                    .anvilRows()
                }
            }
            .padding(Metrics.sheet)
        }
        .swipeActionsContainer()
    }

    private var list: some View {
        List {
            Section {
                ForEach(items, id: id) { item in
                    row(item)
                        .listRowSeparatorTint(palette.line)
                        .alignmentGuide(.listRowSeparatorLeading) { _ in 0 }
                }
                .listRowBackground(palette.raisedBottom)
                .listRowInsets(EdgeInsets(top: 0, leading: 14, bottom: 0, trailing: 14))
            } header: {
                VStack(alignment: .leading, spacing: Metrics.row, content: header)
                    .textCase(nil)
                    .listRowInsets(EdgeInsets(top: Metrics.sheet, leading: 0, bottom: Metrics.row, trailing: 0))
            }
        }
        .scrollContentBackground(.hidden)
    }
}
