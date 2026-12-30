import Observation
import WebKit

/// Drives the web views of one sign-in: reports what they do to the Rust state
/// machine and performs the effects it returns. The rules live in Rust.
@MainActor
@Observable
final class SignInController: NSObject, Identifiable {
    /// The sheet's title.
    let title: String
    /// What the chrome shows.
    private(set) var chrome: SignInView
    /// The main view, then the open popups. The last one is on screen.
    private(set) var webViews: [WKWebView] = []
    /// The host of the https page on screen, empty until one has arrived.
    private(set) var host = ""

    @ObservationIgnored private let window: SignIn
    @ObservationIgnored private let store = WKWebsiteDataStore.nonPersistent()
    @ObservationIgnored private let onComplete: () -> Void
    @ObservationIgnored private let onClose: () -> Void
    @ObservationIgnored private var timers: [SignInTimer: Task<Void, Never>] = [:]
    @ObservationIgnored private var queue: [SignInEvent] = []
    @ObservationIgnored private var isDraining = false

    init(window: SignIn, onComplete: @escaping () -> Void, onClose: @escaping () -> Void) {
        self.window = window
        self.onComplete = onComplete
        self.onClose = onClose
        title = window.title()
        chrome = window.view()
        super.init()
    }

    /// Loads the provider's sign-in page. Calls after the first do nothing.
    func start() {
        guard webViews.isEmpty else { return }
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = store
        configuration.preferences.javaScriptCanOpenWindowsAutomatically = true
        let view = makeView(configuration)
        webViews = [view]
        send(.opened)
        if let url = URL(string: window.startUrl()) {
            view.load(URLRequest(url: url))
        }
    }

    /// Ends the sign-in once the sheet is gone.
    func close() {
        send(.closed)
        timers.values.forEach { $0.cancel() }
        timers = [:]
    }

    func goBack() { send(.backTapped) }
    func reload() { webViews.last?.reload() }
    func closePopup() { send(.closePopupTapped) }
    func finish() { send(.finishTapped) }
    func cancel() { send(.cancelTapped) }

    private func makeView(_ configuration: WKWebViewConfiguration) -> WKWebView {
        let view = WKWebView(frame: .zero, configuration: configuration)
        view.navigationDelegate = self
        view.uiDelegate = self
        return view
    }

    /// Handles events one at a time: an effect can raise the next event while
    /// the current one is still being performed.
    private func send(_ event: SignInEvent) {
        queue.append(event)
        drain()
    }

    private func drain() {
        guard !isDraining else { return }
        isDraining = true
        defer { isDraining = false }
        while !queue.isEmpty {
            perform(window.handle(event: queue.removeFirst()))
        }
    }

    private func perform(_ effects: [SignInEffect]) {
        for effect in effects {
            switch effect {
            case let .startTimer(timer, millis):
                start(timer, after: .milliseconds(Int64(clamping: millis)))
            case let .cancelTimer(timer):
                timers.removeValue(forKey: timer)?.cancel()
            case .goBack:
                webViews.last?.goBack()
            case .closePopup:
                if webViews.count > 1 {
                    remove(webViews[webViews.count - 1])
                }
            case .readCookies:
                readCookies()
            case .close:
                onClose()
            case let .show(view):
                chrome = view
            case .completed:
                onComplete()
            }
        }
    }

    private func start(_ timer: SignInTimer, after delay: Duration) {
        timers.removeValue(forKey: timer)?.cancel()
        timers[timer] = Task {
            do {
                try await Task.sleep(for: delay)
            } catch {
                return
            }
            send(.timerFired(timer: timer))
        }
    }

    private func readCookies() {
        Task {
            let cookies = await store.httpCookieStore.allCookies()
            send(.cookiesRead(cookies: cookies.map { cookie in
                Cookie(
                    name: cookie.name,
                    value: cookie.value,
                    domain: cookie.domain,
                    path: cookie.path,
                    httpOnly: cookie.isHTTPOnly,
                    secure: cookie.isSecure,
                    expiresUnix: cookie.expiresDate?.timeIntervalSince1970
                )
            }))
        }
    }

    private func remove(_ view: WKWebView) {
        guard let index = webViews.firstIndex(of: view), index > 0 else { return }
        webViews.remove(at: index)
        send(.popupClosed)
        showAddress()
        report()
    }

    /// Tells the machine where the page on screen stands.
    private func report() {
        guard let view = webViews.last else { return }
        send(.navigation(
            canGoBack: view.canGoBack,
            isLoading: view.isLoading,
            url: view.url?.absoluteString
        ))
    }

    /// Names the page the lock stands for. A load in progress does not count:
    /// its address is not yet the page on screen.
    private func showAddress() {
        let url = webViews.last?.url
        host = url?.scheme == "https" ? url?.host() ?? "" : ""
    }

    private func allows(_ action: WKNavigationAction) -> Bool {
        let decision = window.decide(
            url: action.request.url?.absoluteString ?? "",
            // A request for a new window has no target frame.
            isMainFrame: action.targetFrame?.isMainFrame ?? true
        )
        perform(decision.effects)
        return decision.allowed
    }
}

extension SignInController: WKNavigationDelegate {
    func webView(
        _: WKWebView,
        decidePolicyFor navigationAction: WKNavigationAction
    ) async -> WKNavigationActionPolicy {
        allows(navigationAction) ? .allow : .cancel
    }

    func webView(_: WKWebView, didStartProvisionalNavigation _: WKNavigation!) {
        report()
    }

    func webView(_: WKWebView, didCommit _: WKNavigation!) {
        showAddress()
        report()
    }

    func webView(_ webView: WKWebView, didFinish _: WKNavigation!) {
        if let url = webView.url?.absoluteString {
            send(.loaded(popup: webView !== webViews.first, url: url))
        }
        showAddress()
        report()
    }

    func webView(_: WKWebView, didFail _: WKNavigation!, withError _: Error) {
        report()
    }

    func webView(_: WKWebView, didFailProvisionalNavigation _: WKNavigation!, withError _: Error) {
        report()
    }
}

extension SignInController: WKUIDelegate {
    func webView(
        _: WKWebView,
        createWebViewWith configuration: WKWebViewConfiguration,
        for navigationAction: WKNavigationAction,
        windowFeatures _: WKWindowFeatures
    ) -> WKWebView? {
        guard allows(navigationAction) else { return nil }
        let popup = makeView(configuration)
        webViews.append(popup)
        showAddress()
        send(.popupOpened)
        return popup
    }

    func webViewDidClose(_ webView: WKWebView) {
        remove(webView)
    }
}
