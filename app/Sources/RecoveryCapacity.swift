import Foundation

// `RecoveryCapacity` charges the reopen's sequential decode and projection as max(), not a sum, and
// a refused checkpoint shows "Recovery off" in the status bar
// (`EditorViewController+Recovery.swift`).

/// Recovery writes ordinary native images independently. Serialized snapshots
/// do not preserve their in-memory Arc sharing, so admitting only encoder peak
/// scratch could publish a set that exceeds the working budget when reopened.
/// Reopening decodes every state, then projects the current one; each stage
/// admits itself, so the two sequential stages are charged max(), not a sum.
/// A refusal is a `Refusal`: the capture's own admission, or this reopen check, with the
/// figures `get_recovery_status` reports as `memory`.
enum RecoveryCapacity {
    static let offPrefix = "Crash recovery is off for this document:"

    struct Refusal: LocalizedError {
        enum Stage: String { case capture, reopen }
        let stage: Stage
        let neededBytes: UInt64   // capture: scratch (+ own when on its own); reopen: the peak
        let inUseBytes: UInt64    // capture: retained + preview scratch after eviction; reopen: 0
        let limitBytes: UInt64
        let message: String
        var errorDescription: String? { message }
        var report: [String: Any] {
            ["stage": stage.rawValue, "needed_bytes": neededBytes,
             "in_use_bytes": inUseBytes, "limit_bytes": limitBytes]
        }
    }

    private static func memory(_ bytes: UInt64) -> String {
        ByteCountFormatter.string(fromByteCount: Int64(min(bytes, UInt64(Int64.max))), countStyle: .memory)
    }

    /// The parts of a reopen's peak a refusal names: the current state's
    /// reopened layers, the session snapshots' retained sum, and the larger of
    /// the two sequential stages (the decode's temporary bytes or the
    /// projection of the current state).
    enum ReopenPart {
        case layers, snapshots, decode, projection

        var label: String {
            switch self {
            case .layers: return "the document's layers"
            case .snapshots: return "its session snapshots"
            case .decode: return "decoding the recovery copy"
            case .projection: return "drawing the reopened document"
            }
        }
    }

    /// Recovery's own advice for the part that dominates the reopen: the
    /// snapshots are removed from the session, anything else is made smaller
    /// in the document itself (merging or flattening, the image size, or a
    /// high-depth document's depth). Not the shared job remedies, which ask
    /// for a smaller image or region even when the document is small.
    static func reopenRemedy(_ part: ReopenPart, highDepth: Bool) -> String {
        if part == .snapshots {
            return "Save session snapshots as .drsnapshot files and remove them from the session "
                + "to turn it back on."
        }
        return highDepth
            ? "Merge or flatten layers, reduce the image size, or lower its depth with "
                + "Image ▸ Mode ▸ Convert Precision… to turn it back on."
            : "Merge or flatten layers, or reduce the image size, to turn it back on."
    }

    @discardableResult
    static func validate(_ captured: RecoveryStore.Captured,
                         limit: UInt64 = RasterResources.shared.workingLimit) throws -> UInt64 {
        let states = [captured.state] + captured.snapshots.map(\.state)
        var retained: UInt64 = 0
        var temporary: UInt64 = 0
        for state in states {
            retained += state.reopenedRetainedEstimate
            let decode = state.manifest.decodeEstimateBytes
            temporary = max(temporary, decode - min(decode, state.reopenedRetainedEstimate))
        }
        // Recovery prepares the current composite after loading every snapshot.
        // Include the declared core projection fallback and final output; host
        // object/allocator overhead remains an estimate, as in Phase 4 admission.
        let projection = captured.state.projectionScratchEstimate
        let peak = retained + max(temporary, projection)
        guard peak < limit else {
            let layers = captured.state.reopenedRetainedEstimate
            var parts: [(ReopenPart, UInt64)] = [(.layers, layers)]
            if !captured.snapshots.isEmpty { parts.append((.snapshots, retained - layers)) }
            parts.append(temporary >= projection ? (.decode, temporary) : (.projection, projection))
            // The largest by bytes; the first listed wins a tie.
            var largest = parts[0]
            for part in parts.dropFirst() where part.1 > largest.1 { largest = part }
            let remedy = reopenRemedy(largest.0, highDepth: captured.state.document.isHighDepth)
            throw Refusal(stage: .reopen, neededBytes: peak, inUseBytes: 0, limitBytes: limit, message:
                "\(offPrefix) this recovery set would need \(memory(peak)) when reopened, "
                + "at least the \(memory(limit)) working limit; the largest part is "
                + "\(largest.0.label) at \(memory(largest.1)). \(remedy)")
        }
        return peak
    }

    /// The capture's own admission refused. `inUse` is the retained union plus
    /// preview scratch, measured after eviction; "close other documents"
    /// appears only when another document is open.
    static func captureRefusal(scratch: UInt64, own: UInt64, inUse: UInt64, limit: UInt64,
                               snapshots: Bool, otherDocuments: Bool, remedy: String) -> Refusal {
        let (sum, overflow) = scratch.addingReportingOverflow(own)
        let alone = overflow ? UInt64.max : sum
        if alone >= limit {
            return Refusal(stage: .capture, neededBytes: alone, inUseBytes: inUse, limitBytes: limit, message:
                "\(offPrefix) writing its recovery copy needs \(memory(alone)) on its own, "
                + "at least the \(memory(limit)) working limit. \(remedy)")
        }
        let advice: String
        switch (snapshots, otherDocuments) {
        case (true, true): advice = "Remove session snapshots or close other documents to turn it back on."
        case (true, false): advice = "Remove session snapshots to turn it back on."
        case (false, true): advice = "Close other documents to turn it back on."
        case (false, false): advice = remedy
        }
        return Refusal(stage: .capture, neededBytes: scratch, inUseBytes: inUse, limitBytes: limit, message:
            "\(offPrefix) writing its recovery copy needs \(memory(scratch)) of working memory "
            + "and \(memory(inUse)) is already in use; the limit is \(memory(limit)). " + advice)
    }
}
