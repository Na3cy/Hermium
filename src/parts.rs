//! The parts that all of Hermium's windows are made of: cards, rows and switches.
//!
//! The colors come from `style.rs`. `docs/ui-plan.md` says how the parts should look.

use crate::icons::Icon;
use crate::style;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, Frame, Id, Layout, Margin, Rect,
    Response, RichText, Role, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, TextStyle, Ui,
    UiBuilder, Vec2, Widget, WidgetInfo, pos2, vec2,
};

/// The size of an on/off switch.
const SWITCH: Vec2 = vec2(40.0, 22.0);
/// Room above and below every row of a card.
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
            let content = Frame::new().inner_margin(margin).show(ui, content).inner;
            scroll_to_focus(ui);
            content
        })
        .inner
}

/// Someone who goes through a page with the Tab key must see where they are.
fn scroll_to_focus(ui: &Ui) {
    let focus = ui.memory(egui::Memory::focused);
    let Some(focus) = focus.and_then(|id| ui.ctx().read_response(id)) else {
        return;
    };
    // Something you can see outside of the page, like the Save button, isn't part of it.
    let seen = focus.interact_rect;
    let elsewhere = seen.is_positive() && !ui.clip_rect().intersects(seen);
    if focus.gained_focus() && !elsewhere {
        ui.scroll_to_rect(focus.rect, None);
    }
}

/// The top of a page: its icon, its name, and what it is for.
pub fn title(ui: &mut Ui, icon: Icon, name: &str, about: &str) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        // As high as the name, so the icon is next to its middle.
        let line = ui.fonts_mut(|fonts| fonts.row_height(&style::thick_font(22.0)));
        let (room, _) = ui.allocate_exact_size(vec2(22.0, line), Sense::hover());
        let place = Rect::from_center_size(room.center(), Vec2::splat(22.0));
        icon.draw(ui.painter(), place, ui.visuals().selection.bg_fill);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(style::thick(name).size(22.0));
            ui.label(RichText::new(about).weak());
        });
    });
    ui.add_space(4.0);
}

/// One page in the list on the left of a window. `chosen` is the page you are on.
pub fn list_item(ui: &mut Ui, icon: Icon, name: &str, chosen: bool) -> Response {
    let size = vec2(ui.available_width(), 40.0);
    let (place, item) = ui.allocate_exact_size(size, Sense::click());
    item.widget_info(|| WidgetInfo::selected(Role::Tab, true, chosen, name));

    let visuals = ui.visuals();
    let (back, icon_color, text) = if chosen {
        let accent = visuals.selection.bg_fill;
        (
            visuals.widgets.hovered.bg_fill,
            accent,
            visuals.text_color(),
        )
    } else {
        let quiet = visuals.weak_text_color();
        (Color32::TRANSPARENT, quiet, quiet)
    };
    let (border, text) = if item.has_focus() || item.hovered() {
        (visuals.window_stroke, visuals.text_color())
    } else {
        (Stroke::NONE, text)
    };
    let painter = ui.painter();
    painter.rect(place, 6.0, back, border, StrokeKind::Inside);
    let middle = pos2(place.left() + 21.0, place.center().y);
    let square = Rect::from_center_size(middle, Vec2::splat(18.0));
    icon.draw(painter, square, icon_color);
    let font = style::thick_font(14.0);
    let left = pos2(place.left() + 42.0, place.center().y);
    painter.text(left, Align2::LEFT_CENTER, name, font, text);
    item
}

/// The name of a card, above it.
pub fn header(ui: &mut Ui, name: &str) {
    ui.add_space(12.0);
    ui.label(style::thick(name).size(16.0));
    ui.add_space(4.0);
}

/// A box, a little lighter than the page, for things that belong together. It has no border and no
/// lines between its rows: the color and the space are enough, and the window looks calmer.
pub fn card<R>(ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> R {
    let visuals = ui.visuals().clone();
    Frame::new()
        .fill(visuals.window_fill)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(16, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 4.0;
            on_card(ui);
            content(ui)
        })
        .inner
}

