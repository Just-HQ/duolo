package io.duolo.app

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.SwipeToDismissBox
import androidx.compose.material3.SwipeToDismissBoxValue
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberSwipeToDismissBoxState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import kotlinx.coroutines.launch
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.duolo.app.core.AutomationOverview
import io.duolo.app.core.AutomationRunOverview
import io.duolo.app.core.Command
import io.duolo.app.core.Localizer
import io.duolo.app.core.RunHistory
import io.duolo.app.core.RunKind
import io.duolo.app.core.Schedule
import io.duolo.app.core.kind
import io.duolo.app.core.latestRun
import io.duolo.app.core.needsLook
import java.time.LocalDate
import java.time.LocalTime
import java.time.format.TextStyle

/** Failures in a row that pause a scheduled task; keep aligned with crates/duolo-engine/src/automation.rs `FAILURES_TO_PAUSE`. */
private const val FAILURES_TO_PAUSE = 3

/** "Weekdays at 09:00" in the app's language, as on the desktop; a cron that isn't one of the usual ones as it is. */
fun Schedule.text(t: Localizer): String {
    fun clock(hour: Int, minute: Int): String {
        val pattern = android.text.format.DateFormat.getBestDateTimePattern(t.locale, "jmm")
        return java.time.format.DateTimeFormatter.ofPattern(pattern, t.locale).format(LocalTime.of(hour, minute))
    }
    return when (this) {
        is Schedule.Daily -> t("schedule.dailyAt", "time" to clock(hour, minute))
        is Schedule.Weekdays -> t("schedule.weekdaysAt", "time" to clock(hour, minute))
        is Schedule.Weekly -> t(
            "schedule.weeklyAt",
            // java.time counts Monday as 1 and Sunday as 7.
            "day" to java.time.DayOfWeek.of(if (day == 0) 7 else day).getDisplayName(TextStyle.FULL, t.locale),
            "time" to clock(hour, minute),
        )
        is Schedule.Hourly -> t("schedule.hourlyAt", "minute" to "%02d".format(minute))
        is Schedule.Custom -> cron
    }
}

/** What this run came to: its result, or why it didn't run. */
private fun AutomationRunOverview.label(t: Localizer) = when (status) {
    "ok", "attention", "failed", "waiting", "stopped" -> t("automation.result.$status")
    "skipped" -> t("automation.skip.${reason ?: "missed"}")
    "error" -> t("automation.runFailedUnknown")
    else -> t("automation.result.running")
}

private val AutomationRunOverview.color: Color
    @Composable get() = when (kind) {
        RunKind.OK -> palette.greenText
        RunKind.ATTENTION -> palette.wait
        RunKind.FAILED -> palette.bad
        RunKind.RUNNING -> palette.write
        RunKind.STOPPED, RunKind.SKIPPED -> palette.muted
    }

/** A run's icon, or a scheduled task's: paused, never ran ([kind] null), or what its latest run came to. */
@Composable
private fun runStyle(kind: RunKind?, label: String, paused: Boolean = false): StatusStyle {
    val p = palette
    val f = stateFill
    val (icon, fill, color) = when {
        paused -> Triple(R.drawable.ic_skip, f.gray, p.gray)
        kind == RunKind.OK -> Triple(R.drawable.ic_check_circle_fill, f.pass, p.greenText)
        kind == RunKind.ATTENTION -> Triple(null, f.wait, p.wait)
        kind == RunKind.FAILED -> Triple(R.drawable.ic_x_circle_fill, f.bad, p.bad)
        kind == RunKind.RUNNING -> Triple(null, f.write, p.write)
        kind == RunKind.STOPPED -> Triple(R.drawable.ic_skip, f.gray, p.gray)
        kind == RunKind.SKIPPED -> Triple(R.drawable.ic_skip, f.faint, p.gray)
        else -> Triple(R.drawable.ic_issue_draft, f.faint, p.gray)
    }
    return StatusStyle(icon, null, fill, color, label, active = kind == RunKind.RUNNING && !paused, exclaim = kind == RunKind.ATTENTION && !paused)
}

