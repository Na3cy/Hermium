//! How Hermium's windows and popups look. They all use this file, so a change here changes them all.
//!
//! The colors come from `docs/ui-plan.md`. Every color has a role, like "the main button".

use crate::settings::Look;
use eframe::egui::{
    Button, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId,
    RichText, Stroke, Style, TextStyle, Theme, ThemePreference, Ui, Visuals, vec2,
};
use std::path::Path;
use std::sync::Arc;

/// The letters of Windows itself, which are easier to read than the thin ones of egui. They are on
/// every PC, so Hermium doesn't have to bring them. The popups use them too.
const LETTERS: &str = "segoeui.ttf";
/// The same letters, a bit thicker.
const THICK_LETTERS: &str = "seguisb.ttf";

/// The roundness of every button and field.
const CORNERS: CornerRadius = CornerRadius::same(6);

/// One color for every role.
pub struct Colors {
    /// The page behind everything.
    pub background: Color32,
    /// Buttons, fields and menus, a little lighter than the background.
    pub card: Color32,
    /// What the mouse is on, a little lighter again.
    pub raised: Color32,
    /// Borders and dividers.
    pub line: Color32,
    pub text: Color32,
    /// Hints and descriptions.
    pub quiet_text: Color32,
    /// The main button and what is chosen. Used sparingly, so it stands out.
    pub accent: Color32,
    pub text_on_accent: Color32,
    /// Deleting, and problems.
    pub danger: Color32,
    /// Something worked, like "Clip saved".
    pub success: Color32,
}

/// Space gray and wing green.
const GRAY: Colors = Colors {
    background: Color32::from_rgb(0x18, 0x18, 0x1A),
    card: Color32::from_rgb(0x23, 0x23, 0x25),
    raised: Color32::from_rgb(0x30, 0x30, 0x33),
    line: Color32::from_rgb(0x47, 0x47, 0x4A),
    text: Color32::from_rgb(0xF5, 0xF5, 0xF7),
    quiet_text: Color32::from_rgb(0xB5, 0xB5, 0xBA),
    accent: Color32::from_rgb(0x1F, 0xC2, 0x8E),
    text_on_accent: Color32::from_rgb(0x04, 0x21, 0x1A),
    danger: Color32::from_rgb(0xFF, 0x94, 0x89),
    success: Color32::from_rgb(0x1F, 0xC2, 0x8E),
};

/// Ink blue and wing green.
const INK: Colors = Colors {
    background: Color32::from_rgb(0x16, 0x20, 0x3A),
    card: Color32::from_rgb(0x20, 0x2C, 0x4B),
    raised: Color32::from_rgb(0x2D, 0x3B, 0x61),
    line: Color32::from_rgb(0x40, 0x50, 0x7A),
    text: Color32::from_rgb(0xF1, 0xF4, 0xFA),
    quiet_text: Color32::from_rgb(0xB0, 0xBC, 0xD6),
    accent: Color32::from_rgb(0x1F, 0xC2, 0x8E),
    text_on_accent: Color32::from_rgb(0x06, 0x23, 0x1A),
    danger: Color32::from_rgb(0xFF, 0x90, 0x86),
    success: Color32::from_rgb(0x1F, 0xC2, 0x8E),
};

/// Deep pine and white wing.
const PINE: Colors = Colors {
    background: Color32::from_rgb(0x0E, 0x30, 0x29),
    card: Color32::from_rgb(0x16, 0x40, 0x37),
    raised: Color32::from_rgb(0x20, 0x52, 0x47),
    line: Color32::from_rgb(0x34, 0x70, 0x60),
    text: Color32::from_rgb(0xF2, 0xF8, 0xF5),
    quiet_text: Color32::from_rgb(0xAC, 0xCC, 0xC1),
    accent: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    text_on_accent: Color32::from_rgb(0x0E, 0x30, 0x29),
    danger: Color32::from_rgb(0xFF, 0xA1, 0x95),
    success: Color32::from_rgb(0x5B, 0xE0, 0xB1),
};

