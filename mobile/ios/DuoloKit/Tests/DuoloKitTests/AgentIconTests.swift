import CoreGraphics
import Testing

@testable import DuoloKit

@Suite struct AgentIconTests {
    func box(_ d: String) -> CGRect? {
        PathData.path(d).map { $0.boundingBoxOfPath.standardized }
    }

    func near(_ a: CGRect?, _ b: CGRect) -> Bool {
        guard let a else { return false }
        return [a.minX - b.minX, a.minY - b.minY, a.width - b.width, a.height - b.height].allSatisfy { abs($0) < 0.01 }
    }

    @Test func pathDataIsReadAsAndroidReadsIt() {
        #expect(near(box("M0 0h4v4z"), CGRect(x: 0, y: 0, width: 4, height: 4)))
        // After a move, more pairs are lines; relative ones from where the last ended.
        #expect(near(box("m1 1 2 0 0 2"), CGRect(x: 1, y: 1, width: 2, height: 2)))
        #expect(near(box("M0 0L1-1e1"), CGRect(x: 0, y: -10, width: 1, height: 10)))
        // A circle as the computer writes one: two half arcs.
        #expect(near(box("M15 12A3 3 0 1 0 9 12A3 3 0 1 0 15 12Z"), CGRect(x: 9, y: 9, width: 6, height: 6)))
        // Flags written against what follows.
        #expect(near(box("M0 0a2 2 0 012 2"), CGRect(x: 0, y: 0, width: 2, height: 2)))
        #expect(box("M0 0C0 4 4 4 4 0S8-4 8 0") != nil && box("M0 0Q2 4 4 0T8 0") != nil)
    }

    @Test func pathDataThatCantBeReadDrawsNothing() {
        #expect(box("0 0 4 4") == nil)
        #expect(box("M0 0L4") == nil)
        #expect(box("M0 0 X 4 4") == nil)
        #expect(box("M0 0L1e999 1") == nil, "too large for a number")
        // Numbers that overflow in the arc's working out: drawn some way, never a crash.
        _ = PathData.path("M0 0A1 1 1e308 0 0 1 1")
        _ = PathData.path("M0 0A1e200 1e200 0 0 0 1e300 1")
        _ = PathData.path("M0 0A1e308 1e308 0 1 1 -1e308 1e308")
        let icon = AgentIcon(kind: "toy", icon: "h", width: 16, height: 16, paths: [IconPath(d: "M0 0h4"), IconPath(d: "L")])
        #expect(IconDrawing(icon) == nil)
    }

    @Test func aDrawingFitsTheSpaceCentered() {
        let icon = AgentIcon(kind: "toy", icon: "h", width: 20, height: 10, paths: [IconPath(d: "M0 0h20v10H0z", stroke: 2, cap: "round")])
        let drawing = IconDrawing(icon)!
        #expect(drawing.shapes[0].cap == .round && drawing.shapes[0].stroke == 2)
        let (transform, scale) = drawing.transform(into: CGSize(width: 14, height: 14))
        #expect(scale == 0.7)
        #expect(CGPoint(x: 0, y: 0).applying(transform) == CGPoint(x: 0, y: 3.5))
    }

    @Test func iconsAreKeptByTheirHash() throws {
        let store = try LocalStore(path: nil)
        let icon = AgentIcon(kind: "toy", icon: "3f2a9c0b1d4e5f60", width: 16, height: 16, paths: [IconPath(d: "M0 0h4v4z", evenOdd: true)])
        #expect(try store.agentIcon(icon.icon) == nil)
        try store.saveAgentIcon(icon)
        #expect(try store.agentIcon(icon.icon) == icon)
    }
}