/** Its icon: paused, paused after failing, or what its latest run that ran came to. */
@Composable
private fun AutomationOverview.style(t: Localizer): StatusStyle {
    if (!enabled && autoPaused) return runStyle(RunKind.FAILED, t("automation.autoPaused", "count" to FAILURES_TO_PAUSE))
    if (!enabled) return runStyle(null, t("automation.paused"), paused = true)
    val latest = latestRun ?: return runStyle(null, t("automation.noRuns"))
    return runStyle(latest.kind, latest.label(t))
}

/** When it runs and when next, or why it doesn't: "Weekdays at 09:00 · Next: Thu, Dec 17 09:00". */
private fun AutomationOverview.whenText(t: Localizer): String {
    val next = when {
        !enabled && autoPaused -> t("automation.autoPaused", "count" to FAILURES_TO_PAUSE)
        !enabled -> t("automation.paused")
        else -> nextRunAt?.let { t("automation.next", "when" to Times.at(t, it)) } ?: t("automation.never")
    }
    return "${Schedule.parse(cron).text(t)} · $next"
}

/** Where its runs go: a task it continues, or a new task each time in a project. */
private fun AutomationOverview.place(t: Localizer) = when {
    task != null -> t("plan.continues", "id" to task!!)
    project != null -> t("automation.everyNewTask", "project" to project!!)
    else -> t("automation.noProject")
}

private enum class Show { All, Look, Paused }

/**
 * The scheduled tasks tab of the home screen ([HomeScreen]): each one's state only; tapping one opens its detail screen,
 * swipe left to pause or resume, swipe right to run now (each asks first). New ones and changes go through Duolo Bot (it proposes a plan
 * you approve), so there is no form here.
 */
@Composable
fun AutomationsScreen(open: (Long) -> Unit) {
    val model = LocalModel.current
    val t = model.t
    var show by rememberSaveable { mutableStateOf(Show.All) }
    val all = model.overview?.automations.orEmpty()
    val shown = when (show) {
        Show.All -> all
        Show.Look -> all.filter { it.needsLook }
        Show.Paused -> all.filter { !it.enabled }
    }
    // A tab of the home screen: titled as Settings is.
    Column(Modifier.fillMaxSize().background(palette.bg).statusBarsPadding()) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp, vertical = 2.dp), verticalAlignment = Alignment.CenterVertically) {
            Spacer(Modifier.size(12.dp))
            Label(
                t("automation.title"), Modifier.weight(1f).defaultMinSize(minHeight = 48.dp).wrapContentHeight().semantics { heading() },
                size = 17.sp, weight = FontWeight.SemiBold, maxLines = 1,
            )
        }
        if (all.isNotEmpty()) {
            Row(Modifier.padding(horizontal = 16.dp).padding(bottom = 8.dp).fillMaxWidth().clip(RoundedCornerShape(9.dp)).background(palette.raised).padding(3.dp)) {
                listOf(Show.All to "automation.all", Show.Look to "automation.filterLook", Show.Paused to "automation.paused").forEach { (value, key) ->
                    val on = value == show
                    Box(
                        Modifier.weight(1f).clip(RoundedCornerShape(7.dp)).then(if (on) Modifier.background(palette.button) else Modifier)
                            .clickable(role = Role.Tab) { show = value }.semantics { selected = on }.padding(vertical = 6.dp),
                        Alignment.Center,
                    ) {
                        Label(t(key), size = 13.sp, weight = FontWeight.Medium, color = if (on) palette.text else palette.muted, maxLines = 1)
                    }
                }
            }
        }
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(16.dp), Arrangement.spacedBy(12.dp)) {
            when {
                all.isEmpty() -> Label(t("automation.empty"), size = 15.sp)
                shown.isEmpty() -> Label(t("automation.noneShown"), size = 15.sp, color = palette.muted)
                else -> Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(palette.raised)) {
                    shown.forEachIndexed { i, a ->
                        key(a.id) {
                            if (i > 0) HorizontalDivider(Modifier.padding(start = 50.dp), color = palette.line)
                            AutomationSwipeRow(
                                name = a.name,
                                enabled = a.enabled,
                                toggle = { model.submit(Command.SetAutomationEnabled(a.id, !a.enabled)) },
                                runNow = { model.submit(Command.RunAutomation(a.id)) },
                            ) {
                                Row(
                                    Modifier.fillMaxWidth().background(palette.raised).clickable(role = Role.Button) { open(a.id) }
                                        .padding(horizontal = 14.dp, vertical = 12.dp),
                                    Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
                                ) {
                                    StatusBadge(a.style(t), 22.dp)
                                    Column(Modifier.weight(1f), Arrangement.spacedBy(3.dp)) {
                                        Label(a.name, size = 16.sp, weight = FontWeight.SemiBold, color = if (a.enabled) palette.text else palette.muted, maxLines = 1)
                                        Label(a.whenText(t), size = 13.sp, color = if (!a.enabled && a.autoPaused) palette.bad else palette.muted, maxLines = 2)
                                        if (a.runs.isNotEmpty()) RunDots(a.runs.take(5), Modifier.padding(top = 2.dp))
                                    }
                                    Icon(R.drawable.ic_chevron_right, size = 13.dp, tint = palette.dim)
                                }
                            }
                        }
                    }
                }
            }
            Label(t("mobile.automation.askBot"), size = 14.sp, color = palette.muted)
        }
    }
}

