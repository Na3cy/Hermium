//! The size and shape of the recorded picture.
//!
//! A clip has the shape of the screen, or a shape you choose. A chosen shape cuts the same amount
//! off both sides (or off the top and the bottom), so there are never black bars. The shape "stretched"
//! cuts nothing, and makes the picture wider. Windows Graphics Capture does the cutting and the
//! resizing on the graphics card.

use crate::settings::AspectRatio;

/// What to record of the screen, and how big.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Picture {
    /// Pixels cut off the left, the top, the right and the bottom of the screen.
    pub crop: [u32; 4],
    /// Width and height of the clip, or `None` for the size of what is left after cutting.
    pub size: Option<(u32, u32)>,
}

/// The most a picture may be, as `picture` gets it. A bigger one gets smaller, with the same shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Limits {
    /// The most pixels (width times height) a picture of a chosen height may have.
    pub pixels: Option<u64>,
    /// The widest a picture may be, also one as big as the screen.
    pub width: Option<u64>,
}

/// The picture of a screen of `screen` pixels (width, height), `height` pixels high (`None`: as
/// big as the screen), in `shape`, within `limits`. Every size is an even number, because video
/// formats need that.
pub fn picture(
    screen: (u32, u32),
    height: Option<u32>,
    shape: AspectRatio,
    limits: Limits,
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

    // Stretching only makes the picture wider. A wider screen than 16:9 would get squashed.
    let wider = even(high * 16 / 9);
    let stretch = shape == AspectRatio::Stretched && wider > width;
    let (width, shape) = if stretch {
        (wider, (16, 9))
    } else {
        (width, (width, high))
    };
    // The chosen height in the shape of what is left. Smaller sizes keep that shape.
    let with_height = |height: u64| (even(height * shape.0 / shape.1), height);
    let with_width =
        |width_wanted: u64| (even(width_wanted), even(width_wanted * shape.1 / shape.0));
    let mut size = height
        .map(|height| with_height(u64::from(height)))
        .or(stretch.then_some((width, even(high))));
    if let (Some((wide, tall)), Some(max)) = (size, limits.pixels)
        && wide * tall > max
    {
        size = Some(with_height(even((max * shape.1 / shape.0).isqrt())));
    }
    if let Some(max) = limits.width
        && size.map_or(width, |(wide, _)| wide) > max
    {
        size = Some(with_width(max));
    }
    Picture {
        crop: crop.map(small),
        size: size.map(|(wide, tall)| (small(wide), small(tall))),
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
        let picture = picture(
            (2560, 1440),
            Some(1080),
            AspectRatio::Match,
            Limits::default(),
        );
        assert_eq!(picture.crop, [0; 4]);
        assert_eq!(picture.size, Some((1920, 1080)));
        // A 16:9 screen has nothing to cut for 16:9.
        let forced = super::picture(
            (2560, 1440),
            Some(1080),
            AspectRatio::Wide,
            Limits::default(),
        );
        assert_eq!(forced, picture);
    }

    #[test]
    fn the_clip_gets_the_shape_of_the_screen() {
        // The example in #72: 1080p on an ultrawide screen.
        let picture = picture(ULTRAWIDE, Some(1080), AspectRatio::Match, Limits::default());
        assert_eq!(picture.size, Some((2580, 1080)));
        assert_eq!(picture.crop, [0; 4]);
        // 16:10, like many laptops.
        let laptop = super::picture(
            (1920, 1200),
            Some(1080),
            AspectRatio::Match,
            Limits::default(),
        );
        assert_eq!(laptop.size, Some((1728, 1080)));
    }

    #[test]
    fn a_chosen_shape_cuts_both_sides_evenly() {
        let picture = picture(ULTRAWIDE, Some(1080), AspectRatio::Wide, Limits::default());
        assert_eq!(picture.crop, [440, 0, 440, 0]); // 2560 x 1440 is left
        assert_eq!(picture.size, Some((1920, 1080)));

        let square = super::picture(
            (1920, 1080),
            Some(1080),
            AspectRatio::Classic,
            Limits::default(),
        );
        assert_eq!(square.crop, [240, 0, 240, 0]);
        assert_eq!(square.size, Some((1440, 1080)));

        // A screen that is taller than 16:9 loses some of the top and the bottom.
        let laptop = super::picture((1920, 1200), None, AspectRatio::Wide, Limits::default());
        assert_eq!(laptop.crop, [0, 60, 0, 60]);
        assert_eq!(laptop.size, None); // as big as what is left: 1920 x 1080
    }

    #[test]
    fn sizes_are_even() {
        // 1366 x 768 is a little wider than 16:9.
        let picture = picture(
            (1366, 768),
            Some(720),
            AspectRatio::Match,
            Limits::default(),
        );
        assert_eq!(picture.size, Some((1280, 720)));
        let odd = super::picture((1366, 768), None, AspectRatio::Wide, Limits::default());
        assert_eq!(odd.crop, [1, 0, 1, 0]); // 1364 x 768 is left
        let cut = super::picture((1365, 768), None, AspectRatio::Wide, Limits::default());
        assert_eq!(cut.crop, [0, 1, 1, 1]); // 1364 x 766 is left
    }

    #[test]
    fn the_processor_gets_no_more_pixels_than_at_16_9() {
        let limit = 1280 * 720;
        let limits = Limits {
            pixels: Some(limit),
            width: None,
        };
        let picture = picture(ULTRAWIDE, Some(720), AspectRatio::Match, limits);
        let (width, height) = picture.size.unwrap();
        assert_eq!((width, height), (1480, 620));
        assert!(u64::from(width) * u64::from(height) <= limit);
        // A 16:9 picture fits exactly, so it stays as it is.
        let wide = super::picture((1920, 1080), Some(720), AspectRatio::Match, limits);
        assert_eq!(wide.size, Some((1280, 720)));
    }

    #[test]
    fn a_picture_that_is_too_wide_gets_smaller() {
        let limits = Limits {
            pixels: None,
            width: Some(4096),
        };
        // 1440p on a 32:9 screen would be 5120 wide.
        let picture = picture((5120, 1440), Some(1440), AspectRatio::Match, limits);
        assert_eq!(picture.size, Some((4096, 1152)));
        // Also when it is as big as the screen.
        let native = super::picture((5120, 1440), None, AspectRatio::Match, limits);
        assert_eq!(native.size, Some((4096, 1152)));
        // 2160p on an ultrawide screen would be 5160 wide.
        let ultrawide = super::picture(ULTRAWIDE, Some(2160), AspectRatio::Match, limits);
        assert_eq!(ultrawide.size, Some((4096, 1714)));
        // What fits stays as it is.
        let fits = super::picture((5120, 1440), Some(1440), AspectRatio::Wide, limits);
        assert_eq!(fits.size, Some((2560, 1440)));
        let screen = super::picture((2560, 1440), None, AspectRatio::Match, limits);
        assert_eq!(screen.size, None);
    }

    #[test]
    fn a_missing_screen_size_does_not_crash() {
        let picture = picture((0, 0), Some(1080), AspectRatio::Classic, Limits::default());
        assert_eq!(picture.size, Some((1080, 1080)));
    }

    #[test]
    fn a_stretched_game_gets_as_wide_as_you_see_it() {
        let stretched = |screen, height, limits| {
            let picture = picture(screen, height, AspectRatio::Stretched, limits);
            assert_eq!(picture.crop, [0; 4]); // nothing is missing
            picture.size
        };
        let none = Limits::default();
        assert_eq!(stretched((1280, 960), Some(1080), none), Some((1920, 1080)));
        assert_eq!(stretched((1280, 960), None, none), Some((1706, 960)));
        assert_eq!(stretched((1680, 1050), Some(720), none), Some((1280, 720)));
        assert_eq!(stretched((1280, 961), None, none), Some((1708, 960)));
        // The processor makes as many pixels as with any other 16:9 picture.
        let limits = Limits {
            pixels: Some(1280 * 720),
            width: Some(4096),
        };
        assert_eq!(stretched((1280, 960), Some(720), limits), Some((1280, 720)));
        // These are 16:9 or wider already.
        assert_eq!(stretched((1920, 1080), None, none), None);
        assert_eq!(stretched(ULTRAWIDE, Some(1080), none), Some((2580, 1080)));
    }
}
