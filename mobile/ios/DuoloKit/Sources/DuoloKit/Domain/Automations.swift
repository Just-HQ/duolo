import Foundation

/// A scheduled task's time table, read as the desktop reads it (app/src/lib/schedule.ts `fromCron`; contract
/// `automations.schedules`): one of the usual ones, or the 5-field cron as it is. In the computer's time zone.
public enum Schedule: Equatable, Sendable {
    case daily(hour: Int, minute: Int)
    case weekdays(hour: Int, minute: Int)
    /// `day` 0 is Sunday.
    case weekly(day: Int, hour: Int, minute: Int)
    case hourly(minute: Int)
    case custom(String)

    public init(cron: String) {
        let fields = cron.split(whereSeparator: \.isWhitespace).map(String.init)
        let c = fields.joined(separator: " ")
        func number(_ s: String, _ max: Int) -> Int? {
            guard (1...2).contains(s.count), s.allSatisfy(\.isASCIIDigit), let n = Int(s), n <= max else { return nil }
            return n
        }
        if fields.count == 5, fields[2] == "*", fields[3] == "*" {
            if fields[1] == "*", fields[4] == "*", let minute = number(fields[0], 59) {
                self = .hourly(minute: minute)
                return
            }
            if let minute = number(fields[0], 59), let hour = number(fields[1], 23) {
                switch fields[4] {
                case "*":
                    self = .daily(hour: hour, minute: minute)
                    return
                case "1-5":
                    self = .weekdays(hour: hour, minute: minute)
                    return
                case let day where day.count == 1 && number(day, 7) != nil:
                    self = .weekly(day: Int(day)! % 7, hour: hour, minute: minute)
                    return
                default: break
                }
            }
        }
        self = .custom(c)
    }
}

extension Character {
    fileprivate var isASCIIDigit: Bool { isASCII && isNumber }
}

/// What a run came to (contract `automations.runKinds`): its color and icon.
public enum RunKind: String, Sendable {
    case ok, attention, failed, running, stopped, skipped

    /// From `AutomationRunOverview.status`; one not known yet reads as still running.
    public init(status: String) {
        switch status {
        case "ok": self = .ok
        case "attention", "waiting": self = .attention
        case "failed", "error": self = .failed
        case "stopped": self = .stopped
        case "skipped": self = .skipped
        default: self = .running
        }
    }
}

extension AutomationRunOverview {
    public var kind: RunKind { RunKind(status: status) }
}

extension AutomationOverview {
    /// Its latest run that did run (not skipped).
    public var latestRun: AutomationRunOverview? { runs.first { $0.kind != .skipped } }

    /// Wants a look (contract `automations.needsLook`): paused after failing, or its latest run that did run found
    /// something, failed or waits for you (a later skip doesn't hide it).
    public var needsLook: Bool {
        autoPaused || [.attention, .failed].contains(latestRun?.kind)
    }
}

/// Runs of one day, as the run history groups them.
public struct RunDay: Sendable {
    /// The start of the day, in the calendar's time zone.
    public var day: Date
    public var runs: [AutomationRunOverview]
}

public enum RunHistory {
    /// Runs grouped by the day they ran on, newest day first, each day's newest first, all by when they ran (`at`):
    /// a late run (started after its time) still goes to its own day and place.
    public static func byDay(_ runs: [AutomationRunOverview], calendar: Calendar = .current) -> [RunDay] {
        var days: [RunDay] = []
        for run in runs.sorted(by: { $0.at > $1.at }) {
            let day = calendar.startOfDay(for: Date(timeIntervalSince1970: TimeInterval(run.at) / 1000))
            if let i = days.firstIndex(where: { $0.day == day }) {
                days[i].runs.append(run)
            } else {
                days.append(RunDay(day: day, runs: [run]))
            }
        }
        return days.sorted { $0.day > $1.day }
    }
}