/**
 * Swipe left on an automation row to pause or resume it, swipe right to run it now. Either asks before acting, as iOS
 * reveals a button to tap instead of acting on the swipe, so a stray swipe while scrolling never starts a run.
 */
@Composable
private fun AutomationSwipeRow(name: String, enabled: Boolean, toggle: () -> Unit, runNow: () -> Unit, content: @Composable () -> Unit) {
    val t = LocalModel.current.t
    val state = rememberSwipeToDismissBoxState()
    val scope = rememberCoroutineScope()
    var asking by remember { mutableStateOf<SwipeToDismissBoxValue?>(null) }
    SwipeToDismissBox(
        state,
        backgroundContent = {
            when (state.dismissDirection) {
                SwipeToDismissBoxValue.EndToStart -> Box(
                    Modifier.fillMaxSize().background(if (enabled) palette.wait else palette.green).padding(horizontal = 20.dp),
                    Alignment.CenterEnd,
                ) { Label(t(if (enabled) "automation.pause" else "automation.resume"), weight = FontWeight.Medium, color = palette.onGreen) }
                SwipeToDismissBoxValue.StartToEnd -> Box(
                    Modifier.fillMaxSize().background(palette.write).padding(horizontal = 20.dp),
                    Alignment.CenterStart,
                ) { Label(t("automation.runNow"), weight = FontWeight.Medium, color = palette.onGreen) }
                SwipeToDismissBoxValue.Settled -> Box(Modifier.fillMaxSize())
            }
        },
        onDismiss = { value ->
            if (value != SwipeToDismissBoxValue.Settled) asking = value
            scope.launch { state.reset() }
        },
    ) {
        content()
    }
    asking?.let { value ->
        val action = if (value == SwipeToDismissBoxValue.StartToEnd) "automation.runNow" else if (enabled) "automation.pause" else "automation.resume"
        AlertDialog(
            onDismissRequest = { asking = null },
            title = { Label(name, size = 18.sp, weight = FontWeight.SemiBold) },
            confirmButton = {
                TextButton({
                    asking = null
                    if (value == SwipeToDismissBoxValue.StartToEnd) runNow() else toggle()
                }) { Label(t(action), weight = FontWeight.Medium) }
            },
            dismissButton = { TextButton({ asking = null }) { Label(t("common.cancel"), weight = FontWeight.Medium) } },
        )
    }
}

/** Route entry for one scheduled task: closes if deleted on the computer while open. */
@Composable
fun AutomationDetailScreen(id: Long, back: () -> Unit, open: (Long) -> Unit) {
    val model = LocalModel.current
    val automation = model.overview?.automations?.firstOrNull { it.id == id }
    LaunchedEffect(model.overview != null && automation == null) {
        if (model.overview != null && automation == null) back()
    }
    if (automation != null) {
        AutomationDetail(automation, back = back, open = open)
    } else {
        Box(Modifier.fillMaxSize().background(palette.bg))
    }
}

