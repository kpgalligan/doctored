//! The Rust kernel `blood/unpremultiply.blood` replaced, kept as its oracle: the core's own code
//! as it stood.

pub fn straight(value: u32, alpha: u32, maximum: u32) -> u32 {
    if alpha == 0 {
        0
    } else {
        ((u64::from(value) * u64::from(maximum) + u64::from(alpha) / 2) / u64::from(alpha))
            .min(u64::from(maximum)) as u32
    }
}

pub fn straighten_u16(pixel: &mut [u16]) {
    let Some((alpha, colour)) = pixel.split_last_mut() else {
        return;
    };
    let alpha = u32::from(*alpha);
    for sample in colour {
        // At most 65535: `straight` caps at the maximum it is given.
        *sample = straight(u32::from(*sample), alpha, 65535) as u16;
    }
}

pub fn straighten_u8(pixel: &mut [u8]) {
    let Some((alpha, colour)) = pixel.split_last_mut() else {
        return;
    };
    let alpha = u32::from(*alpha);
    for sample in colour {
        *sample = straight(u32::from(*sample), alpha, 255) as u8;
    }
}
