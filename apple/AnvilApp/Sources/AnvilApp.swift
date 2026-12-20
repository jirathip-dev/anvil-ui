import AnvilUI
import SwiftUI

@main
struct AnvilApp: App {
    @State private var store = AnvilAppStore()

    var body: some Scene {
        WindowGroup {
            AnvilRootView(store: store)
        }
    }
}