/// Call this before drawing on a card that you don't make with `card`. Fields get as dark as the
/// page and buttons lighter than the card, or you couldn't see them there. So buttons don't need a
/// border, and only what you can type in has one.
pub fn on_card(ui: &mut Ui) {
    let visuals = ui.visuals_mut();
    visuals.extreme_bg_color = visuals.panel_fill;
    visuals.widgets.inactive.weak_bg_fill = visuals.widgets.hovered.weak_bg_fill;
    visuals.widgets.inactive.bg_stroke = Stroke::NONE;
}

/// One setting: its name, what it does in a few words, and on the right what you change it with.
/// `width` is how much room that needs. `control` gives back the part the name belongs to.
/// In a narrow window it goes under the texts.
pub fn row(
    ui: &mut Ui,
    name: &str,
    about: impl Into<RichText>,
    width: f32,
    control: impl FnOnce(&mut Ui) -> Response,
) -> Response {
    let (control, name) = beside(ui, name, about, width, control);
    control.labelled_by(name)
}

/// A row with a button. `true` if it was clicked. A screen reader says the text of the button.
pub fn button_row(
    ui: &mut Ui,
    name: &str,
    about: impl Into<RichText>,
    width: f32,
    button: &str,
) -> bool {
    let (button, _) = beside(ui, name, about, width, |ui| ui.button(button));
    button.clicked()
}

/// For more than one thing in a row, in the order you read them. A row itself starts on the right.
pub fn left_to_right<R>(ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> R {
    ui.with_layout(Layout::left_to_right(Align::Center), content)
        .inner
}

/// A small button with only an icon. `name` says what it does, when the mouse is on it and to a
/// screen reader.
pub fn icon_button(ui: &mut Ui, icon: Icon, name: &str) -> Response {
    let quiet = ui.visuals().weak_text_color();
    button_with_icon(ui, (icon, quiet), ("", quiet), name).on_hover_text(name)
}

/// The same with a text next to the icon, if there is `room` for it. `about` says more, when the mouse
/// is on it.
pub fn text_and_icon_button(
    ui: &mut Ui,
    icon: Icon,
    text: &str,
    room: bool,
    about: &str,
) -> Response {
    let quiet = ui.visuals().weak_text_color();
    let shown = if room { text } else { "" };
    button_with_icon(ui, (icon, quiet), (shown, quiet), text).on_hover_text(about)
}

/// For places with many buttons, like the cards in **My clips**. It has no box until the mouse or the
/// keyboard is on it, so the color of its icon and its bright text show that you can click it.
pub fn calm_button(ui: &mut Ui, icon: Icon, text: &str, about: &str) -> Response {
    let (accent, bright) = (ui.visuals().selection.bg_fill, ui.visuals().text_color());
    let button = button_with_icon(ui, (icon, accent), (text, bright), text);
    button
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(about)
}

/// The colors are the ones without the mouse on it.
fn button_with_icon(
    ui: &mut Ui,
    (icon, icon_color): (Icon, Color32),
    (text, text_color): (&str, Color32),
    name: &str,
) -> Response {
    let height = ui.spacing().interact_size.y;
    let font = TextStyle::Button.resolve(ui.style());
    let text = (ui.painter()).layout_no_wrap(text.to_string(), font, Color32::PLACEHOLDER);
    // The icon is in the middle of a square. The text comes right after that square.
    let width = if text.is_empty() {
        height
    } else {
        height + text.size().x + 10.0
    };
    let (place, button) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let enabled = ui.is_enabled();
    button.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, name));
    let visuals = ui.visuals();
    let (icon_color, text_color) = if button.hovered() || button.has_focus() {
        let raised = visuals.widgets.hovered;
        ui.painter().rect(
            place,
            raised.corner_radius,
            raised.weak_bg_fill,
            raised.bg_stroke,
            StrokeKind::Inside,
        );
        (visuals.text_color(), visuals.text_color())
    } else {
        (icon_color, text_color)
    };
    let middle = place.left_center() + vec2(height / 2.0, 0.0);
    let square = Rect::from_center_size(middle, Vec2::splat(16.0));
    icon.draw(ui.painter(), square, icon_color);
    let words = place.left_center() + vec2(height, -text.size().y / 2.0);
    ui.painter().galley(words, text, text_color);
    button
}

