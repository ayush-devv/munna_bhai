/// 64-bit difference hash (dHash) on grayscale 9×8 grid.
pub fn dhash_rgba(rgba: &[u8], width: u32, height: u32) -> u64 {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || rgba.len() < w * h * 4 {
        return 0;
    }
    let gw = 9usize;
    let gh = 8usize;
    let mut gray = vec![0u8; gw * gh];
    for gy in 0..gh {
        for gx in 0..gw {
            let sx = gx * w / gw;
            let sy = gy * h / gh;
            let i = (sy * w + sx) * 4;
            if i + 2 < rgba.len() {
                let r = rgba[i] as u32;
                let g = rgba[i + 1] as u32;
                let b = rgba[i + 2] as u32;
                gray[gy * gw + gx] = ((r + g + b) / 3) as u8;
            }
        }
    }
    let mut hash: u64 = 0;
    let mut bit = 0;
    for gy in 0..gh {
        for gx in 0..gw - 1 {
            let left = gray[gy * gw + gx];
            let right = gray[gy * gw + gx + 1];
            if left > right {
                hash |= 1u64 << bit;
            }
            bit += 1;
            if bit >= 64 {
                return hash;
            }
        }
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_on_same_buffer() {
        let rgba = vec![128u8; 4 * 10 * 10];
        let a = dhash_rgba(&rgba, 10, 10);
        let b = dhash_rgba(&rgba, 10, 10);
        assert_eq!(a, b);
    }
}