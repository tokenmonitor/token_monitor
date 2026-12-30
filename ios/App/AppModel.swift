import Foundation
import Observation
import WidgetKit

/// What the screens show, and the actions they can take.
@MainActor
@Observable
final class AppModel {
    /// Every plan's state. The bridge has written the widget's copy by the time
    /// it changes.
    private(set) var dashboard: Dashboard {
        didSet {
            if dashboard != oldValue {
                WidgetCenter.shared.reloadAllTimelines()
            }
        }
    }
    /// A refresh is running.
    private(set) var isRefreshing = false
    /// The sign-in sheet on screen.
    var signIn: SignInController?

    @ObservationIgnored private let tokenMon: TokenMon

    /// Opens the stored sessions.
    ///
    /// - Throws: `SetupError` or a file error when the app cannot start.
    init() throws {
        let support = try FileManager.default.url(
            for: .applicationSupportDirectory,
            in: .userDomainMask,
            appropriateFor: nil,
            create: true
        )
        let data = support.appending(path: "TokenMon", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: data, withIntermediateDirectories: true)
        guard let shared = SharedFolder.url else {
            throw CocoaError(.fileNoSuchFile)
        }
        tokenMon = try TokenMon.open(
            dataDir: data.path(percentEncoded: false),
            widgetDir: shared.path(percentEncoded: false),
            storage: Keychain()
        )
        dashboard = tokenMon.dashboard()
    }

    /// Fetches every signed-in plan. A call while one runs does nothing.
    func refresh() async {
        guard !isRefreshing else { return }
        isRefreshing = true
        defer { isRefreshing = false }
        dashboard = await tokenMon.refresh()
    }

    /// Shows the sign-in sheet for `plan`.
    func startSignIn(_ plan: Plan) {
        signIn = SignInController(
            window: tokenMon.signIn(plan: plan),
            onComplete: { [weak self] in
                Task { await self?.refresh() }
            },
            onClose: { [weak self] in
                self?.signIn = nil
            }
        )
    }

    /// Rereads the plans after the sheet closed.
    func reload() {
        dashboard = tokenMon.dashboard()
    }

    /// Forgets the plan's session.
    func signOut(_ plan: Plan) {
        dashboard = tokenMon.signOut(plan: plan)
    }
}
