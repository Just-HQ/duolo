import CoreGraphics
import Foundation

/// An agent's icon from the computer, for an agent added in its Settings (the apps have only the built-in agents'
/// icons): plain shapes in a `width` × `height` box, drawn in the agent's color. `icon` is the hash `AgentOption.icon`
/// gives (`DesktopMessage.agentIcon`).
public struct AgentIcon: Codable, Hashable, Sendable {
    public var kind: String
    public var icon: String
    public var width: Double
    public var height: Double
    public var paths: [IconPath]

    public init(kind: String, icon: String, width: Double, height: Double, paths: [IconPath]) {
        self.kind = kind
        self.icon = icon
        self.width = width
        self.height = height
        self.paths = paths
    }
}

/// One shape of an `AgentIcon`: SVG path data, stroked `stroke` wide with `cap` ends, else filled.
public struct IconPath: Codable, Hashable, Sendable {
    public var d: String
    public var stroke: Double?
    public var cap: String?
    public var evenOdd: Bool = false

    public init(d: String, stroke: Double? = nil, cap: String? = nil, evenOdd: Bool = false) {
        self.d = d
        self.stroke = stroke
        self.cap = cap
        self.evenOdd = evenOdd
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        d = try c.decode(String.self, forKey: .d)
        stroke = try c.decodeIfPresent(Double.self, forKey: .stroke)
        cap = try c.decodeIfPresent(String.self, forKey: .cap)
        evenOdd = try c.value(.evenOdd, or: false)
    }
}

/// An `AgentIcon` ready to draw: each shape's outline as a `CGPath`.
public struct IconDrawing: @unchecked Sendable {
    public struct Shape {
        public let path: CGPath
        public let stroke: Double?
        public let cap: CGLineCap
        public let evenOdd: Bool
    }

    public let width: Double
    public let height: Double
    public let shapes: [Shape]

    /// None when a shape's path data can't be read: the agent's initial is shown instead.
    public init?(_ icon: AgentIcon) {
        guard icon.width > 0, icon.height > 0 else { return nil }
        var shapes: [Shape] = []
        for p in icon.paths {
            guard let path = PathData.path(p.d) else { return nil }
            let cap: CGLineCap = p.cap == "round" ? .round : p.cap == "square" ? .square : .butt
            shapes.append(Shape(path: path, stroke: p.stroke, cap: cap, evenOdd: p.evenOdd))
        }
        width = icon.width
        height = icon.height
        self.shapes = shapes
    }

    /// Fits the drawing into `size`, centered.
    public func transform(into size: CGSize) -> (CGAffineTransform, scale: Double) {
        let scale = min(size.width / width, size.height / height)
        let dx = (size.width - width * scale) / 2, dy = (size.height - height * scale) / 2
        return (CGAffineTransform(translationX: dx, y: dy).scaledBy(x: scale, y: scale), scale)
    }
}

