import SwiftUI

/// A day's upright bar, in the app and on the widgets: the size of the Mac's
/// stem in `charts.slint`.
enum DayStem {
    static let width: CGFloat = 12
    /// The Mac's height, which a widget with more or less room departs from.
    static let height: CGFloat = 68
    static let radius: CGFloat = 5
    /// The corners, which every fill in the stem has too.
    static let shape = RoundedRectangle(cornerRadius: radius)
    /// The least a fill is drawn, so a small one still shows.
    static let least: CGFloat = 6
}
