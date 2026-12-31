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
    /// Counts the changes to figures that `dashboard` does not carry.
    private var revision = 0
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
        revision += 1
        await postAlerts()
    }

    /// Turns a provider on or off. One turned on is fetched at once.
    func setProvider(_ source: Source, on: Bool) {
        dashboard = tokenMon.setProviderOn(source: source, on: on)
        revision += 1
        if on {
            Task { await refresh() }
        }
    }

    /// Ends the first run: only the providers signed in to stay on.
    func finishSetup() {
        dashboard = tokenMon.finishSetup()
        revision += 1
    }

    /// The plan's windows, with each reset worded for this moment.
    func limits(_ plan: Plan) -> [Limit] {
        _ = revision
        return tokenMon.limits(plan: plan)
    }

    /// The plan's daily budget for the week `weekOffset` weeks from this one.
    func dailyChart(_ plan: Plan, weekOffset: Int32) -> DailyChart? {
        tokenMon.dailyChart(plan: plan, weekOffset: weekOffset)
    }

    /// The `OpenRouter` page, with every model or only the first few.
    func openRouter(showAll: Bool = false) -> OpenRouterPage {
        _ = revision
        return tokenMon.openRouterPage(showAllModels: showAll)
    }

    /// Keeps the API key and fetches its figures.
    ///
    /// - Throws: `KeyError` when the key is not saved.
    func saveKey(_ key: String) throws {
        try tokenMon.saveOpenRouterKey(key: key)
        dashboard = tokenMon.dashboard()
        revision += 1
        Task { await refresh() }
    }

    /// Forgets the API key.
    func removeKey() {
        tokenMon.removeOpenRouterKey()
        revision += 1
    }

    /// The All page.
    func overview() -> Overview {
        _ = revision
        return tokenMon.overview()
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
