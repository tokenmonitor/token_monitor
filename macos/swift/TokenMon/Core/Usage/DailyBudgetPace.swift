import Foundation

/// Pace against the pool: period start and headroom.
extension DailyBudget {
    /// Weekly providers (Claude / Grok): the painted window *is* the period, so
    /// the first bar is the start. `resetsAt` is ignored for start resolution.
    /// Preserved prior-window days lead the bars after an early reset but belong
    /// to the old pool, so the start is the first bar that is not one of them.
    static func weeklyPacePeriodStart(
        days: [DailyBudgetDay],
        calendar: Calendar = .current
    ) -> Date? {
        days.first { !$0.isPriorWindow }.map { calendar.startOfDay(for: $0.date) }
    }

    /// Monthly providers (Cursor / OpenCode): always a subscription/billing month.
    ///
    /// 1. `subscriptionMonth` (advances a stale cycle the same way bars do)
    /// 2. else `resetsAt − daysInPeriod` from the bar daily share
    /// 3. else nil
    static func monthlyPacePeriodStart(
        days: [DailyBudgetDay],
        knownStart: Date? = nil,
        resetsAt: Date? = nil,
        now: Date = Date(),
        calendar: Calendar = .current
    ) -> Date? {
        if let bounds = subscriptionMonth(
            knownStart: knownStart,
            resetsAt: resetsAt,
            now: now,
            calendar: calendar
        ) {
            return calendar.startOfDay(for: bounds.start)
        }
        let daily = days.first?.budgetUSD ?? 0
        let daysInPeriod = daysInPeriod(fromDailyBudget: daily, fallback: 0)
        if let resetsAt {
            let resetDay = calendar.startOfDay(for: resetsAt)
            if daysInPeriod > 0 {
                return calendar.date(byAdding: .day, value: -daysInPeriod, to: resetDay)
            }
        }
        return nil
    }

    /// Resolves period start for the given allowance kind.
    static func pacePeriodStart(
        period: AllowancePeriod,
        days: [DailyBudgetDay],
        knownStart: Date? = nil,
        resetsAt: Date? = nil,
        now: Date = Date(),
        calendar: Calendar = .current
    ) -> Date? {
        switch period {
        case .weekly:
            return weeklyPacePeriodStart(days: days, calendar: calendar)
        case .monthly:
            return monthlyPacePeriodStart(
                days: days,
                knownStart: knownStart,
                resetsAt: resetsAt,
                now: now,
                calendar: calendar
            )
        }
    }

    /// Days-in-period implied by an even daily share of a 100% pool.
    static func daysInPeriod(fromDailyBudget daily: Double, fallback: Int) -> Int {
        guard daily > 0 else { return max(0, fallback) }
        return max(1, Int((100.0 / daily).rounded()))
    }

    /// Even-pace headroom for the pool, credited in whole calendar days.
    ///
    ///     earned = dailyBudget × elapsed days through today   (today counts)
    ///
    /// so the on-track allowance grows one day's share at a time: on day 1 of a
    /// weekly pool the allowance is 100/7 ≈ 14.3%, and 7% used leaves 7.3%. The
    /// count is capped at the period length implied by the daily share so
    /// `earned` stays at or below ~100% under clock skew. Pass `elapsedDaysInPeriod` to match
    /// a full-period window; otherwise the budgets of the visible bars through
    /// today are summed.
    ///
    /// On the **final day** of the window the day-based allowance has already
    /// credited the whole pool, but the period may run past the last bar to a
    /// reset instant (e.g. a Thursday-evening reset with a Wednesday last bar).
    /// There the unspent pool is compared against the even share of the time
    /// actually left until reset, so a pool that cannot cover it reads as over
    /// pace.
    static func paceHeadroom(
        days: [DailyBudgetDay],
        periodConsumed: Double,
        elapsedDaysInPeriod: Int? = nil,
        resetsAt: Date? = nil,
        now: Date = Date(),
        calendar: Calendar = .current
    ) -> PaceHeadroom? {
        let days = days.filter { !$0.isPriorWindow }
        guard let first = days.first, first.budgetUSD > 0 else { return nil }
        let today = calendar.startOfDay(for: now)
        let periodLength = max(
            1,
            daysInPeriod(fromDailyBudget: first.budgetUSD, fallback: days.count)
        )
        let elapsedDays: Int
        if let elapsed = elapsedDaysInPeriod {
            elapsedDays = min(max(0, elapsed), periodLength)
        } else {
            elapsedDays = days.filter { calendar.startOfDay(for: $0.date) <= today }.count
        }
        let earned = first.budgetUSD * Double(elapsedDays)
        let consumed = max(0, periodConsumed)
        var headroomToday = earned - consumed
        if let resetsAt, resetsAt > now, elapsedDays >= periodLength {
            let daysUntilReset = resetsAt.timeIntervalSince(now) / 86_400
            let remainingPool = first.budgetUSD * Double(periodLength) - consumed
            headroomToday = remainingPool - first.budgetUSD * daysUntilReset
        }
        return PaceHeadroom(
            dailyBudget: first.budgetUSD,
            earned: earned,
            periodConsumed: consumed,
            headroomToday: headroomToday,
            resetsAt: resetsAt
        )
    }

