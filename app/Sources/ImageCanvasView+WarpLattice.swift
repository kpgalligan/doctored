import AppKit

// Layer ▸ Warp…'s lattice over the canvas while the sheet is up: read only, set by
// `PersistedWarpSheetController` and cleared when the sheet goes. The layer itself is not redrawn:
// the bend shows after Apply. The frozen `ImageCanvasView.swift` only holds the property and
// calls `drawWarpLatticeOverlay`.

/// The sheet's grid as the core places it (`warp_check`'s `nodes`).
struct WarpLatticeOverlay: Equatable {
    let columns: Int
    let rows: Int
    /// The displaced nodes, row-major, in canvas pixels.
    let nodes: [CGPoint]
    /// Which nodes are moved, in `nodes`' order.
    let moved: [Bool]
    /// The node the sheet's fields edit.
    let selected: Int
}

extension ImageCanvasView {
    /// The grid's lines through the displaced nodes, a dot on each (yellow when moved) and a ring
    /// around the chosen one, at a constant screen size.
    func drawWarpLatticeOverlay() {
        guard let lattice = warpLatticeOverlay,
              lattice.nodes.count == lattice.columns * lattice.rows else { return }
        let scale = magnification
        let lines = NSBezierPath()
        let polyline = { (nodes: [CGPoint]) in
            guard let first = nodes.first else { return }
            lines.move(to: first)
            nodes.dropFirst().forEach { lines.line(to: $0) }
        }
        for row in 0..<lattice.rows {
            polyline((0..<lattice.columns).map { lattice.nodes[row * lattice.columns + $0] })
        }
        for column in 0..<lattice.columns {
            polyline((0..<lattice.rows).map { lattice.nodes[$0 * lattice.columns + column] })
        }
        lines.lineWidth = 1 / scale
        NSColor.black.withAlphaComponent(0.35).setStroke()
        lines.stroke()
        lines.lineWidth = 0.5 / scale
        NSColor.white.withAlphaComponent(0.7).setStroke()
        lines.stroke()

        let circle = { (centre: CGPoint, radius: CGFloat) in
            NSBezierPath(ovalIn: CGRect(x: centre.x - radius / scale, y: centre.y - radius / scale,
                                        width: radius * 2 / scale, height: radius * 2 / scale))
        }
        for (index, node) in lattice.nodes.enumerated() {
            let dot = circle(node, 3)
            let moved = lattice.moved.indices.contains(index) && lattice.moved[index]
            (moved ? NSColor.systemYellow : NSColor.white).setFill()
            dot.fill()
            dot.lineWidth = 1 / scale
            NSColor.black.setStroke()
            dot.stroke()
        }
        if lattice.nodes.indices.contains(lattice.selected) {
            let ring = circle(lattice.nodes[lattice.selected], 6)
            ring.lineWidth = 2 / scale
            DS.accent.setStroke()
            ring.stroke()
        }
    }
}
