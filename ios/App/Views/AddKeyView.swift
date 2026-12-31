import SwiftUI

/// Takes an `OpenRouter` API key. The typed text is dropped when the sheet
/// closes, and the saved key is never shown.
struct AddKeyView: View {
    let model: AppModel
    @Environment(\.dismiss) private var dismiss
    @State private var key = ""
    @State private var error: String?

    var body: some View {
        NavigationStack {
            // Scrolls so large text and the keyboard cannot hide the button.
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    Text("API key")
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(.secondary)
                    SecureField("sk-or-v1-…", text: $key)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .submitLabel(.done)
                        .onSubmit(save)
                        .padding(12)
                        .card()
                    if let error {
                        Text(error)
                            .font(.footnote)
                            .foregroundStyle(Theme.risk)
                    }
                    Text("Create a key at openrouter.ai, then paste it here. It is stored in this iPhone’s Keychain.")
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                    Button(action: save) {
                        Text("Connect")
                            .fontWeight(.semibold)
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.large)
                    .tint(Theme.action)
                    .disabled(key.allSatisfy(\.isWhitespace))
                }
                .padding(16)
            }
            .background(Theme.window)
            .navigationTitle("OpenRouter")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
            }
        }
        .onDisappear { key = "" }
    }

    private func save() {
        do {
            try model.saveKey(key)
            key = ""
            dismiss()
        } catch {
            self.error = error.localizedDescription
        }
    }
}

/// Opens the key sheet.
struct AddKeyButton: View {
    let action: () -> Void

    var body: some View {
        Button("Add Key", action: action)
            .font(.subheadline.weight(.semibold))
            .buttonStyle(.bordered)
            .buttonBorderShape(.capsule)
    }
}
