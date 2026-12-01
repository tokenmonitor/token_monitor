import SwiftUI

extension View {
    /// Asks "Are you sure you want to <action>?" with Yes and Cancel before
    /// running `perform`, so a stray click cannot sign out or quit.
    /// - Parameters:
    ///   - isPresented: Shows the dialog while true.
    ///   - action: The verb phrase, e.g. "quit TokenMon".
    ///   - perform: Runs only after the user answers Yes.
    func confirmAction(
        isPresented: Binding<Bool>,
        action: String,
        perform: @escaping () -> Void
    ) -> some View {
        confirmationDialog(
            ConfirmAction.question(action),
            isPresented: isPresented,
            titleVisibility: .visible
        ) {
            Button("Yes", role: .destructive, action: perform)
            Button("Cancel", role: .cancel) {}
        }
    }
}

/// Wording shared by every confirm dialog.
enum ConfirmAction {
    /// "Are you sure you want to <action>?"
    static func question(_ action: String) -> String {
        "Are you sure you want to \(action)?"
    }
}
