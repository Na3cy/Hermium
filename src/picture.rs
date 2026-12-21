//! The size and shape of the recorded picture.
//!
//! A clip has the shape of the screen, or a shape you choose. A chosen shape cuts the same amount
//! off both sides (or off the top and the bottom), so there are never black bars. Windows Graphics
//! Capture does the cutting and the shrinking on the graphics card.

use crate::settings::AspectRatio;

/// What to record of the screen, and how big.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Picture {
    /// Pixels cut off the left, the top, the right and the bottom of the screen.
    pub crop: [u32; 4],
    /// Width and height of the clip, or `None` for the size of what is left after cutting.
    pub size: Option<(u32, u32)>,
}

/// The picture of a screen of `screen` pixels (width, height), `height` pixels high (`None`: as
/// big as the screen), in `shape`. `max_pixels` is the most pixels a picture of that height may
/// have (width times height). Every size is an even number, because video formats need that.
pub fn picture(
    screen: (u32, u32),
    height: Option<u32>,
    shape: AspectRatio,
    max_pixels: Option<u64>,
) -> Picture {
    let (screen_width, screen_height) = (u64::from(screen.0.max(2)), u64::from(screen.1.max(2)));
    // What is left of the screen after cutting it to the shape.
    let (width, high) = match shape.ratio() {
        Some((wide, tall)) if screen_width * tall > screen_height * wide => {
            (even(screen_height * wide / tall), screen_height)
        }
        Some((wide, tall)) => {
            let width = even(screen_width);
            (width, even(width * tall / wide))
        }
        None => (screen_width, screen_height),
    };
    let (width, high) = (width.max(2), high.max(2));
    let (left, top) = ((screen_width - width) / 2, (screen_height - high) / 2);
    let crop = [
        left,
        top,
        screen_width - width - left,
        screen_height - high - top,
    ];

    let size = height.map(|height| {
        let mut height = u64::from(height);
        let mut size = (even(height * width / high), height);
        if let Some(max) = max_pixels.filter(|&max| size.0 * size.1 > max) {
            // Smaller, with the same shape.
            height = even((max * high / width).isqrt());
            size = (even(height * width / high), height);
        }
        (small(size.0), small(size.1))
    });
    Picture {
        crop: crop.map(small),
        size,
    }
}

/// `number`, rounded down to an even number.
fn even(number: u64) -> u64 {
    number & !1
}

/// `number` as a `u32`. Sizes of screens always fit.
fn small(number: u64) -> u32 {
    u32::try_from(number).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ULTRAWIDE: (u32, u32) = (3440, 1440);

    #[test]
    fn a_16_9_screen_stays_the_same() {
        let picture = picture((2560, 1440), Some(1080), AspectRatio::Match, None);
        assert_eq!(picture.crop, [0; 4]);
        assert_eq!(picture.size, Some((1920, 1080)));
        // A 16:9 screen has nothing to cut for 16:9.
        let forced = super::picture((2560, 1440), Some(1080), AspectRatio::Wide, None);
        assert_eq!(forced, picture);
    }

    #[test]
    fn the_clip_gets_the_shape_of_the_screen() {
        // The example in #72: 1080p on an ultrawide screen.
        let picture = picture(ULTRAWIDE, Some(1080), AspectRatio::Match, None);
        assert_eq!(picture.size, Some((2580, 1080)));
        assert_eq!(picture.crop, [0; 4]);
        // 16:10, like many laptops.
        let laptop = super::picture((1920, 1200), Some(1080), AspectRatio::Match, None);
        assert_eq!(laptop.size, Some((1728, 1080)));
    }

    #[test]
    fn a_chosen_shape_cuts_both_sides_evenly() {
        let picture = picture(ULTRAWIDE, Some(1080), AspectRatio::Wide, None);
        assert_eq!(picture.crop, [440, 0, 440, 0]); // 2560 x 1440 is left
        assert_eq!(picture.size, Some((1920, 1080)));

        let square = super::picture((1920, 1080), Some(1080), AspectRatio::Classic, None);
        assert_eq!(square.crop, [240, 0, 240, 0]);
        assert_eq!(square.size, Some((1440, 1080)));

        // A screen that is taller than 16:9 loses some of the top and the bottom.
        let laptop = super::picture((1920, 1200), None, AspectRatio::Wide, None);
        assert_eq!(laptop.crop, [0, 60, 0, 60]);
        assert_eq!(laptop.size, None); // as big as what is left: 1920 x 1080
    }

    #[test]
    fn sizes_are_even() {
        // 1366 x 768 is a little wider than 16:9.
        let picture = picture((1366, 768), Some(720), AspectRatio::Match, None);
        assert_eq!(picture.size, Some((1280, 720)));
        let odd = super::picture((1366, 768), None, AspectRatio::Wide, None);
        assert_eq!(odd.crop, [1, 0, 1, 0]); // 1364 x 768 is left
        let cut = super::picture((1365, 768), None, AspectRatio::Wide, None);
        assert_eq!(cut.crop, [0, 1, 1, 1]); // 1364 x 766 is left
    }

    #[test]
    fn the_processor_gets_no_more_pixels_than_at_16_9() {
        let limit = 1280 * 720;
        let picture = picture(ULTRAWIDE, Some(720), AspectRatio::Match, Some(limit));
        let (width, height) = picture.size.unwrap();
        assert_eq!((width, height), (1480, 620));
        assert!(u64::from(width) * u64::from(height) <= limit);
        // A 16:9 picture fits exactly, so it stays as it is.
        let wide = super::picture((1920, 1080), Some(720), AspectRatio::Match, Some(limit));
        assert_eq!(wide.size, Some((1280, 720)));
    }

    #[test]
    fn a_missing_screen_size_does_not_crash() {
        let picture = picture((0, 0), Some(1080), AspectRatio::Classic, None);
        assert_eq!(picture.size, Some((1080, 1080)));
    }
}
