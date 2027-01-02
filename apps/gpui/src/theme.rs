pub const BG: u32 = 0x101013;
pub const PANEL: u32 = 0x28282d;
pub const ACTIVE: u32 = 0x3d3d42;
pub const FG: u32 = 0xf6f6f8;
pub const MUTED: u32 = 0xa7a7b0;
pub const BLUE: u32 = 0x70b7ff;

pub const SURFACE: u32 = 0x19191d;
pub const TOOLBAR: u32 = 0x222226;
pub const PLACEHOLDER: u32 = 0x25252b;
pub const SELECTED: u32 = 0x19344f;
pub const HIGHLIGHT: u32 = 0x9ed0ff;
pub const GOLD: u32 = 0xffca61;
pub const PRIMARY: u32 = 0xffffff;
pub const PRIMARY_HOVER: u32 = 0xdbeaff;
pub const HERO_BASE: u32 = 0x141820;
pub const FONT: &str = "Segoe UI";
pub const CAPTION: f32 = 12.;
pub const LABEL: f32 = 13.;
pub const BODY: f32 = 14.;
pub const SUBTITLE: f32 = 16.;
pub const HEADING: f32 = 26.;
pub const PAGE_TITLE: f32 = 30.;
pub const CONTROL_RADIUS: f32 = 12.;
pub const CARD_RADIUS: f32 = 15.;
pub const HERO_RADIUS: f32 = 24.;
pub const CONTROL_HEIGHT: f32 = 36.;
pub const ICON_BUTTON: f32 = 32.;
pub const ACTION_SIZE: f32 = 40.;
pub const ITEM_GAP: f32 = 8.;
pub const GROUP_GAP: f32 = 12.;

pub fn poster_height(width: f32) -> f32 {
    (width / 0.705).round()
}

pub fn grid_metrics(width: f32, list: bool) -> (usize, f32, f32) {
    let gap = if list { 24. } else { 18. };
    let cols = if list {
        if width >= 760. {
            2
        } else {
            1
        }
    } else {
        (((width + gap) / 184.).floor() as usize).max(1)
    };
    let tile = ((width + gap) / cols as f32 - gap).floor().max(1.);
    (cols, tile, gap)
}

// Sample the decoded thumbnail once, before BGRA conversion. Limit luminance
// so white text remains readable even with a very bright illustration.
pub fn artwork_tint(image: &image::RgbaImage) -> u32 {
    let mut sums = [0u64; 3];
    let mut weight = 0u64;
    for p in image.pixels().step_by((image.len() / 4 / 512).max(1)) {
        let [r, g, b, a] = p.0;
        if a < 128 {
            continue;
        }
        let w = 1 + u64::from(r.max(g).max(b) - r.min(g).min(b));
        weight += w;
        for (sum, c) in sums.iter_mut().zip([r, g, b]) {
            *sum += w * u64::from(c);
        }
    }
    if weight == 0 {
        return HERO_BASE;
    }
    let [r, g, b] = sums.map(|v| (v / weight / 6) as u32 + 14);
    (r << 16) | (g << 8) | b
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grid_fits_window() {
        for width in 200..=1550 {
            for list in [true, false] {
                let (n, w, g) = grid_metrics(width as f32, list);
                assert!(n > 0 && w > 0. && w * n as f32 + g * (n - 1) as f32 <= width as f32);
            }
        }
        assert_eq!(grid_metrics(1280. * 0.94, false).0, 6);
    }
    #[test]
    fn tint_keeps_contrast() {
        for (c, expected) in [
            ([255, 0, 0, 255], 0x380e0e),
            ([255; 4], 0x383838),
            ([0; 4], HERO_BASE),
        ] {
            let img = image::RgbaImage::from_pixel(8, 8, image::Rgba(c));
            assert_eq!(artwork_tint(&img), expected);
        }
    }
}
