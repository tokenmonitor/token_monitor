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

extension Source {
    /// The look of the provider a card or a reset belongs to.
    var kind: PlanKind {
        switch self {
        case .plan(let plan): plan.kind
        case .openRouter: .openrouter
        }
    }
}
