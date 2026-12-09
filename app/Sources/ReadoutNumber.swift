import Foundation

/// How a slider readout signs its number.
enum ReadoutSign {
    /// "-3", "0", "3": a minus only.
    case negativeOnly
    /// "-3", "+0", "+3": a sign on every number, zero included.
    case always
    /// "-3", "0", "+3": a sign on every number but zero.
    case nonZero
}

/// The text a readout shows for `value` at `places` decimals: the value the row stores, never a
/// negative zero.
///
/// `value` × 10^places is rounded half away from zero (`rounded()`, the rule the rows use when
/// they store a whole percent or a snapped value), divided back, and has zero added: IEEE
/// −0 + 0 is +0, so a knob a hair below zero reads "0" or "+0", where printf alone printed the
/// sign of −0.3 as "-0". Rounding first also settles printf's own half-to-even, so −0.5 reads
/// "-1" exactly as the row stores −1. `places` is clamped to 0…6; a non-finite value prints as
/// printf prints it.
func readoutNumber(_ value: Double, places: Int = 0, sign: ReadoutSign = .negativeOnly) -> String {
    let places = min(max(places, 0), 6)
    let scale = pow(10, Double(places))
    let scaled = value * scale
    let shown = scaled.isFinite ? scaled.rounded() / scale + 0 : value
    let plain = String(format: "%.\(places)f", shown)
    switch sign {
    case .negativeOnly: return plain
    case .always: return String(format: "%+.\(places)f", shown)
    case .nonZero: return shown == 0 ? plain : String(format: "%+.\(places)f", shown)
    }
}
