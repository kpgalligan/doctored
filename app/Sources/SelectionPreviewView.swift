import AppKit

/// A fit-to-view preview with the same top-left pixel coordinates as the canvas.
/// Color Range samples the immutable source, never the displayed selection mask.
/// With no image it is a framed black well showing `emptyText` (Face Parts,
/// Subject Targets and Transform Selection set none); `isBusy` shows a small
/// spinner in the top-trailing corner while its owner computes.
final class SelectionPreviewView: NSView {
    /// The default well, and the smallest any sheet sets.
    static let size = CGSize(width: 250, height: 188)

    /// The well's size in points; Color Range sets a larger one that follows the editor window.
    var wellSize: CGSize = SelectionPreviewView.size {
        didSet {
            widthPin?.constant = wellSize.width
            heightPin?.constant = wellSize.height
        }
    }
    private var widthPin: NSLayoutConstraint?
    private var heightPin: NSLayoutConstraint?

    var image: CGImage? { didSet { needsDisplay = true } }
    var onPoint: ((CGPoint) -> Void)?
    /// An Option-click's point; nil sends Option-clicks to `onPoint`.
    var onOptionPoint: ((CGPoint) -> Void)?
    /// The well's one line while no image is showing.
    var emptyText: String? { didSet { needsDisplay = true } }
    var isBusy = false {
        didSet {
            spinner.isHidden = !isBusy
            if isBusy { spinner.startAnimation(nil) } else { spinner.stopAnimation(nil) }
        }
    }
    private let spinner = NSProgressIndicator()
    override var isFlipped: Bool { true }

    override init(frame: NSRect) {
        super.init(frame: frame)
        let width = widthAnchor.constraint(equalToConstant: Self.size.width)
        let height = heightAnchor.constraint(equalToConstant: Self.size.height)
        NSLayoutConstraint.activate([width, height])
        widthPin = width
        heightPin = height
        spinner.style = .spinning
        spinner.controlSize = .small
        spinner.isHidden = true
        spinner.translatesAutoresizingMaskIntoConstraints = false
        addSubview(spinner)
        NSLayoutConstraint.activate([
            spinner.topAnchor.constraint(equalTo: topAnchor, constant: 6),
            spinner.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -6),
        ])
    }
    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("SelectionPreviewView does not support NSCoder") }

    private var imageRect: CGRect {
        guard let image else { return .zero }
        let scale = min(bounds.width / CGFloat(image.width), bounds.height / CGFloat(image.height))
        let size = CGSize(width: CGFloat(image.width) * scale, height: CGFloat(image.height) * scale)
        return CGRect(x: (bounds.width - size.width) / 2, y: (bounds.height - size.height) / 2,
                      width: size.width, height: size.height)
    }

    override func draw(_ dirtyRect: NSRect) {
        DS.chromeBackground.setFill()
        bounds.fill()
        guard let image else {
            drawEmptyWell()
            return
        }
        NSImage(cgImage: image, size: NSSize(width: image.width, height: image.height)).draw(
            in: imageRect, from: .zero, operation: .sourceOver, fraction: 1,
            respectFlipped: true, hints: [.interpolation: NSImageInterpolation.high])
    }

    /// Black, as unselected coverage is, with a 1-pt frame and `emptyText` centred. The well is
    /// black in either appearance, so its frame and text take the dark appearance's colours.
    private func drawEmptyWell() {
        NSColor.black.setFill()
        bounds.fill()
        let text = emptyText
        let well = bounds
        NSAppearance(named: .darkAqua)?.performAsCurrentDrawingAppearance {
            DS.borderStrong.setStroke()
            let frame = NSBezierPath(rect: well.insetBy(dx: 0.5, dy: 0.5))
            frame.lineWidth = 1
            frame.stroke()
            guard let text, !text.isEmpty else { return }
            let paragraph = NSMutableParagraphStyle()
            paragraph.alignment = .center
            let line = NSAttributedString(string: text, attributes: [
                .font: DS.sans(11), .foregroundColor: DS.textMuted, .paragraphStyle: paragraph])
            let width = well.width - 24
            let height = ceil(line.boundingRect(
                with: NSSize(width: width, height: well.height),
                options: [.usesLineFragmentOrigin]).height)
            line.draw(with: NSRect(x: 12, y: (well.height - height) / 2, width: width, height: height),
                      options: [.usesLineFragmentOrigin])
        }
    }

    override func mouseDown(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        let rect = imageRect
        guard let image, rect.contains(point), rect.width > 0, rect.height > 0 else { return }
        let pixel = CGPoint(x: (point.x - rect.minX) / rect.width * CGFloat(image.width),
                            y: (point.y - rect.minY) / rect.height * CGFloat(image.height))
        if event.modifierFlags.contains(.option), let onOptionPoint {
            onOptionPoint(pixel)
        } else {
            onPoint?(pixel)
        }
    }
}

func selectionSheetField(_ value: Double, identifier: String, target: AnyObject,
                         action: Selector) -> NSTextField {
    let field = NSTextField(string: String(value))
    field.identifier = NSUserInterfaceItemIdentifier(identifier)
    field.target = target
    field.action = action
    // Tab or a click away sends the action too (set here, not left to the initialiser's default).
    field.cell?.sendsActionOnEndEditing = true
    field.widthAnchor.constraint(equalToConstant: 82).isActive = true
    DSField.style(field)
    return field
}

func selectionPreviewRow(_ source: SelectionPreviewView, _ mask: SelectionPreviewView) -> NSStackView {
    let previews = [source, mask].enumerated().map { index, preview -> NSStackView in
        let title = fieldLabel(index == 0 ? "Captured image" : "Selection coverage (white = selected)")
        let column = NSStackView(views: [title, preview])
        column.orientation = .vertical
        column.alignment = .leading
        column.spacing = 5
        return column
    }
    let row = NSStackView(views: previews)
    row.orientation = .horizontal
    row.spacing = 12
    return row
}
