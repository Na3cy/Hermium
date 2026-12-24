//! How Hermium's windows look. Every window uses this file, so a change here changes them all.
//!
//! The colors come from `docs/ui-plan.md`. Every color has a role, like "the main button".

use eframe::egui::{
    Button, Color32, CornerRadius, RichText, Stroke, Theme, ThemePreference, Ui, Visuals,
};

/// The roundness of every button and field.
const CORNERS: CornerRadius = CornerRadius::same(6);

/// One color for every role.
struct Look {
    /// The page behind everything.
    background: Color32,
    /// Buttons, fields and menus, a little lighter than the background.
    card: Color32,
    /// What the mouse is on, a little lighter again.
    raised: Color32,
    /// Borders and dividers.
    line: Color32,
    text: Color32,
    /// Hints and descriptions.
    quiet_text: Color32,
    /// The main button and what is chosen. Used sparingly, so it stands out.
    accent: Color32,
    text_on_accent: Color32,
    /// Deleting, and problems.
    danger: Color32,
}

/// Ink blue and wing green.
const LOOK: Look = Look {
    background: Color32::from_rgb(0x16, 0x20, 0x3A),
    card: Color32::from_rgb(0x20, 0x2C, 0x4B),
    raised: Color32::from_rgb(0x2D, 0x3B, 0x61),
    line: Color32::from_rgb(0x40, 0x50, 0x7A),
    text: Color32::from_rgb(0xF1, 0xF4, 0xFA),
    quiet_text: Color32::from_rgb(0xB0, 0xBC, 0xD6),
    accent: Color32::from_rgb(0x1F, 0xC2, 0x8E),
    text_on_accent: Color32::from_rgb(0x06, 0x23, 0x1A),
    danger: Color32::from_rgb(0xFF, 0x90, 0x86),
};

/// Gives a window Hermium's look, also if Windows is in light mode. Call it before the first
/// drawing.
pub fn apply(ui: &mut Ui) {
    let window = ui.ctx();
    window.set_theme(ThemePreference::Dark);
    window.set_visuals_of(Theme::Dark, LOOK.visuals());
    *ui.visuals_mut() = LOOK.visuals(); // the line above only counts from the next drawing on
}

/// The button for what you most likely want to do. At most one per window.
pub fn main_button(text: &str) -> Button<'static> {
    Button::new(RichText::new(text).color(LOOK.text_on_accent)).fill(LOOK.accent)
}

/// The text of a button that takes something away.
pub fn danger(text: &str) -> RichText {
    RichText::new(text).color(LOOK.danger)
}

impl Look {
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
    fn all_text_is_easy_to_read() {
        let look = LOOK;
        for (text, behind) in [
            (look.text, look.background),
            (look.text, look.card),
            (look.text, look.raised),
            (look.quiet_text, look.background),
            (look.quiet_text, look.card),
            (look.text_on_accent, look.accent),
            (look.danger, look.background),
            (look.danger, look.card),
            (look.danger, look.raised),
        ] {
            let (one, two) = (brightness(text) + 0.05, brightness(behind) + 0.05);
            let contrast = one.max(two) / one.min(two);
            assert!(contrast >= 4.5, "{text:?} on {behind:?}: {contrast:.1}");
        }
    }
}