/// SVG path data (`M`, `L`, `H`, `V`, `C`, `S`, `Q`, `T`, `A`, `Z`, absolute and relative) as a `CGPath`; arcs become
/// cubic curves. The same data Android reads with `PathParser`.
public enum PathData {
    public static func path(_ d: String) -> CGPath? {
        var reader = Reader(Array(d.utf8))
        let path = CGMutablePath()
        var current = CGPoint.zero, start = CGPoint.zero
        // The last curve's second control point, for `S` and `T` to reflect.
        var lastCubic: CGPoint?, lastQuad: CGPoint?
        var command: UInt8 = 0
        while true {
            reader.skipSeparators()
            guard !reader.atEnd else { break }
            if let letter = reader.command() {
                command = letter
            } else if command == 0 || command == UInt8(ascii: "Z") || command == UInt8(ascii: "z") {
                return nil
            }
            let relative = command >= UInt8(ascii: "a")
            let base = relative ? current : .zero
            func point() -> CGPoint? {
                guard let x = reader.number(), let y = reader.number() else { return nil }
                return CGPoint(x: base.x + x, y: base.y + y)
            }
            var cubic: CGPoint?, quad: CGPoint?
            switch command | 0x20 {
            case UInt8(ascii: "m"):
                guard let p = point() else { return nil }
                path.move(to: p)
                current = p
                start = p
                // Pairs after the first are lines.
                command = relative ? UInt8(ascii: "l") : UInt8(ascii: "L")
            case UInt8(ascii: "l"):
                guard let p = point() else { return nil }
                path.addLine(to: p)
                current = p
            case UInt8(ascii: "h"):
                guard let x = reader.number() else { return nil }
                current = CGPoint(x: (relative ? current.x : 0) + x, y: current.y)
                path.addLine(to: current)
            case UInt8(ascii: "v"):
                guard let y = reader.number() else { return nil }
                current = CGPoint(x: current.x, y: (relative ? current.y : 0) + y)
                path.addLine(to: current)
            case UInt8(ascii: "c"):
                guard let c1 = point(), let c2 = point(), let p = point() else { return nil }
                path.addCurve(to: p, control1: c1, control2: c2)
                (current, cubic) = (p, c2)
            case UInt8(ascii: "s"):
                let c1 = lastCubic.map { CGPoint(x: 2 * current.x - $0.x, y: 2 * current.y - $0.y) } ?? current
                guard let c2 = point(), let p = point() else { return nil }
                path.addCurve(to: p, control1: c1, control2: c2)
                (current, cubic) = (p, c2)
            case UInt8(ascii: "q"):
                guard let c = point(), let p = point() else { return nil }
                path.addQuadCurve(to: p, control: c)
                (current, quad) = (p, c)
            case UInt8(ascii: "t"):
                let c = lastQuad.map { CGPoint(x: 2 * current.x - $0.x, y: 2 * current.y - $0.y) } ?? current
                guard let p = point() else { return nil }
                path.addQuadCurve(to: p, control: c)
                (current, quad) = (p, c)
            case UInt8(ascii: "a"):
                guard let rx = reader.number(), let ry = reader.number(), let turn = reader.number(),
                    let large = reader.flag(), let sweep = reader.flag(), let p = point()
                else { return nil }
                arc(path, from: current, to: p, rx: rx, ry: ry, degrees: turn, large: large, sweep: sweep)
                current = p
            case UInt8(ascii: "z"):
                path.closeSubpath()
                current = start
            default:
                return nil
            }
            (lastCubic, lastQuad) = (cubic, quad)
        }
        return path
    }

