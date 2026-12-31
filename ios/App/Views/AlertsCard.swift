import SwiftUI
import UserNotifications

/// The threshold alert's switch and share. The switch is on only while iOS
/// lets TokenMon notify.
struct AlertsCard: View {
    let model: AppModel
    @State private var enabled = false
    @State private var percent: UInt32 = 0
    @State private var allowed = true
    @Environment(\.scenePhase) private var scenePhase

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Toggle("Notify when usage exceeds threshold", isOn: Binding(get: { enabled }, set: turn))
                .fontWeight(.semibold)
            if enabled {
                Divider()
                picker
            }
            Text(note)
                .textStep(.note)
                .foregroundStyle(.secondary)
        }
        .padding(Spacing.card)
        .card()
        // The user may have changed the permission in iPhone Settings.
        .task(id: scenePhase) { await load() }
    }

    private var note: String {
        allowed
            ? "TokenMon checks when it refreshes, so an alert can arrive late."
            : "Allow notifications for TokenMon in iPhone Settings to use alerts."
    }

    private var picker: some View {
        let settings = model.alertSettings()
        return Picker("Threshold", selection: Binding(get: { percent }, set: choose)) {
            ForEach(settings.lowest...settings.highest, id: \.self) { value in
                Text("\(value)%").tag(value)
            }
        }
        .pickerStyle(.navigationLink)
    }

    private func load() async {
        let settings = model.alertSettings()
        percent = settings.percent
        let status = await Alerts.shared.status()
        // Before the first try there is nothing to explain.
        if status != .notDetermined {
            allowed = status == .authorized
        }
        enabled = status == .authorized && settings.enabled
    }

    private func turn(_ on: Bool) {
        enabled = on
        Task {
            if on {
                allowed = await Alerts.shared.ask()
                enabled = allowed
            }
            await model.setAlerts(enabled: enabled)
        }
    }

    private func choose(_ value: UInt32) {
        percent = value
        Task { await model.setAlerts(percent: value) }
    }
}