/// Like `row`, for something wide: it goes under the texts.
pub fn tall_row(
    ui: &mut Ui,
    name: &str,
    about: impl Into<RichText>,
    control: impl FnOnce(&mut Ui) -> Response,
) -> Response {
    let (control, name) = below(ui, name, about, control);
    control.labelled_by(name)
}

/// A field to type one line in. Its text is in the middle, like the text of a button next to it.
pub fn field(text: &mut String, width: f32) -> Field<'_> {
    let field = TextEdit::singleline(text).desired_width(width);
    Field(field.align(Align2::LEFT_CENTER))
}

/// A field to type more than one line in, as wide as there is room for.
pub fn big_field(text: &mut String, rows: usize) -> Field<'_> {
    let field = TextEdit::multiline(text).desired_rows(rows);
    Field(field.desired_width(f32::INFINITY))
}

/// A field to type in. The one you are typing in has a border in the accent color.
pub struct Field<'a>(TextEdit<'a>);

impl Field<'_> {
    /// Gray text for when the field is empty.
    pub fn hint_text(self, hint: &'static str) -> Self {
        Self(self.0.hint_text(hint))
    }
}

impl Widget for Field<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let field = ui.add(self.0);
        let visuals = ui.visuals();
        let border = if field.has_focus() {
            // egui's own border has the color of the text on the accent, which is hard to see.
            Stroke::new(2.0, visuals.selection.bg_fill)
        } else if field.hovered() {
            visuals.widgets.hovered.bg_stroke
        } else {
            visuals.window_stroke // on a card, egui draws none
        };
        let corners = visuals.widgets.active.corner_radius;
        ui.painter()
            .rect_stroke(field.rect, corners, border, StrokeKind::Inside);
        field
    }
}

/// A box to tick, green when it is on. `true` if it was changed.
pub fn checkbox(ui: &mut Ui, on: &mut bool, name: &str) -> bool {
    ui.scope(|ui| {
        ui.spacing_mut().icon_width = 18.0;
        let visuals = ui.visuals_mut();
        visuals.override_text_color = Some(visuals.text_color());
        if *on {
            let accent = visuals.selection;
            let widgets = &mut visuals.widgets;
            for widget in [
                &mut widgets.inactive,
                &mut widgets.hovered,
                &mut widgets.active,
            ] {
                widget.bg_fill = accent.bg_fill;
                widget.fg_stroke = Stroke::new(2.0, accent.stroke.color);
            }
        }
        ui.checkbox(on, name).changed()
    })
    .inner
}

/// A row with an on/off switch. If `off_because` says why it can't be used now, it is gray.
pub fn switch_row(
    ui: &mut Ui,
    name: &str,
    about: impl Into<RichText>,
    on: &mut bool,
    off_because: Option<&str>,
) {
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
pub fn beside<R>(
    ui: &mut Ui,
    name: &str,
    about: impl Into<RichText>,
    width: f32,
    control: impl FnOnce(&mut Ui) -> R,
) -> (R, Id) {
    let gap = 16.0;
    if ui.available_width() < width + gap + SMALLEST_TEXT {
        return below(ui, name, about, control);
    }
    ui.add_space(ROW_SPACE);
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
fn below<R>(
    ui: &mut Ui,
    name: &str,
    about: impl Into<RichText>,
    control: impl FnOnce(&mut Ui) -> R,
) -> (R, Id) {
    ui.add_space(ROW_SPACE);
    let name = describe(ui, name, about);
    ui.add_space(2.0);
    let control = ui.horizontal_wrapped(control).inner;
    ui.add_space(ROW_SPACE);
    (control, name)
}

/// The name of a setting, with what it does under it. Gives back which text the name is, so a
/// screen reader can say it.
fn describe(ui: &mut Ui, name: &str, about: impl Into<RichText>) -> Id {
    ui.spacing_mut().item_spacing.y = 2.0;
    let about = about.into();
    if about.is_empty() {
        // Only one line, so it goes in the middle, next to what is on the right.
        let line = ui.text_style_height(&TextStyle::Body);
        ui.add_space((ui.spacing().interact_size.y - line) / 2.0);
    }
    let name = ui.label(style::thick(name)).id;
    if !about.is_empty() {
        ui.label(about.small().weak());
    }
    name
}