/// Plum and honey.
const PLUM: Colors = Colors {
    background: Color32::from_rgb(0x23, 0x1B, 0x2C),
    card: Color32::from_rgb(0x2F, 0x25, 0x39),
    raised: Color32::from_rgb(0x3E, 0x32, 0x4B),
    line: Color32::from_rgb(0x54, 0x46, 0x63),
    text: Color32::from_rgb(0xF8, 0xF3, 0xFA),
    quiet_text: Color32::from_rgb(0xC1, 0xB4, 0xCD),
    accent: Color32::from_rgb(0xF5, 0xB9, 0x4F),
    text_on_accent: Color32::from_rgb(0x2A, 0x1C, 0x05),
    danger: Color32::from_rgb(0xFF, 0x95, 0x95),
    success: Color32::from_rgb(0x52, 0xD3, 0xA2),
};

/// The colors of this look.
pub fn colors(look: Look) -> &'static Colors {
    match look {
        Look::Gray => &GRAY,
        Look::Ink => &INK,
        Look::Pine => &PINE,
        Look::Plum => &PLUM,
    }
}

/// Gives a window this look, also if Windows is in light mode. Call it before drawing anything
/// else. It does nothing if the window already has it.
pub fn apply(ui: &mut Ui, look: Look) {
    let colors = colors(look);
    if ui.visuals().panel_fill == colors.background {
        return;
    }
    let window = ui.ctx();
    window.set_theme(ThemePreference::Dark);
    window.style_mut_of(Theme::Dark, |style| {
        style.visuals = colors.visuals();
        sizes(style);
    });
    // The lines above only count from the next drawing on.
    let style = ui.style_mut();
    style.visuals = colors.visuals();
    sizes(style);
}

/// Gives a window its letters. Call it once, before drawing anything. If Windows doesn't have the
/// files, the letters of egui stay.
pub fn load_letters(window: &Context) {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    window.set_fonts(letters(&Path::new(&windows).join("Fonts")));
}

/// The letters from this folder, in front of the ones of egui. Those still help out with signs that
/// the others don't have.
fn letters(folder: &Path) -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let usual = fonts.families.get(&FontFamily::Proportional).cloned();
    let usual = usual.unwrap_or_default();
    for (family, file) in [
        (FontFamily::Proportional, LETTERS),
        (thick_family(), THICK_LETTERS),
    ] {
        let mut names = usual.clone();
        if let Ok(font) = std::fs::read(folder.join(file)) {
            let font = Arc::new(FontData::from_owned(font));
            fonts.font_data.insert(file.to_string(), font);
            names.insert(0, file.to_string());
        }
        fonts.families.insert(family, names);
    }
    fonts
}

/// What egui calls the thicker letters.
fn thick_family() -> FontFamily {
    FontFamily::Name("thick".into())
}

/// A text in thicker letters, for the name of something.
pub fn thick(text: &str) -> RichText {
    RichText::new(text).strong().family(thick_family())
}

/// The thicker letters, for text that isn't drawn with `thick`.
pub fn thick_font(size: f32) -> FontId {
    FontId::new(size, thick_family())
}

/// How big texts and buttons are.
fn sizes(style: &mut Style) {
    for (text, size, family) in [
        (TextStyle::Heading, 18.0, thick_family()),
        (TextStyle::Body, 14.0, FontFamily::Proportional),
        (TextStyle::Button, 14.0, FontFamily::Proportional),
        (TextStyle::Small, 13.0, FontFamily::Proportional), // hints and descriptions
    ] {
        style.text_styles.insert(text, FontId::new(size, family));
    }
    style.spacing.button_padding = vec2(12.0, 4.0);
    style.spacing.interact_size.y = 32.0; // the height of buttons and fields
}

