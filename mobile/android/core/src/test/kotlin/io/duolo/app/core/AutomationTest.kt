package io.duolo.app.core

import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Test
import java.time.ZoneId

/** Scheduled tasks read as on the desktop: the cases in the contract (`automations`). Same as iOS (AutomationTests.swift). */
class AutomationTest {
    private val contract = Repo.json("mobile/contract/behavior.json").at("automations")

    private fun JsonElement.text(key: String) = jsonObject[key]?.takeIf { it !is JsonNull }?.jsonPrimitive?.content
    private fun JsonElement.int(key: String) = text(key)!!.toInt()

    @Test
    fun schedulesReadLikeTheDesktop() {
        for (c in contract.at("schedules").jsonArray) {
            val out = c.at("out")
            val expected = when (out.text("kind")) {
                "daily" -> Schedule.Daily(out.int("hour"), out.int("minute"))
                "weekdays" -> Schedule.Weekdays(out.int("hour"), out.int("minute"))
                "weekly" -> Schedule.Weekly(out.int("day"), out.int("hour"), out.int("minute"))
                "hourly" -> Schedule.Hourly(out.int("minute"))
                else -> Schedule.Custom(out.text("cron")!!)
            }
            assertEquals(c.text("cron"), expected, Schedule.parse(c.text("cron")!!))
        }
    }

    @Test
    fun runsReadAsOneKind() {
        for (c in contract.at("runKinds").jsonArray) {
            assertEquals(c.text("status"), c.text("kind"), RunKind.of(c.text("status")!!).name.lowercase())
        }
    }

    @Test
    fun automationsWantALookAsTheContractSays() {
        for (c in contract.at("needsLook").jsonArray) {
            val a = AutomationOverview(
                id = 1,
                autoPaused = c.at("autoPaused").jsonPrimitive.boolean,
                runs = c.at("runs").jsonArray.map { AutomationRunOverview(at = 1, status = it.jsonPrimitive.content) },
            )
            assertEquals(c.text("name"), c.at("out").jsonPrimitive.boolean, a.needsLook)
        }
    }

    @Test
    fun runsGroupByTheDayTheyRanOn() {
        // 2026-12-16 23:40, a late run of 2026-12-15 17:20, then 2026-12-16 17:20 in Shanghai.
        val at = listOf(1_797_412_800_000 + 22_800_000, 1_797_326_400_000, 1_797_412_800_000)
        val days = RunHistory.byDay(at.map { AutomationRunOverview(at = it, status = "ok") }, ZoneId.of("Asia/Shanghai"))
        assertEquals(listOf(2, 1), days.map { it.runs.size })
        assertEquals(listOf(at[0], at[2]), days[0].runs.map { it.at })
        assertEquals(16, days[0].day.dayOfMonth)
    }
}