/** The last few runs as dots, oldest on the left: what each came to, a ring for a skipped one. */
@Composable
private fun RunDots(runs: List<AutomationRunOverview>, modifier: Modifier = Modifier) {
    Row(modifier, Arrangement.spacedBy(4.dp)) {
        runs.reversed().forEach { run ->
            val dot = Modifier.size(7.dp).clip(CircleShape)
            Box(if (run.kind == RunKind.SKIPPED) dot.border(1.5.dp, stateFill.faint, CircleShape) else dot.background(run.color))
        }
    }
}

/** One scheduled task: where and when it runs, run now, pause, and its runs by day; a run opens in a sheet. */
@Composable
private fun AutomationDetail(a: AutomationOverview, back: () -> Unit, open: (Long) -> Unit) {
    val model = LocalModel.current
    val t = model.t
    var picked by remember { mutableStateOf<AutomationRunOverview?>(null) }
    Column(Modifier.fillMaxSize().background(palette.bg).statusBarsPadding().navigationBarsPadding()) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp, vertical = 2.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(R.drawable.ic_chevron_left, t("mobile.back"), onClick = back)
        }
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp).padding(bottom = 24.dp), Arrangement.spacedBy(18.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Column(Modifier.weight(1f), Arrangement.spacedBy(4.dp)) {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                        StatusBadge(a.style(t), 20.dp)
                        Label(a.name, Modifier.semantics { heading() }, size = 24.sp, weight = FontWeight.Bold, maxLines = 2)
                    }
                    Label(a.whenText(t), size = 14.sp, color = if (!a.enabled && a.autoPaused) palette.bad else palette.text)
                    Label(a.place(t), size = 13.sp, color = palette.muted)
                }
                Switch(
                    a.enabled, { model.submit(Command.SetAutomationEnabled(a.id, it)) },
                    Modifier.semantics { contentDescription = t(if (a.enabled) "automation.pause" else "automation.resume") },
                    colors = SwitchDefaults.colors(checkedTrackColor = palette.green, checkedThumbColor = Color.White),
                )
            }
            BigButton(t("automation.runNow"), small = true) { model.submit(Command.RunAutomation(a.id)) }
            History(a) { picked = it }
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Label(t("automation.prompt"), size = 13.sp, weight = FontWeight.Medium, color = palette.dim)
                SelectionContainer {
                    Label(a.prompt, Modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(palette.raised).padding(14.dp), size = 15.sp)
                }
            }
            Label(t("mobile.automation.askBot"), size = 14.sp, color = palette.muted)
        }
    }
    picked?.let { pick ->
        // As the computer has it now, so a run that finishes while open shows its result.
        val run = a.runs.firstOrNull { it.at == pick.at } ?: pick
        RunSheet(run, a.name, close = { picked = null }) { task ->
            picked = null
            open(task)
        }
    }
}

@Composable
private fun History(a: AutomationOverview, pick: (AutomationRunOverview) -> Unit) {
    val model = LocalModel.current
    val t = model.t
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Label(t("automation.history"), Modifier.semantics { heading() }, size = 20.sp, weight = FontWeight.Bold)
        if (a.runs.isEmpty()) {
            Label(t("automation.noRuns"), size = 15.sp, color = palette.muted)
        } else {
            val stats = listOf(
                RunKind.OK to "automation.count.ok", RunKind.ATTENTION to "automation.count.attention", RunKind.FAILED to "automation.count.failed",
                RunKind.RUNNING to "automation.count.running", RunKind.STOPPED to "automation.count.stopped",
                RunKind.SKIPPED to "automation.count.skipped",
            ).mapNotNull { (kind, key) -> a.runs.count { it.kind == kind }.takeIf { it > 0 }?.let { t(key, "count" to it) } }
            Label(t("automation.runStats", "count" to a.runs.size, "stats" to stats.joinToString(" · ")), size = 13.sp, color = palette.muted)
        }
        RunHistory.byDay(a.runs).forEach { day ->
            Column(Modifier.padding(top = 6.dp), Arrangement.spacedBy(6.dp)) {
                Label(dayLabel(t, day.day), Modifier.padding(start = 4.dp), size = 13.sp, weight = FontWeight.Medium, color = palette.dim)
                Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(palette.raised)) {
                    day.runs.forEachIndexed { i, run ->
                        if (i > 0) HorizontalDivider(Modifier.padding(start = 14.dp), color = palette.line)
                        RunRow(run) { pick(run) }
                    }
                }
            }
        }
    }
}

