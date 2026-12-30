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
    /// A refresh is running or waiting its turn.
    var isRefreshing: Bool { refreshes > 0 }
    /// The sign-in sheet on screen.
    var signIn: SignInController?

    private var refreshes = 0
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

    /// Fetches every signed-in plan.
    func refresh() async {
        refreshes += 1
        defer { refreshes -= 1 }
        dashboard = await tokenMon.refresh()
        await postAlerts()
    }

    /// The plan's daily budget for the week `weekOffset` weeks from this one.
    func dailyChart(_ plan: Plan, weekOffset: Int32) -> DailyChart? {
        tokenMon.dailyChart(plan: plan, weekOffset: weekOffset)
    }

    /// The All page.
    func overview() -> Overview {
        tokenMon.overview()
    }

    func alertSettings() -> AlertSettings {
        tokenMon.alertSettings()
    }

    /// Turns the threshold alert on or off.
    func setAlerts(enabled: Bool) async {
        tokenMon.setAlertsEnabled(on: enabled)
        await postAlerts()
    }

    /// Sets the share used that raises an alert.
    func setAlerts(percent: UInt32) async {
        tokenMon.setAlertPercent(percent: percent)
        await postAlerts()
    }

    /// Shows the alerts now due. Without permission none is taken, so it is
    /// still due once permission is given.
    private func postAlerts() async {
        guard await Alerts.shared.allowed() else { return }
        for alert in tokenMon.dueAlerts() {
            await Alerts.shared.post(alert)
        }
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
