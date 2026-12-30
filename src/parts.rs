//! The parts that all of Hermium's windows are made of: cards, rows and switches.
//!
//! The colors come from `style.rs`. `docs/ui-plan.md` says how the parts should look.

use crate::style;
use eframe::egui::{
    Align, Align2, CornerRadius, Frame, Id, Layout, Margin, Rect, Response, RichText, Role,
    ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};

/// The size of an on/off switch.
const SWITCH: Vec2 = vec2(40.0, 22.0);
/// Room between a row and the line above and below it.
const ROW_SPACE: f32 = 8.0;
/// With less room than this for its texts, a row puts what you change below them.
const SMALLEST_TEXT: f32 = 170.0;

/// Everything in a window that can be longer than the window, with a scroll bar next to it.
pub fn page<R>(ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> R {
    ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            let margin = Margin {
                right: 16, // room for the scroll bar
                bottom: 16,
                ..Margin::same(8)
            };
            Frame::new().inner_margin(margin).show(ui, content).inner
        })
        .inner
}

/// The name of a group of settings, above its card.
pub fn header(ui: &mut Ui, name: &str) {
    ui.add_space(12.0);
    ui.label(RichText::new(name).heading().strong());
    ui.add_space(4.0);
}

/// A box, a little lighter than the page, for things that belong together. Its rows get a line
/// between them.
pub fn card<R>(ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> R {
    let visuals = ui.visuals().clone();
    Frame::new()
        .fill(visuals.window_fill)
        .stroke(visuals.window_stroke)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(16, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 4.0;
            // Fields are as dark as the page and buttons lighter than the card, or you couldn't
            // see them here.
            let here = ui.visuals_mut();
            here.extreme_bg_color = visuals.panel_fill;
            here.widgets.inactive.weak_bg_fill = visuals.widgets.hovered.weak_bg_fill;
            content(ui)
        })
        .inner
}

/// One setting: its name, what it does in a few words, and on the right what you change it with.
/// `width` is how much room that needs. `control` gives back the part the name belongs to.
/// In a narrow window it goes under the texts.
pub fn row(
    ui: &mut Ui,
    name: &str,
    about: &str,
    width: f32,
    control: impl FnOnce(&mut Ui) -> Response,
) -> Response {
    let (control, name) = beside(ui, name, about, width, control);
    control.labelled_by(name)
}

/// A row with a button. `true` if it was clicked. A screen reader says the text of the button.
pub fn button_row(ui: &mut Ui, name: &str, about: &str, width: f32, button: &str) -> bool {
    let (button, _) = beside(ui, name, about, width, |ui| ui.button(button));
    button.clicked()
}

/// Like `row`, for something wide: it goes under the texts.
pub fn tall_row(
    ui: &mut Ui,
    name: &str,
    about: &str,
    control: impl FnOnce(&mut Ui) -> Response,
) -> Response {
    let (control, name) = below(ui, name, about, control);
    control.labelled_by(name)
}

/// A field to type one line in. Its text is in the middle, like the text of a button next to it.
pub fn field(text: &mut String, width: f32) -> TextEdit<'_> {
    TextEdit::singleline(text)
        .desired_width(width)
        .align(Align2::LEFT_CENTER)
}

/// A row with an on/off switch. If `off_because` says why it can't be used now, it is gray.
pub fn switch_row(ui: &mut Ui, name: &str, about: &str, on: &mut bool, off_because: Option<&str>) {
    row(ui, name, about, SWITCH.x, |ui| {
        ui.add_enabled_ui(off_because.is_none(), |ui| switch(ui, on, name))
            .inner
            .on_disabled_hover_text(off_because.unwrap_or_default())
    });
}

/// An on/off switch. `name` is what a screen reader says.
fn switch(ui: &mut Ui, on: &mut bool, name: &str) -> Response {
    // As high as a button to click on, though it looks smaller.
    let room = vec2(SWITCH.x, ui.spacing().interact_size.y);
    let (room, mut switch) = ui.allocate_exact_size(room, Sense::click());
    let place = Rect::from_center_size(room.center(), SWITCH);
    if switch.clicked() {
        *on = !*on;
        switch.mark_changed();
    }
    let enabled = ui.is_enabled();
    switch.widget_info(|| WidgetInfo::selected(Role::Switch, enabled, *on, name));

    let visuals = ui.visuals();
    let widget = ui.style().interact(&switch);
    let (fill, border, knob) = if *on {
        let chosen = visuals.selection;
        (chosen.bg_fill, chosen.bg_fill, chosen.stroke.color)
    } else {
        let quiet = visuals.weak_text_color();
        (visuals.panel_fill, quiet, quiet)
    };
    // With the keyboard or the mouse on it, the border is brighter.
    let border = if switch.has_focus() || switch.hovered() {
        widget.fg_stroke.color
    } else {
        border
    };
    let round = SWITCH.y / 2.0;
    let line = Stroke::new(1.0, border);
    ui.painter()
        .rect(place, round, fill, line, StrokeKind::Inside);
    let x = if *on {
        place.right() - round
    } else {
        place.left() + round
    };
    let middle = pos2(x, place.center().y);
    ui.painter().circle_filled(middle, round - 4.0, knob);
    switch
}

/// The texts of a row with `control` next to them. Also gives back which text the name is.
fn beside<R>(
    ui: &mut Ui,
    name: &str,
    about: &str,
    width: f32,
    control: impl FnOnce(&mut Ui) -> R,
) -> (R, Id) {
    let gap = 16.0;
    if ui.available_width() < width + gap + SMALLEST_TEXT {
        return below(ui, name, about, control);
    }
    line(ui);
    let all = ui.available_rect_before_wrap();
    let mut texts = all;
    texts.set_width(all.width() - width - gap);
    let texts = ui.scope_builder(UiBuilder::new().max_rect(texts), |ui| {
        describe(ui, name, about)
    });

    // The control goes in the middle of the height that the texts took.
    let mut place = texts.response.rect;
    place.set_height(place.height().max(ui.spacing().interact_size.y));
    place.set_right(all.right());
    place.set_left(all.right() - width);
    let layout = Layout::right_to_left(Align::Center);
    let builder = UiBuilder::new().max_rect(place).layout(layout);
    let control = ui.scope_builder(builder, |ui| {
        ui.set_min_height(place.height()); // so the next row starts below both
        control(ui)
    });
    ui.add_space(ROW_SPACE);
    (control.inner, texts.inner)
}

/// Like `beside`, with `control` under the texts.
fn below<R>(ui: &mut Ui, name: &str, about: &str, control: impl FnOnce(&mut Ui) -> R) -> (R, Id) {
    line(ui);
    let name = describe(ui, name, about);
    ui.add_space(2.0);
    let control = ui.horizontal_wrapped(control).inner;
    ui.add_space(ROW_SPACE);
    (control, name)
}

/// The name of a setting, with what it does under it. Gives back which text the name is, so a
/// screen reader can say it.
fn describe(ui: &mut Ui, name: &str, about: &str) -> Id {
    ui.spacing_mut().item_spacing.y = 2.0;
    let name = ui.label(style::thick(name)).id;
    if !about.is_empty() {
        ui.label(RichText::new(about).small().weak());
    }
    name
}

/// The line between two rows of a card. The first row has none above it.
fn line(ui: &mut Ui) {
    if ui.min_rect().height() > 0.0 {
        ui.painter().hline(
            ui.max_rect().x_range(),
            ui.next_widget_position().y,
            ui.visuals().window_stroke,
        );
    }
    ui.add_space(ROW_SPACE);
}