private fun dayLabel(t: Localizer, day: LocalDate): String {
    val today = LocalDate.now()
    return when (day) {
        today -> t("automation.today")
        today.minusDays(1) -> t("automation.yesterday")
        else -> {
            val pattern = android.text.format.DateFormat.getBestDateTimePattern(t.locale, "MMMdEEE")
            java.time.format.DateTimeFormatter.ofPattern(pattern, t.locale).format(day)
        }
    }
}

@Composable
private fun RunRow(run: AutomationRunOverview, pick: () -> Unit) {
    val model = LocalModel.current
    val t = model.t
    val task = run.task?.let { id -> model.overview?.tasks?.firstOrNull { it.id == id } }
    val skipped = run.kind == RunKind.SKIPPED
    val line = when {
        skipped -> run.label(t)
        run.summary.isNotEmpty() -> run.summary
        else -> task?.title.orEmpty()
    }
    // Nothing to read isn't disabled (greyed out, it would look stale): a tap just does nothing.
    val opens = !skipped && (task != null || run.summary.isNotEmpty())
    Row(
        Modifier.fillMaxWidth().clickable(opens, role = Role.Button, onClick = pick).padding(horizontal = 14.dp, vertical = 11.dp),
        Arrangement.spacedBy(10.dp),
    ) {
        Column(Modifier.weight(1f), Arrangement.spacedBy(4.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                Label(time(t, run.at), size = 14.sp, color = palette.muted)
                if (!skipped) {
                    val color = run.color
                    Label(
                        run.label(t), Modifier.clip(CircleShape).background(color.copy(alpha = 0.12f)).padding(horizontal = 7.dp, vertical = 1.dp),
                        size = 12.sp, weight = FontWeight.Medium, color = color, maxLines = 1,
                    )
                }
            }
            if (line.isNotEmpty()) Label(line, size = 15.sp, color = if (skipped) palette.muted else palette.text, maxLines = 2)
        }
        if (opens) Icon(R.drawable.ic_chevron_right, Modifier.padding(top = 3.dp), size = 13.dp, tint = palette.dim)
    }
}

/** The time of day alone: the day is the group's. */
private fun time(t: Localizer, ms: Long): String {
    val pattern = android.text.format.DateFormat.getBestDateTimePattern(t.locale, "jmm")
    return java.text.SimpleDateFormat(pattern, t.locale).format(java.util.Date(ms))
}

/** One run read in full: what it came to, its whole summary, and its task to open. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun RunSheet(run: AutomationRunOverview, name: String, close: () -> Unit, open: (Long) -> Unit) {
    val model = LocalModel.current
    val t = model.t
    val task = run.task?.let { id -> model.overview?.tasks?.firstOrNull { it.id == id } }
    DuoloSheet(close) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(16.dp), Arrangement.spacedBy(16.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                StatusBadge(runStyle(run.kind, run.label(t)), 20.dp)
                Label(run.label(t), size = 17.sp, weight = FontWeight.SemiBold, color = run.color)
            }
            Label("$name · ${Times.at(t, run.at)}", size = 14.sp, color = palette.muted)
            if (run.summary.isNotEmpty()) SelectionContainer { Label(run.summary, size = 16.sp) }
            if (task != null) BigButton(t("automation.openTask", "task" to task.title)) { open(task.id) }
        }
    }
}
