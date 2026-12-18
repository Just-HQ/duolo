package io.duolo.app

import android.content.Context
import android.icu.text.CompactDecimalFormat
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import kotlinx.coroutines.launch
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.duolo.app.core.SyncEngine
import io.duolo.app.core.TokenReport
import kotlin.math.ceil
import kotlin.math.roundToInt

/** The periods to pick from, in days (1: the last 24 hours, by the hour); the same as the desktop's. */
private val PERIODS = listOf(1, 7, 30, 90)

/**
 * The token usage tab of the home screen (docs/design/mobile-tabbar/Tokens.html): how many tokens the computer's agents
 * used in a period, the same numbers as the desktop's token page. Shown while the computer's token usage plugin is on
 * ([AppModel.tokenUsageOn]).
 */
@Composable
fun TokensScreen() {
    val model = LocalModel.current
    val t = model.t
    val context = LocalContext.current
    val prefs = remember { context.getSharedPreferences("settings", Context.MODE_PRIVATE) }
    // Kept across launches, as on iOS.
    val initialDays = remember { prefs.getInt("tokenPeriod", 7).takeIf { it in PERIODS } ?: 7 }
    val pager = rememberPagerState(initialPage = PERIODS.indexOf(initialDays).coerceAtLeast(0)) { PERIODS.size }
    val scope = rememberCoroutineScope()
    // Show the target period on the segmented control immediately, but persist and fetch only once paging settles
    // so jumping across non-adjacent periods does not request intermediate reports.
    val shownDays = PERIODS[pager.targetPage]
    val settledDays = PERIODS[pager.settledPage]
    LaunchedEffect(settledDays) { prefs.edit().putInt("tokenPeriod", settledDays).apply() }
    val online = model.link == SyncEngine.Link.Connected(true)
    // Asked again once the computer is there: shown before it was, the question didn't go.
    LaunchedEffect(settledDays, online, model.tokenUsageOn) {
        if (online) model.loadTokenUsage(settledDays)
    }
    // A tab of the home screen: titled as Settings is.
    Column(Modifier.fillMaxSize().background(palette.bg).statusBarsPadding()) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp, vertical = 2.dp), verticalAlignment = Alignment.CenterVertically) {
            Spacer(Modifier.size(12.dp))
            Label(
                t("tokens.title"), Modifier.weight(1f).defaultMinSize(minHeight = 48.dp).wrapContentHeight().semantics { heading() },
                size = 17.sp, weight = FontWeight.SemiBold, maxLines = 1,
            )
        }
        Periods(shownDays) { picked ->
            val target = PERIODS.indexOf(picked)
            if (target >= 0) scope.launch { pager.animateScrollToPage(target) }
        }
        HorizontalPager(pager, Modifier.weight(1f).fillMaxWidth()) { page ->
            val period = PERIODS[page]
            PullToRefreshBox(period in model.tokenLoading && model.tokenReports[period] != null, { model.loadTokenUsage(period) }, Modifier.fillMaxSize()) {
                Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(16.dp), Arrangement.spacedBy(18.dp)) {
                    val report = model.tokenReports[period]
                    when {
                        // Asked once it is back.
                        report == null && !online -> Problem(t.error("offlineToView"))
                        report == null && period in model.tokenFailed -> Problem(t.error(model.tokenFailed.getValue(period))) { model.loadTokenUsage(period) }
                        report == null -> Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                            CircularProgressIndicator(Modifier.size(18.dp), color = palette.green, strokeWidth = 2.dp)
                            Label(t("tokens.reading"), size = 14.sp, color = palette.muted)
                        }
                        report.total.total == 0L -> Label(t("tokens.empty"), size = 15.sp, color = palette.muted)
                        else -> {
                            Summary(report)
                            HorizontalDivider(thickness = 0.5.dp, color = palette.line)
                            Chart(report)
                            HorizontalDivider(thickness = 0.5.dp, color = palette.line)
                            Models(report)
                            Label(t("tokens.note"), size = 12.sp, color = palette.dim)
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun Periods(days: Int, pick: (Int) -> Unit) {
    val t = LocalModel.current.t
    Row(Modifier.padding(horizontal = 16.dp).padding(bottom = 8.dp).fillMaxWidth().clip(RoundedCornerShape(9.dp)).background(palette.raised).padding(3.dp)) {
        PERIODS.forEach { period ->
            val on = period == days
            Box(
                Modifier.weight(1f).clip(RoundedCornerShape(7.dp)).then(if (on) Modifier.background(palette.button) else Modifier)
                    .clickable(role = Role.Tab) { pick(period) }.semantics { selected = on }.padding(vertical = 6.dp),
                Alignment.Center,
            ) {
                Label(
                    if (period == 1) t("tokens.period.day") else t("tokens.period.days", "n" to period),
                    size = 13.sp, weight = FontWeight.Medium, color = if (on) palette.text else palette.muted, maxLines = 1,
                )
            }
        }
    }
}

@Composable
private fun Summary(report: TokenReport) {
    val t = LocalModel.current.t
    val kinds = listOf(
        Triple(t("tokens.kind.input"), report.total.input, palette.text),
        Triple(t("tokens.kind.cacheRead"), report.total.cacheRead, palette.green.copy(alpha = 0.45f)),
        Triple(t("tokens.kind.cacheWrite"), report.total.cacheWrite, palette.green),
        Triple(t("tokens.kind.output"), report.total.output, palette.wait),
    )
    Column(Modifier.semantics(mergeDescendants = true) {}, verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Column {
            Label(t("tokens.processed"), size = 13.sp, color = palette.muted)
            Row(verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Label(compact(report.total.total), size = 34.sp, weight = FontWeight.Bold, maxLines = 1)
                Label(t("tokens.sessions", "count" to report.sessions), Modifier.padding(bottom = 8.dp), size = 14.sp, color = palette.muted)
            }
        }
        Row(Modifier.fillMaxWidth().height(8.dp).clip(CircleShape), horizontalArrangement = Arrangement.spacedBy(2.dp)) {
            kinds.filter { it.second > 0 }.forEach { (_, n, color) -> Box(Modifier.weight(n.toFloat()).fillMaxHeight().background(color)) }
        }
        kinds.chunked(2).forEach { pair ->
            Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                pair.forEach { (name, n, color) ->
                    Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                        Box(Modifier.size(8.dp).clip(RoundedCornerShape(2.dp)).background(color))
                        Label(name, Modifier.weight(1f), size = 13.sp, color = palette.muted, maxLines = 1)
                        Label(compact(n), size = 13.sp, weight = FontWeight.SemiBold, maxLines = 1)
                    }
                }
            }
        }
    }
}

@Composable
private fun Chart(report: TokenReport) {
    val t = LocalModel.current.t
    val peak = (report.buckets.maxOfOrNull { it.agents.sum() } ?: 1L).coerceAtLeast(1L)
    // About seven labels, the last (now) always.
    val every = ceil(report.buckets.size / 7.0).toInt().coerceAtLeast(1)
    val thin = report.buckets.size > 31
    val title = if (report.hourly) t("tokens.byHour") else t("tokens.byDay")
    Column(Modifier.clearAndSetSemantics { contentDescription = title }, verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
            Label(title, Modifier.weight(1f), size = 13.sp, color = palette.muted)
            report.agents.forEachIndexed { i, agent ->
                Row(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.size(8.dp).clip(CircleShape).background(agentColor(report, i)))
                    Label(agent.name, size = 13.sp, color = palette.muted, maxLines = 1)
                }
            }
        }
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(if (thin) 1.dp else 3.dp), verticalAlignment = Alignment.Bottom) {
            report.buckets.forEachIndexed { b, bucket ->
                val last = b == report.buckets.lastIndex
                Column(Modifier.weight(1f), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Box(Modifier.height(120.dp).fillMaxWidth(), Alignment.BottomCenter) {
                        Column(Modifier.widthIn(max = 22.dp).fillMaxWidth().clip(RoundedCornerShape(if (thin) 1.dp else 4.dp))) {
                            bucket.agents.withIndex().reversed().filter { it.value > 0 }.forEach { (i, n) ->
                                Box(Modifier.fillMaxWidth().height(120.dp * (n.toFloat() / peak)).background(agentColor(report, i)))
                            }
                        }
                    }
                    Label(
                        if ((report.buckets.lastIndex - b) % every == 0) label(bucket.start, report.hourly) else " ",
                        // As wide as it is, past its bar's (90 bars a few dp each): its neighbours have none.
                        Modifier.wrapContentWidth(unbounded = true),
                        size = 10.sp, weight = if (last) FontWeight.SemiBold else FontWeight.Normal,
                        color = if (last) palette.text else palette.muted, maxLines = 1, align = TextAlign.Center,
                        style = androidx.compose.ui.text.TextStyle(fontFeatureSettings = "tnum"),
                    )
                }
            }
        }
    }
}