    /// Footer caption for a pace headroom. Shared by the Grok daily-use chart and
    /// the weekly/monthly bars so the wording and thresholds stay in sync.
    ///
    /// One plain sentence about what to do: the headroom is how much more can be
    /// used today and still last the whole period at an even pace. The same
    /// wording serves a first-day surplus and one banked from unused prior days.
    /// The period noun ("week" or "month") comes from the daily share: at least
    /// 100/14 percent a day is a weekly pool. Mirrors `DailyBudget::pace_caption`
    /// in `common/crates/tokenmon-core/src/usage/pace.rs`; both are checked
    /// against `common/testdata/pace_captions.json`.
    static func paceCaption(_ pace: PaceHeadroom) -> String? {
        let bankEpsilon = 0.05
        let weeklyMinimumDailyShare = 100.0 / 14.0
        if pace.periodConsumed <= 0.001 && pace.dailyBudget <= 0 { return nil }
        let noun = pace.dailyBudget >= weeklyMinimumDailyShare ? "week" : "month"
        if pace.periodConsumed <= 0.001, pace.earned <= pace.dailyBudget + bankEpsilon {
            return String(format: "No usage yet · %.1f%% today", pace.dailyBudget)
        }
        if pace.headroomToday < 0 {
            return String(format: "Over by %.1f%%: ease off to last all %@", -pace.headroomToday, noun)
        }
        if pace.headroomToday < bankEpsilon {
            return "On pace: nothing extra to use today"
        }
        return String(format: "Use up to %.1f%% more today to last all %@", pace.headroomToday, noun)
    }

    /// Live pace of a Daily Budget card, shared by the bars and the Overview
    /// cards so both say the same thing. Weekly windows earn from visible bars
    /// when the start is unknown; monthly ones need a subscription start.
    /// Today is an elapsed day, so the on-track allowance includes its share.
    static func pace(
        period: AllowancePeriod,
        days: [DailyBudgetDay],
        periodUsedPercent: Double?,
        periodStart: Date?,
        resetsAt: Date?
    ) -> PaceHeadroom? {
        guard let periodUsedPercent else { return nil }
        let start = periodStart ?? pacePeriodStart(period: period, days: days)
        let elapsedDays: Int?
        if let start {
            elapsedDays = elapsedDaysThroughToday(from: start)
        } else if period == .weekly {
            elapsedDays = nil
        } else {
            return nil
        }
        return paceHeadroom(
            days: days,
            periodConsumed: periodUsedPercent,
            elapsedDaysInPeriod: elapsedDays,
            resetsAt: resetsAt
        )
    }

    /// The pace sentence of a provider's current-period Daily Budget card, for
    /// the Overview card under its reset caption. Resolves the period start the
    /// way `WeeklyDailyBudgetBarsView` and `MonthlyDailyBudgetBarsView` do.
    /// `nil` when there is no live used percent or no way to place the period.
    static func overviewPaceCaption(
        period: AllowancePeriod,
        days: [DailyBudgetDay],
        periodUsedPercent: Double?,
        periodStart: Date? = nil,
        resetsAt: Date?
    ) -> String? {
        let start: Date?
        switch period {
        case .weekly:
            start = weeklyPacePeriodStart(days: days)
        case .monthly:
            start = monthlyPacePeriodStart(days: days, knownStart: periodStart, resetsAt: resetsAt)
        }
        return pace(
            period: period,
            days: days,
            periodUsedPercent: periodUsedPercent,
            periodStart: start,
            resetsAt: resetsAt
        ).flatMap(paceCaption)
    }

    /// Grok's weekly pool is paced over its billing-period week: the whole
    /// window has elapsed through today from the week's first day.
    static func grokPaceCaption(
        week: DailyUsageWeek,
        periodUsedPercent: Double?,
        resetsAt: Date?
    ) -> String? {
        guard let periodUsedPercent else { return nil }
        return paceHeadroom(
            days: week.budgetDays,
            periodConsumed: periodUsedPercent,
            elapsedDaysInPeriod: elapsedDaysThroughToday(from: week.weekStart),
            resetsAt: resetsAt
        ).flatMap(paceCaption)
    }
}

extension DailyUsageWeek {
    /// The week's days as daily-budget days: each day's share of the weekly
    /// pool against the even daily cap.
    var budgetDays: [DailyBudgetDay] {
        displayDays.map {
            DailyBudgetDay(
                date: $0.dayStart,
                spentUSD: $0.totalPercent,
                budgetUSD: GrokDailyUsageBuilder.dailyCapPercent
            )
        }
    }
}
