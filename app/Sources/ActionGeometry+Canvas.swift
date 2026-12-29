import CoreGraphics

/// What a step does to the canvas an action's coordinates are recorded on.
enum ActionCanvasChange: Equatable {
    /// The canvas keeps its size.
    case none
    /// The arguments give the size.
    case size(width: Int, height: Int)
    /// The size depends on the picture, so only the recording knows it
    /// (`ActionStep.canvasAfter`).
    case fromPicture
}

/// The recorded canvas an action's next step was written on: the space a relative or anchored
/// step is remapped from. It starts at `Action.recordedCanvas`, and the player moves it past every
/// step that succeeds, so a step after a crop is measured from the cropped canvas.
struct ActionRecordedCanvas {
    private(set) var size: (width: Int, height: Int)?
    /// The step that left a canvas nobody recorded; `size` is nil until a later step names one.
    private(set) var lostAt: (step: Int, tool: String)?

    init(_ size: (width: Int, height: Int)?) { self.size = size }

    /// Moves past step number `index` (1-based), whose arguments have their parameters bound.
    /// `bitmap` is whether the document is in Bitmap mode.
    mutating func advance(
        past step: ActionStep, arguments: [String: Any], index: Int, bitmap: Bool
    ) {
        if let recorded = step.canvasAfter {
            (size, lostAt) = (recorded, nil)
            return
        }
        switch ActionGeometry.canvasAfter(
            tool: step.tool, arguments: arguments, from: size, bitmap: bitmap)
        {
        case .none: break
        case .size(let width, let height): (size, lostAt) = ((width, height), nil)
        case .fromPicture: (size, lostAt) = (nil, (index, step.tool))
        }
    }

    /// Why a step in `mode` has nothing to be measured from, or nil when it has.
    func refusal(_ mode: GeometryMode) -> String? {
        guard mode != .absolute, size == nil else { return nil }
        guard let lostAt else {
            return "this step's \(mode.displayName) geometry needs both the recorded canvas and "
                + "the document's own size"
        }
        return "this step's \(mode.displayName) geometry is measured from the canvas it was "
            + "recorded on, and the size step \(lostAt.step) (\"\(lostAt.tool)\") left depends on "
            + "the picture and was not recorded. Record the action again, or give that step "
            + "\"canvas_after\": {\"width\", \"height\"}"
    }
}

extension ActionGeometry {
    /// What `tool` with these arguments does to a canvas of size `space` (nil when it is not
    /// known). `bitmap` is whether the document is in Bitmap mode, where Straighten Layer always
    /// crops.
    ///
    /// Each case reads its arguments by the tool's own rule. A recordable tool that changes the
    /// canvas belongs here; for one that does not, `canvasRecorded` keeps the size its recording
    /// left.
    static func canvasAfter(
        tool: String, arguments: [String: Any], from space: (width: Int, height: Int)?,
        bitmap: Bool = false
    ) -> ActionCanvasChange {
        let server = AgentServer.shared
        func named(_ width: Int?, _ height: Int?) -> ActionCanvasChange {
            guard let width, let height, width > 0, height > 0 else { return .none }
            return .size(width: width, height: height)
        }
        switch tool {
        case "crop", "image_size", "canvas_size":
            return named(server.intArg(arguments, "width"), server.intArg(arguments, "height"))
        case "rotate":
            // The core answers this: a quarter turn swaps the sides, a filtered angle grows them.
            let degrees = DocumentPrecision.rotateDegrees(arguments)
            guard let space, degrees.isFinite, let plan = RasterDocument.canvasRotationPlan(
                width: space.width, height: space.height, degrees: degrees)
            else { return .none }
            return named(plan.width, plan.height)
        case "perspective_crop":
            let corners = (arguments["corners"] as? [Any] ?? []).compactMap { row -> CGPoint? in
                guard let pair = row as? [Any], pair.count == 2,
                      let x = AgentServer.finiteNumber(pair[0]),
                      let y = AgentServer.finiteNumber(pair[1])
                else { return nil }
                return CGPoint(x: x, y: y)
            }
            let automatic = PerspectiveCropRequest.autoSize(corners)
            return named(server.intArg(arguments, "width") ?? automatic.width,
                         server.intArg(arguments, "height") ?? automatic.height)
        case "straighten_layers":
            guard bitmap || DocumentPrecision.straightenCrop(arguments) == true, let space,
                  let x0 = server.doubleArg(arguments, "x0"),
                  let y0 = server.doubleArg(arguments, "y0"),
                  let x1 = server.doubleArg(arguments, "x1"),
                  let y1 = server.doubleArg(arguments, "y1"),
                  let window = RulerMeasurement(
                    start: CGPoint(x: x0, y: y0), end: CGPoint(x: x1, y: y1)
                  ).straightenCropWindow(canvasWidth: space.width, canvasHeight: space.height)
            else { return .none }
            return named(Int(window.rect.width), Int(window.rect.height))
        case "trim", "reveal_canvas", "auto_align_layers":
            return .fromPicture
        case "auto_blend_layers":
            return server.boolArg(arguments, "align") == true ? .fromPicture : .none
        default:
            return .none
        }
    }

    /// `steps` as the recorder keeps them: when their arguments do not give the canvas they left
    /// (`left`), the last one carries it as `canvas_after`. `from` is the canvas before them, nil
    /// when the caller did not sample it.
    static func canvasRecorded(
        _ steps: [ActionStep], from: (width: Int, height: Int)?, left: (width: Int, height: Int),
        bitmap: Bool
    ) -> [ActionStep] {
        var canvas = ActionRecordedCanvas(from)
        for (offset, step) in steps.enumerated() {
            canvas.advance(past: step, arguments: step.arguments, index: offset + 1, bitmap: bitmap)
        }
        let known = canvas.size.map { $0 == left } ?? (canvas.lostAt == nil)
        guard !known, !steps.isEmpty else { return steps }
        var steps = steps
        steps[steps.count - 1].canvasAfter = left
        return steps
    }
}
