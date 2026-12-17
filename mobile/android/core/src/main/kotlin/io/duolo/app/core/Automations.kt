package io.duolo.app.core

import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId

/**
 * A scheduled task's time table, read as the desktop reads it (app/src/lib/schedule.ts `fromCron`; contract
 * `automations.schedules`): one of the usual ones, or the 5-field cron as it is. In the computer's time zone.
 * Same as iOS (Automations.swift).
 */
sealed interface Schedule {
    data class Daily(val hour: Int, val minute: Int) : Schedule
    data class Weekdays(val hour: Int, val minute: Int) : Schedule
    /** [day] 0 is Sunday. */
    data class Weekly(val day: Int, val hour: Int, val minute: Int) : Schedule
    data class Hourly(val minute: Int) : Schedule
    data class Custom(val cron: String) : Schedule

    companion object {
        fun parse(cron: String): Schedule {
            val fields = cron.trim().split(Regex("\\s+")).filter { it.isNotEmpty() }
            fun number(s: String, max: Int) = s.takeIf { it.length in 1..2 && it.all { c -> c in '0'..'9' } }?.toInt()?.takeIf { it <= max }
            if (fields.size == 5 && fields[2] == "*" && fields[3] == "*") {
                val minute = number(fields[0], 59)
                if (fields[1] == "*" && fields[4] == "*" && minute != null) return Hourly(minute)
                val hour = number(fields[1], 23)
                if (minute != null && hour != null) {
                    val day = fields[4]
                    when {
                        day == "*" -> return Daily(hour, minute)
                        day == "1-5" -> return Weekdays(hour, minute)
                        day.length == 1 && number(day, 7) != null -> return Weekly(day.toInt() % 7, hour, minute)
                    }
                }
            }
            return Custom(fields.joinToString(" "))
        }
    }
}

/** What a run came to (contract `automations.runKinds`): its color and icon. */
enum class RunKind {
    OK, ATTENTION, FAILED, RUNNING, STOPPED, SKIPPED;

    companion object {
        /** From [AutomationRunOverview.status]; one not known yet reads as still running. */
        fun of(status: String) = when (status) {
            "ok" -> OK
            "attention", "waiting" -> ATTENTION
            "failed", "error" -> FAILED
            "stopped" -> STOPPED
            "skipped" -> SKIPPED
            else -> RUNNING
        }
    }
}

val AutomationRunOverview.kind: RunKind get() = RunKind.of(status)

/** Its latest run that did run (not skipped). */
val AutomationOverview.latestRun: AutomationRunOverview? get() = runs.firstOrNull { it.kind != RunKind.SKIPPED }

/**
 * Wants a look (contract `automations.needsLook`): paused after failing, or its latest run that did run found
 * something, failed or waits for you (a later skip doesn't hide it).
 */
val AutomationOverview.needsLook: Boolean
    get() = autoPaused || latestRun?.kind in setOf(RunKind.ATTENTION, RunKind.FAILED)

/** Runs of one day, as the run history groups them. */
data class RunDay(val day: LocalDate, val runs: List<AutomationRunOverview>)

object RunHistory {
    /**
     * Runs grouped by the day they ran on, newest day first, each day's newest first, all by when they ran (`at`): a late
     * run (started after its time) still goes to its own day and place.
     */
    fun byDay(runs: List<AutomationRunOverview>, zone: ZoneId = ZoneId.systemDefault()): List<RunDay> =
        runs.sortedByDescending { it.at }.groupBy { Instant.ofEpochMilli(it.at).atZone(zone).toLocalDate() }
            .map { (day, runs) -> RunDay(day, runs) }
            .sortedByDescending { it.day }
}
