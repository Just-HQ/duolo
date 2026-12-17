import Foundation
import Testing

@testable import DuoloKit

/// Scheduled tasks read as on the desktop: the cases in the contract (`automations`).
@Suite struct AutomationTests {
    let contract = try! Repo.json("mobile/contract/behavior.json")["automations"]

    @Test func schedulesReadLikeTheDesktop() {
        for c in contract["schedules"].array {
            let out = c["out"]
            let expected: Schedule =
                switch out["kind"].string {
                case "daily": .daily(hour: Int(out["hour"].int!), minute: Int(out["minute"].int!))
                case "weekdays": .weekdays(hour: Int(out["hour"].int!), minute: Int(out["minute"].int!))
                case "weekly": .weekly(day: Int(out["day"].int!), hour: Int(out["hour"].int!), minute: Int(out["minute"].int!))
                case "hourly": .hourly(minute: Int(out["minute"].int!))
                default: .custom(out["cron"].string)
                }
            #expect(Schedule(cron: c["cron"].string) == expected, "\(c["cron"].string)")
        }
    }

    @Test func runsReadAsOneKind() {
        for c in contract["runKinds"].array {
            #expect(RunKind(status: c["status"].string).rawValue == c["kind"].string, "\(c["status"].string)")
        }
    }

    @Test func automationsWantALookAsTheContractSays() throws {
        for c in contract["needsLook"].array {
            let runs = c["runs"].array.map { #"{"at": 1, "status": "\#($0.string)", "summary": ""}"# }.joined(separator: ",")
            let json = #"{"id": 1, "name": "Audit", "cron": "0 9 * * *", "enabled": true, "autoPaused": \#(c["autoPaused"].bool), "prompt": "", "runs": [\#(runs)]}"#
            let a = try JSONDecoder().decode(AutomationOverview.self, from: Data(json.utf8))
            #expect(a.needsLook == c["out"].bool, "\(c["name"].string)")
        }
    }

    @Test func runsGroupByTheDayTheyRanOn() throws {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "Asia/Shanghai")!
        // 2026-12-16 23:40, a late run of 2026-12-15 17:20, then 2026-12-16 17:20 in Shanghai.
        let at: [Int64] = [1_797_412_800_000 + 22_800_000, 1_797_326_400_000, 1_797_412_800_000]
        let json = "[" + at.map { #"{"at": \#($0), "status": "ok", "summary": ""}"# }.joined(separator: ",") + "]"
        let runs = try JSONDecoder().decode([AutomationRunOverview].self, from: Data(json.utf8))
        let days = RunHistory.byDay(runs, calendar: calendar)
        #expect(days.map(\.runs.count) == [2, 1])
        #expect(days[0].runs.map(\.at) == [at[0], at[2]])
        #expect(calendar.component(.day, from: days[0].day) == 16)
    }
}
