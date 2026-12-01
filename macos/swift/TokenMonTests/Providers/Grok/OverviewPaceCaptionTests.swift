@testable import TokenMon
import XCTest

final class OverviewPaceCaptionTests: XCTestCase {
    func testOverviewPaceCaptionNilWithoutUsedPercent() {
        XCTAssertNil(DailyBudget.overviewPaceCaption(
            period: .weekly, days: [], periodUsedPercent: nil, resetsAt: nil
        ))
    }

    func testOverviewPaceCaptionMatchesTheCardsPace() {
        let today = Calendar.current.startOfDay(for: Date())
        let days = (0..<7).map { offset in
            DailyBudgetDay(
                date: Calendar.current.date(byAdding: .day, value: offset - 6, to: today) ?? today,
                spentUSD: 0,
                budgetUSD: 10
            )
        }
        let resetsAt = Calendar.current.date(byAdding: .day, value: 1, to: today)
        let direct = DailyBudget.pace(
            period: .weekly,
            days: days,
            periodUsedPercent: 20,
            periodStart: DailyBudget.weeklyPacePeriodStart(days: days),
            resetsAt: resetsAt
        ).flatMap(DailyBudget.paceCaption)
        let caption = DailyBudget.overviewPaceCaption(
            period: .weekly, days: days, periodUsedPercent: 20, resetsAt: resetsAt
        )
        XCTAssertNotNil(caption)
        XCTAssertEqual(caption, direct)
    }
}
