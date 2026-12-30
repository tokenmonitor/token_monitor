extension Plan {
    /// The look of the bridge's plan.
    var kind: PlanKind {
        switch self {
        case .claude: .claude
        case .chatGpt: .chatgpt
        case .grok: .grok
        }
    }
}
