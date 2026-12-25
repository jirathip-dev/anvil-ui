import AnvilUI
import Foundation
import Testing

@MainActor
private final class FakeIconHost: AppIconHost {
    var supportsAlternateIcons = true
    var alternateIconName: String?
    var refuses = false
    private(set) var changes = 0

    func setAlternateIconName(_ name: String?) async throws {
        if refuses { throw CocoaError(.featureUnsupported) }
        changes += 1
        alternateIconName = name
    }
}

@Suite("App icon")
@MainActor
struct AppIconTests {
    private let host = FakeIconHost()

    @Test("A new install matches the iPhone")
    func defaultChoice() {
        #expect(AppIconSetting(host: host).current == .matchPhone)
        #expect(AppIconChoice.allCases.map(\.label) == ["Match iPhone", "Light", "Dark"])
    }

    @Test("Each choice changes the icon and is still chosen after a restart", arguments: AppIconChoice.allCases)
    func survivesRestart(choice: AppIconChoice) async throws {
        host.alternateIconName = choice == .dark ? "AppIconLight" : "AppIconDark"
        try await AppIconSetting(host: host).apply(choice)
        #expect(host.alternateIconName == choice.alternateName)
        #expect(AppIconSetting(host: host).current == choice)
    }

    @Test("Saving other settings does not ask the system to change the icon")
    func unchanged() async throws {
        try await AppIconSetting(host: host).apply(.matchPhone)
        #expect(host.changes == 0)
    }

    @Test("A refused change reports the error and keeps the old icon")
    func refused() async {
        host.refuses = true
        await #expect(throws: CocoaError.self) { try await AppIconSetting(host: host).apply(.dark) }
        #expect(AppIconSetting(host: host).current == .matchPhone)
    }

    @Test("The setting is hidden where the icon cannot change")
    func unavailable() {
        host.supportsAlternateIcons = false
        #expect(!AppIconSetting(host: host).isAvailable)
        #expect(!AppIconSetting(host: nil).isAvailable)
    }
}
