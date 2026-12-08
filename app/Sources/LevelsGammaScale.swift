import Foundation

/// The Levels dialog's Gamma slider: position s in −1…1 ↔ gamma in 0.1…10.
///
/// gamma = 10^((s + 2s³) / 3). The ends and the centre stay where a plain
/// log10 slider puts them (0.1 at −1, 1 at 0, 10 at +1), but at the centre
/// the slope is a third of the plain scale's, so the gammas a photo usually
/// takes (about 0.5…2) get most of the travel instead of a few points of it.
/// The exponent is odd in s, so 0.5 and 2 still sit the same distance from
/// the centre (a constant ratio either way).
enum LevelsGammaScale {
    /// gamma = 10^((s + 2s³) / 3), s clamped to −1…1: 0.1 at −1, 1 at 0, 10 at +1; at the
    /// centre the slope is a third of a plain log10 scale's.
    static func gamma(atPosition s: Double) -> Double {
        let s = min(max(s, -1), 1)
        return pow(10, (s + 2 * s * s * s) / 3)
    }

    /// The inverse for gamma clamped to 0.1…10: s = (2/√6)·sinh(asinh((9√6/2)·log10 gamma) / 3),
    /// clamped to −1…1. It is the one real root of 2s³ + s − 3·log10 gamma = 0 (the cubic's
    /// hyperbolic form, since its linear term is positive), so
    /// |gamma(atPosition: position(ofGamma: g)) / g − 1| ≤ 1e-12 on 0.1…10.
    static func position(ofGamma gamma: Double) -> Double {
        guard !gamma.isNaN, gamma > 0 else { return 0 }
        let exponent = log10(min(max(gamma, 0.1), 10))
        let root6 = 6.0.squareRoot()
        let s = 2 / root6 * sinh(asinh(9 * root6 / 2 * exponent) / 3)
        return min(max(s, -1), 1)
    }
}
