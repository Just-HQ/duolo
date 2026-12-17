package io.duolo.app

import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.vector.PathParser
import io.duolo.app.core.AgentIcon

/** An [AgentIcon] ready to draw: each shape's outline as a [Path], read as iOS reads it (`PathData` in DuoloKit). */
class IconDrawing(val width: Float, val height: Float, val shapes: List<Shape>) {
    class Shape(val path: Path, val stroke: Float?, val cap: StrokeCap)

    companion object {
        /** Null when a shape's path data can't be read: the agent's initial is shown instead. */
        fun of(icon: AgentIcon): IconDrawing? = runCatching {
            if (icon.width <= 0 || icon.height <= 0) return null
            val shapes = icon.paths.map { p ->
                val path = PathParser().parsePathString(p.d).toPath()
                if (p.evenOdd) path.fillType = PathFillType.EvenOdd
                val cap = when (p.cap) {
                    "round" -> StrokeCap.Round
                    "square" -> StrokeCap.Square
                    else -> StrokeCap.Butt
                }
                Shape(path, p.stroke?.toFloat(), cap)
            }
            IconDrawing(icon.width.toFloat(), icon.height.toFloat(), shapes)
        }.getOrNull()
    }
}