/// The button for what you most likely want to do. At most one per window.
pub fn main_button(ui: &Ui, text: &str) -> Button<'static> {
    let chosen = ui.visuals().selection; // the accent and the text on it, see `Colors::visuals`
    Button::new(RichText::new(text).color(chosen.stroke.color)).fill(chosen.bg_fill)
}

/// The text of a button that takes something away.
pub fn danger(ui: &Ui, text: &str) -> RichText {
    RichText::new(text).color(ui.visuals().error_fg_color)
}

impl Colors {
    /// The colors the way egui, which draws our windows, wants them.
    fn visuals(&self) -> Visuals {
        let mut visuals = Visuals::dark();
        visuals.panel_fill = self.background;
        visuals.window_fill = self.card;
        visuals.window_stroke = Stroke::new(1.0, self.line);
        visuals.extreme_bg_color = self.card; // text fields and the empty part of a progress bar
        visuals.faint_bg_color = self.card;
        visuals.weak_text_color = Some(self.quiet_text);
        visuals.hyperlink_color = self.accent;
        visuals.warn_fg_color = self.danger;
        visuals.error_fg_color = self.danger;
        visuals.selection.bg_fill = self.accent;
        visuals.selection.stroke = Stroke::new(1.0, self.text_on_accent);

        let widgets = &mut visuals.widgets;
        for (widget, fill, border) in [
            (&mut widgets.noninteractive, self.background, self.line),
            (&mut widgets.inactive, self.card, self.line),
            (&mut widgets.hovered, self.raised, self.quiet_text),
            (&mut widgets.active, self.raised, self.accent),
            (&mut widgets.open, self.raised, self.line),
        ] {
            widget.bg_fill = fill;
            widget.weak_bg_fill = fill;
            widget.bg_stroke = Stroke::new(1.0, border);
            widget.fg_stroke = Stroke::new(1.0, self.text);
            widget.corner_radius = CORNERS;
        }
        visuals.widgets.inactive.bg_fill = self.raised; // or you hardly see the line of a slider
        visuals
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How bright a color looks, from 0 (black) to 1 (white). The formula is from the WCAG, the
    /// rules for readable websites.
    fn brightness(color: Color32) -> f64 {
        let part = |value: u8| {
            let value = f64::from(value) / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * part(color.r()) + 0.7152 * part(color.g()) + 0.0722 * part(color.b())
    }

    #[test]
    fn a_pc_without_the_letters_of_windows_keeps_the_ones_of_egui() {
        let fonts = letters(Path::new("C:\\no such folder"));
        for family in [FontFamily::Proportional, thick_family()] {
            let names = &fonts.families[&family];
            assert!(fonts.font_data.contains_key(&names[0])); // or there would be no text at all
            assert!(names.iter().all(|name| fonts.font_data.contains_key(name)));
        }
        let fonts = letters(Path::new("C:\\Windows\\Fonts"));
        assert_eq!(fonts.families[&FontFamily::Proportional][0], LETTERS);
        assert_eq!(fonts.families[&thick_family()][0], THICK_LETTERS);
    }

    #[test]
    fn all_text_is_easy_to_read() {
        for (text, behind) in [GRAY, INK, PINE, PLUM].iter().flat_map(|look| {
            [
                (look.text, look.background),
                (look.text, look.card),
                (look.text, look.raised),
                (look.quiet_text, look.background),
                (look.quiet_text, look.card),
                (look.text_on_accent, look.accent),
                (look.accent, look.card), // the icon of a popup, and the next one
                (look.success, look.card),
                (look.danger, look.background),
                (look.danger, look.card),
                (look.danger, look.raised),
            ]
        }) {
            let (one, two) = (brightness(text) + 0.05, brightness(behind) + 0.05);
            let contrast = one.max(two) / one.min(two);
            assert!(contrast >= 4.5, "{text:?} on {behind:?}: {contrast:.1}");
        }
    }
}
