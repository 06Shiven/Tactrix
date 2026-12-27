pub mod model;
pub mod engine;
pub mod hid;
/// Normalize a logical HID axis without substituting screen or pointer coordinates.
/// HID parser values are unsigned bit patterns even on a signed logical axis.
pub fn normalize(raw: u32, bits: u16, min: i32, max: i32) -> Option<f64> {
    if min >= max || !(1..=32).contains(&bits) {
        return None;
    }
    let shift = 32 - u32::from(bits);
    let value = if min < 0 {
        i64::from(((raw << shift) as i32) >> shift)
    } else {
        i64::from(raw)
    };
    let min = i64::from(min);
    let max = i64::from(max);
    (min..=max)
        .contains(&value)
        .then(|| (value - min) as f64 / (max - min) as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn g14_edges_and_center() {
        assert_eq!(normalize(0, 16, 0, 3911), Some(0.0));
        assert_eq!(normalize(3911, 16, 0, 3911), Some(1.0));
        assert_eq!(normalize(1191, 16, 0, 2382), Some(0.5));
    }

    #[test]
    fn malformed_ranges_and_out_of_bounds_samples() {
        assert_eq!(normalize(0, 0, 0, 100), None);
        assert_eq!(normalize(1, 8, 2, 2), None);
        assert_eq!(normalize(255, 8, 0, 100), None);
    }

    #[test]
    fn signed_non_byte_aligned_axes() {
        assert_eq!(normalize(0x800, 12, -2048, 2047), Some(0.0));
        assert_eq!(normalize(0x7ff, 12, -2048, 2047), Some(1.0));
    }
}
