import SwiftUI
import WebKit

/// The sign-in sheet: the provider's page with just enough chrome around it.
struct SignInSheet: View {
    let controller: SignInController

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                header
                WebViewStack(webViews: controller.webViews)
                footer
            }
            .textStep(.body)
            .navigationTitle(controller.title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { controller.cancel() }
                        .tint(Theme.primary)
                }
                ToolbarItemGroup(placement: .primaryAction) {
                    Button("Back", systemImage: "chevron.backward") { controller.goBack() }
                        .disabled(!controller.chrome.backEnabled)
                        .tint(Theme.primary)
                    Button("Reload", systemImage: "arrow.clockwise") { controller.reload() }
                        .tint(Theme.primary)
                }
            }
        }
        .panelInk()
        .onAppear { controller.start() }
        .onDisappear { controller.close() }
    }

    private var header: some View {
        VStack(spacing: 3) {
            if !controller.host.isEmpty {
                Label(controller.host, systemImage: "lock.fill")
                    .textStep(.note, weight: .semibold)
            }
            Text(controller.chrome.status)
                .textStep(.note)
                .foregroundStyle(.secondary)
            if let notice = controller.chrome.notice {
                Text(notice)
                    .textStep(.note, weight: .semibold)
                    .foregroundStyle(Theme.warning)
            }
        }
        .multilineTextAlignment(.center)
        .frame(maxWidth: .infinity)
        .padding(8)
    }

    private var footer: some View {
        HStack {
            if controller.chrome.hasPopup {
                Button {
                    controller.closePopup()
                } label: {
                    Text("Close popup").tapMargin(13)
                }
            }
            Spacer()
            if controller.chrome.finishing {
                ProgressView()
            }
            Button {
                controller.finish()
            } label: {
                Text(controller.chrome.primaryTitle).tapMargin(13)
            }
            .disabled(!controller.chrome.primaryEnabled)
        }
        .padding(12)
        .tint(Theme.primary)
    }
}

/// Keeps every web view of a sign-in in the window, the last one on top, so an
/// opener keeps running while its popup is shown.
private struct WebViewStack: UIViewRepresentable {
    let webViews: [WKWebView]

    func makeUIView(context _: Context) -> UIView {
        UIView()
    }

    func updateUIView(_ container: UIView, context _: Context) {
        for view in container.subviews where !webViews.contains(where: { $0 === view }) {
            view.removeFromSuperview()
        }
        for view in webViews where view.superview !== container {
            view.frame = container.bounds
            view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
            container.addSubview(view)
        }
        for view in webViews {
            view.isHidden = view !== webViews.last
        }
    }
}
