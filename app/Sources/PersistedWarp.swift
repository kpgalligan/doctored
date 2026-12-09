import Foundation

// At 32-bit float a set is applied at
// once and keeps no field: `get_warp` answers null, the sheet disables Remove Warp and Bake Warp,
// says each Apply warps the current pixels again (sets compound; Undo adjusts or removes one), and
// an identity Apply (`PersistedWarpField.isIdentity`) beeps and stays open instead of closing
// silently. Core bindings, never a host sidecar, own persistence and original pixels.

enum PersistedWarpTarget: String { case pixels, mask }
enum PersistedWarpFilter: String { case bilinear, bicubic }

struct PersistedWarpField {
    var columns: Int
    var rows: Int
    var displacements: [[Double]]
    var filter: PersistedWarpFilter

    /// Every displacement component is exactly 0 — the Swift twin of the
    /// core's `WarpField::identity` (`warp.rs`), so a negative zero counts.
    var isIdentity: Bool {
        displacements.allSatisfy { $0.allSatisfy { $0 == 0 } }
    }

    static func identity(columns: Int = 3, rows: Int = 3,
                         filter: PersistedWarpFilter = .bicubic) -> Self {
        Self(columns: columns, rows: rows,
             displacements: Array(repeating: [0, 0], count: columns * rows), filter: filter)
    }
}

enum PersistedWarpRequest {
    case set(layer: Int, target: PersistedWarpTarget, field: PersistedWarpField)
    case clear(layer: Int)
    case bake(layer: Int)

    var layer: Int {
        switch self {
        case .set(let layer, _, _), .clear(let layer), .bake(let layer): return layer
        }
    }

    func jsonRequest() throws -> String {
        switch self {
        case .set(_, let target, let field):
            let nodes = try field.displacements.map { pair -> String in
                guard pair.count == 2, pair.allSatisfy(\.isFinite) else {
                    throw DoctoredCoreError(message: "Warp nodes need two finite values.")
                }
                // Swift's Double spelling round-trips its binary64 bits.
                // Foundation JSONSerialization rounds some low-order decimal
                // digits here, which would change the re-editable field on
                // an Action replay even when the rendered pixels coincide.
                return "[\(String(pair[0])),\(String(pair[1]))]"
            }.joined(separator: ",")
            return "{\"op\":\"set\",\"layer\":\(layer),\"target\":\"\(target.rawValue)\","
                + "\"columns\":\(field.columns),\"rows\":\(field.rows),"
                + "\"displacements\":[\(nodes)],\"filter\":\"\(field.filter.rawValue)\"}"
        case .clear:
            return "{\"op\":\"clear\",\"layer\":\(layer)}"
        case .bake:
            return "{\"op\":\"bake\",\"layer\":\(layer)}"
        }
    }
}

/// The core's preflight of a set (`warp_check`): the target's original rectangle, the displaced
/// lattice over it and the displacement that breaks the contraction bound. The bound and the
/// range are the core's; this side only words them.
struct PersistedWarpCheck {
    /// A cell past the bound in one component, and the moved corner that can repair it with the
    /// values it may take; both nil when no one node can.
    struct Fault {
        /// The cell's top-left node.
        let cellColumn: Int
        let cellRow: Int
        /// 0 for dx, 1 for dy.
        let component: Int
        let node: Int?
        let range: ClosedRange<Double>?

        /// The Warp sheet's sentence, in its own labels.
        func sheetMessage(columns: Int) -> String {
            guard let node, let range else {
                return "The nodes around Rows \(cellRow + 1)–\(cellRow + 2), Columns \(cellColumn + 1)–"
                    + "\(cellColumn + 2) are moved too far apart. Move one of them back toward the others."
            }
            let ends = Self.spelled(range, decimals: [1, 3])
            return "Row \(node / columns + 1), Column \(node % columns + 1) is moved too far. With the other "
                + "nodes where they are, its \(component == 0 ? "Move X" : "Move Y") can be from "
                + "\(ends.low) to \(ends.high)."
        }

        /// `warp_layer`'s sentence, in its arguments' names.
        func agentMessage(columns: Int) -> String {
            let name = component == 0 ? "dx" : "dy"
            guard let node, let range else {
                return "The nodes around rows \(cellRow + 1)–\(cellRow + 2), columns \(cellColumn + 1)–"
                    + "\(cellColumn + 2) are moved too far apart in \(name): move one of them back toward the "
                    + "others."
            }
            let ends = Self.spelled(range, decimals: [3])
            return "Node \(node) (row \(node / columns + 1), column \(node % columns + 1)) is moved too far: "
                + "with the other nodes unchanged its \(name) must be from \(ends.low) to \(ends.high)."
        }

        /// Both ends rounded INTO the range, so the typed value is accepted, at the first of
        /// `decimals` that leaves a range; one too narrow for them all is spelled in full.
        private static func spelled(_ range: ClosedRange<Double>,
                                    decimals: [Int]) -> (low: String, high: String) {
            for places in decimals {
                let unit = pow(10, Double(places))
                var low = (range.lowerBound * unit).rounded(.up)
                var high = (range.upperBound * unit).rounded(.down)
                // The multiplication rounds too.
                if low / unit < range.lowerBound { low += 1 }
                if high / unit > range.upperBound { high -= 1 }
                guard low <= high else { continue }
                // Adding 0 turns a negative zero into "0.0".
                return (String(format: "%.\(places)f", low / unit + 0),
                        String(format: "%.\(places)f", high / unit + 0))
            }
            return (String(range.lowerBound), String(range.upperBound))
        }
    }

    let sourceRect: CGRect
    /// Row-major, in canvas pixels.
    let nodes: [CGPoint]
    let fault: Fault?

    init(json: [String: Any]) throws {
        func numbers(_ value: Any?, count: Int) throws -> [Double] {
            guard let values = value as? [NSNumber], values.count == count else {
                throw DoctoredCoreError(message: "The warp check could not be read.")
            }
            return values.map(\.doubleValue)
        }
        let rect = try numbers(json["source_rect"], count: 4)
        sourceRect = CGRect(x: rect[0], y: rect[1], width: rect[2], height: rect[3])
        guard let points = json["nodes"] as? [Any] else {
            throw DoctoredCoreError(message: "The warp check could not be read.")
        }
        nodes = try points.map {
            let point = try numbers($0, count: 2)
            return CGPoint(x: point[0], y: point[1])
        }
        guard let fault = json["fault"] as? [String: Any] else {
            self.fault = nil
            return
        }
        let cell = try numbers(fault["cell"], count: 2)
        let range = fault["range"] is NSNull ? nil : try numbers(fault["range"], count: 2)
        self.fault = Fault(
            cellColumn: Int(cell[0]), cellRow: Int(cell[1]),
            component: fault["component"] as? String == "dx" ? 0 : 1,
            node: (fault["node"] as? NSNumber)?.intValue,
            range: range.flatMap { $0[0] <= $0[1] ? $0[0]...$0[1] : nil })
    }
}

/// Foundation's JSON writer sometimes chooses a longer decimal which its own
/// reader rounds one binary64 code away. An NSDecimalNumber carrying Swift's
/// shortest round-trip spelling writes exactly the decimal the reader needs.
enum PersistedWarpAction {
    static func exactArguments(_ arguments: [String: Any]) -> [String: Any] {
        guard let rows = arguments["displacements"] as? [[NSNumber]] else { return arguments }
        var copy = arguments
        copy["displacements"] = rows.map { row in
            row.map { NSDecimalNumber(string: String($0.doubleValue)) }
        }
        return copy
    }
}