@Composable
private fun Models(report: TokenReport) {
    val t = LocalModel.current.t
    val total = report.total.total.coerceAtLeast(1L).toDouble()
    Column {
        Label(t("tokens.byModel"), Modifier.padding(bottom = 4.dp), size = 13.sp, color = palette.muted)
        report.models.forEachIndexed { m, row ->
            Row(
                Modifier.fillMaxWidth().padding(vertical = 9.dp).semantics(mergeDescendants = true) {},
                horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(Modifier.size(8.dp).clip(CircleShape).background(agentColor(report, report.agents.indexOfFirst { it.agent == row.agent }.coerceAtLeast(0))))
                Label(row.model, Modifier.weight(1f), size = 14.sp, maxLines = 1)
                Label("${(row.tokens.total / total * 100).roundToInt()}%", size = 14.sp, color = palette.muted)
                Label(compact(row.tokens.total), Modifier.widthIn(min = 64.dp), size = 14.sp, weight = FontWeight.SemiBold, align = TextAlign.End, maxLines = 1)
            }
            if (m < report.models.lastIndex) HorizontalDivider(thickness = 0.5.dp, color = palette.line)
        }
    }
}

/** Agent [i]'s color: its plugin's, else one of the status colors in turn (as on the desktop). */
@Composable
private fun agentColor(report: TokenReport, i: Int): Color {
    report.agents.getOrNull(i)?.color?.let(::hexColor)?.let { return it }
    val series = listOf(palette.write, palette.review, palette.green, palette.wait, palette.bad, palette.gray)
    return series[i % series.size]
}

/** 1.82 亿, 182M: three significant digits at most, in the app's language. */
@Composable
private fun compact(n: Long): String {
    val format = CompactDecimalFormat.getInstance(LocalModel.current.t.locale, CompactDecimalFormat.CompactStyle.SHORT)
    format.maximumSignificantDigits = 3
    return format.format(n)
}

@Composable
private fun label(start: Long, hourly: Boolean): String {
    val locale = LocalModel.current.t.locale
    val pattern = android.text.format.DateFormat.getBestDateTimePattern(locale, if (hourly) "H" else "Md")
    return java.text.SimpleDateFormat(pattern, locale).format(java.util.Date(start * 1000))
}
