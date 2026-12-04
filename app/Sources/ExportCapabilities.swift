import AppKit

/// What an export format is ABLE to carry — the question the Export panel's
/// checkboxes ask.
///
/// The capability answers come from the core (`dr_format_carries`), never
/// from a table restated here: the UI and the writer must not be able to
/// disagree about whether a PNG can hold IPTC.
enum ExportCapabilities {

    /// Which of the export panel's two checkboxes a question is about. The
    /// boxes ask different things of the same capability word, so every
    /// message builder takes one.
    enum Option {
        /// "Embed colour profile".
        case colorProfile
        /// "Strip metadata" — the EXIF, XMP and IPTC packets together.
        case metadata
    }

    // MARK: - What a format is able to carry

    /// Whether `format` can embed an ICC profile at all.
    static func canEmbedProfile(_ format: ExportFormat) -> Bool {
        RasterProfile.carried(by: format.drFormat) & DR_CARRIES_PROFILE != 0
    }

    /// Whether `format` can carry any of the three metadata packets. False
    /// means the Strip metadata checkbox has nothing to strip.
    static func canCarryMetadata(_ format: ExportFormat) -> Bool {
        let bits = RasterProfile.carried(by: format.drFormat)
        return bits & (DR_CARRIES_EXIF | DR_CARRIES_XMP | DR_CARRIES_IPTC) != 0
    }

    // MARK: - The checkboxes' copy

    /// Why `option`'s checkbox is greyed for `format`, as its tooltip; nil
    /// exactly when the box is live, so a caller can write
    /// `box.isEnabled = reason == nil` and use `carriedNote` for the rest.
    static func disabledReason(_ format: ExportFormat, for option: Option) -> String? {
        let name = proseName(format)
        switch option {
        case .colorProfile:
            guard !canEmbedProfile(format) else { return nil }
            // The two float deliverables state the document profile's
            // primaries in their own header instead.
            if format.isFloatOnly {
                return "\(name) carries no ICC profile. The file states the document "
                    + "profile's primaries instead."
            }
            // Worth saying what the silence means: an untagged file is read
            // as sRGB by everything, so a P3 document exported here changes
            // appearance elsewhere.
            return "\(name) cannot embed a colour profile. Readers will assume sRGB."
        case .metadata:
            guard !canCarryMetadata(format) else { return nil }
            let all = list(packets.map { $0.label }, conjunction: "or")
            return "\(name) carries no \(all), so there is nothing to strip."
        }
    }

    /// What `format` does carry, as the live checkbox's tooltip. Always a
    /// sentence: a checkbox that is on by default should still be able to
    /// say what turning it off costs.
    static func carriedNote(_ format: ExportFormat, for option: Option) -> String {
        let name = proseName(format)
        switch option {
        case .colorProfile:
            return "The exported \(name) carries the document's colour profile, "
                + "so other applications see the colours this document shows."
        case .metadata:
            let bits = RasterProfile.carried(by: format.drFormat)
            let carried = packets.filter { bits & $0.bit != 0 }.map { $0.label }
            let missing = packets.filter { bits & $0.bit == 0 }.map { $0.label }
            let head = "\(name) carries \(list(carried))"
            // "but not XMP or IPTC" — a negated list takes "or", which is
            // why the joiner asks for its conjunction.
            let caveat = missing.isEmpty ? "." : ", but not \(list(missing, conjunction: "or"))."
            let it = carried.count == 1 ? "it" : "them"
            return head + caveat + " Strip \(it) to publish a file with no capture data."
        }
    }

    // MARK: - The packets, as a sentence talks about them

    /// One preserved packet: its capability bit and its name in prose.
    private struct Packet {
        let bit: UInt32
        /// The bare name, for the tooltip's list of three.
        let label: String
    }

    private static let packets: [Packet] = [
        Packet(bit: DR_CARRIES_EXIF, label: "EXIF"),
        Packet(bit: DR_CARRIES_XMP, label: "XMP"),
        Packet(bit: DR_CARRIES_IPTC, label: "IPTC"),
    ]

    // MARK: - Words

    /// The format's name in prose. `displayName` carries the panel popup's
    /// "(lossless)" qualifier, which belongs in a popup and not in a
    /// sentence.
    private static func proseName(_ format: ExportFormat) -> String {
        format == .webp ? "WebP" : format.displayName
    }

    /// "EXIF", "EXIF and XMP", "EXIF, XMP and IPTC" — the house voice, which
    /// is the C header's ("carries no EXIF, XMP or IPTC"), no serial comma.
    /// "nothing" for an empty list, which only a caller asking about a
    /// format that carries no metadata at all can produce.
    private static func list(_ items: [String], conjunction: String = "and") -> String {
        guard let last = items.last else { return "nothing" }
        guard items.count > 1 else { return last }
        return items.dropLast().joined(separator: ", ") + " \(conjunction) " + last
    }
}
