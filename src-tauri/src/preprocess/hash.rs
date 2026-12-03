use xxhash_rust::xxh3::Xxh3;

/// Exact-content cache key: xxh3 over full-resolution RGBA plus dimensions.
///
/// Deliberately not a perceptual hash: a single changed character must produce a
/// different key, because a false cache hit serves a confident wrong answer.
pub fn frame_key(rgba: &[u8], width: u32, height: u32) -> u64 {
    let mut h = Xxh3::new();
    h.update(&width.to_le_bytes());
    h.update(&height.to_le_bytes());
    h.update(rgba);
    h.digest()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_pixel_change_changes_key() {
        let a = vec![200u8; 4 * 1920 * 1080];
        let mut b = a.clone();
        b[4 * (540 * 1920 + 960)] = 199; // one channel of one pixel
        assert_ne!(frame_key(&a, 1920, 1080), frame_key(&b, 1920, 1080));
        assert_eq!(frame_key(&a, 1920, 1080), frame_key(&a.clone(), 1920, 1080));
    }

    #[test]
    fn dims_are_part_of_key() {
        let a = vec![0u8; 4 * 100];
        assert_ne!(frame_key(&a, 10, 10), frame_key(&a, 20, 5));
    }
}