    /// An SVG arc as cubic curves (SVG 1.1, appendix F.6), at most a quarter turn each.
    static func arc(_ path: CGMutablePath, from p1: CGPoint, to p2: CGPoint, rx: Double, ry: Double, degrees: Double, large: Bool, sweep: Bool) {
        var rx = abs(rx), ry = abs(ry)
        guard rx > 0, ry > 0, p1 != p2 else {
            if p1 != p2 { path.addLine(to: p2) }
            return
        }
        let phi = degrees * .pi / 180, cosPhi = cos(phi), sinPhi = sin(phi)
        let dx = (p1.x - p2.x) / 2, dy = (p1.y - p2.y) / 2
        let x1 = cosPhi * dx + sinPhi * dy, y1 = -sinPhi * dx + cosPhi * dy
        let lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry)
        if lambda > 1 { rx *= lambda.squareRoot(); ry *= lambda.squareRoot() }
        let num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1
        let den = rx * rx * y1 * y1 + ry * ry * x1 * x1
        var coef = (max(0, num) / den).squareRoot()
        if large == sweep { coef = -coef }
        let cx1 = coef * rx * y1 / ry, cy1 = -coef * ry * x1 / rx
        let cx = cosPhi * cx1 - sinPhi * cy1 + (p1.x + p2.x) / 2
        let cy = sinPhi * cx1 + cosPhi * cy1 + (p1.y + p2.y) / 2
        func angle(_ ux: Double, _ uy: Double, _ vx: Double, _ vy: Double) -> Double {
            let a = atan2(ux * vy - uy * vx, ux * vx + uy * vy)
            return a
        }
        let theta = angle(1, 0, (x1 - cx1) / rx, (y1 - cy1) / ry)
        var delta = angle((x1 - cx1) / rx, (y1 - cy1) / ry, (-x1 - cx1) / rx, (-y1 - cy1) / ry)
        if !sweep && delta > 0 { delta -= 2 * .pi }
        if sweep && delta < 0 { delta += 2 * .pi }
        // Numbers too large to work with (an overflow makes NaN): a straight line, never a crash.
        guard delta.isFinite, cx.isFinite, cy.isFinite, rx.isFinite, ry.isFinite, cosPhi.isFinite, sinPhi.isFinite else {
            path.addLine(to: p2)
            return
        }
        let segments = max(1, Int((abs(delta) / (.pi / 2)).rounded(.up)))
        let step = delta / Double(segments)
        let k = 4 / 3 * tan(step / 4)
        func on(_ t: Double) -> (CGPoint, CGPoint) {
            // The point at angle `t` and its derivative, on the rotated ellipse.
            let (c, s) = (cos(t), sin(t))
            let point = CGPoint(x: cx + rx * c * cosPhi - ry * s * sinPhi, y: cy + rx * c * sinPhi + ry * s * cosPhi)
            let tangent = CGPoint(x: -rx * s * cosPhi - ry * c * sinPhi, y: -rx * s * sinPhi + ry * c * cosPhi)
            return (point, tangent)
        }
        var t = theta
        for i in 0..<segments {
            let (a, da) = on(t)
            let next = t + step
            let (b, db) = on(next)
            let end = i == segments - 1 ? p2 : b
            path.addCurve(
                to: end, control1: CGPoint(x: a.x + k * da.x, y: a.y + k * da.y), control2: CGPoint(x: b.x - k * db.x, y: b.y - k * db.y))
            t = next
        }
    }

    private struct Reader {
        let bytes: [UInt8]
        var i = 0

        init(_ bytes: [UInt8]) { self.bytes = bytes }

        var atEnd: Bool { i >= bytes.count }

        mutating func skipSeparators() {
            while i < bytes.count, [UInt8(ascii: " "), UInt8(ascii: ","), 9, 10, 13].contains(bytes[i]) { i += 1 }
        }

        mutating func command() -> UInt8? {
            guard i < bytes.count, "MmLlHhVvCcSsQqTtAaZz".utf8.contains(bytes[i]) else { return nil }
            defer { i += 1 }
            return bytes[i]
        }

        /// An arc's flag: one `0` or `1`, which may be written right against what follows.
        mutating func flag() -> Bool? {
            skipSeparators()
            guard i < bytes.count, bytes[i] == UInt8(ascii: "0") || bytes[i] == UInt8(ascii: "1") else { return nil }
            defer { i += 1 }
            return bytes[i] == UInt8(ascii: "1")
        }

        mutating func number() -> Double? {
            skipSeparators()
            let begin = i
            if i < bytes.count, bytes[i] == UInt8(ascii: "-") || bytes[i] == UInt8(ascii: "+") { i += 1 }
            var digits = false, dot = false
            while i < bytes.count {
                let b = bytes[i]
                if b >= UInt8(ascii: "0") && b <= UInt8(ascii: "9") {
                    digits = true
                } else if b == UInt8(ascii: ".") && !dot {
                    dot = true
                } else {
                    break
                }
                i += 1
            }
            if digits, i < bytes.count, bytes[i] == UInt8(ascii: "e") || bytes[i] == UInt8(ascii: "E") {
                var j = i + 1
                if j < bytes.count, bytes[j] == UInt8(ascii: "-") || bytes[j] == UInt8(ascii: "+") { j += 1 }
                if j < bytes.count, bytes[j] >= UInt8(ascii: "0") && bytes[j] <= UInt8(ascii: "9") {
                    i = j
                    while i < bytes.count, bytes[i] >= UInt8(ascii: "0") && bytes[i] <= UInt8(ascii: "9") { i += 1 }
                }
            }
            guard digits else {
                i = begin
                return nil
            }
            // One too large for a Double (1e999) reads as none, and the icon isn't drawn.
            return Double(String(decoding: bytes[begin..<i], as: UTF8.self)).flatMap { $0.isFinite ? $0 : nil }
        }
    }
}
