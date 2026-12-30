//! Shared interface components built on the design tokens.

use crate::{icons::Icon, theme};
use eframe::egui::{self, Color32, FontId, Margin, Response, RichText, Sense, Stroke, Ui, Vec2};

/// Semibold text used for titles and strong labels.
#[must_use]
pub fn strong(text: impl Into<String>) -> RichText {
    RichText::new(text).family(theme::strong_family())
}

/// Medium text used for form labels and secondary emphasis.
#[must_use]
pub fn medium(text: impl Into<String>) -> RichText {
    RichText::new(text).family(theme::medium_family())
}

/// Visual weight of a square control.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PillKind {
    /// Mint primary action.
    Primary,
    /// Red destructive action.
    Danger,
    /// Neutral outlined action.
    Secondary,
    /// Text-only action without a resting container.
    Ghost,
    /// Text-only destructive action.
    GhostDanger,
}

/// A flat square control with optional leading icon.
pub struct Pill<'a> {
    icon: Option<Icon>,
    label: &'a str,
    accessible_label: Option<&'a str>,
    kind: PillKind,
    enabled: bool,
    min_width: f32,
    height: f32,
}

impl<'a> Pill<'a> {
    #[must_use]
    pub fn new(label: &'a str, kind: PillKind) -> Self {
        Self {
            icon: None,
            label,
            accessible_label: None,
            kind,
            enabled: true,
            min_width: 0.0,
            height: theme::CONTROL_HEIGHT,
        }
    }

    #[must_use]
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Configures an icon-only control with a 44 px square pointer target.
    #[must_use]
    pub fn icon_only(mut self, icon: Icon, label: &'a str) -> Self {
        self.icon = Some(icon);
        self.accessible_label = Some(label);
        self.min_width = theme::PILL_TARGET_HEIGHT;
        self
    }

    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    #[must_use]
    pub fn min_width(mut self, width: f32) -> Self {
        self.min_width = width;
        self
    }

    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = height.clamp(theme::COMPACT_CONTROL_HEIGHT, theme::PILL_TARGET_HEIGHT);
        self
    }

    fn is_icon_only(&self) -> bool {
        self.accessible_label.is_some() && self.label.is_empty()
    }

    /// Computes the footprint this pill will occupy without drawing it.
    #[must_use]
    pub fn measure(&self, ui: &Ui) -> f32 {
        if self.is_icon_only() {
            return self.min_width.max(theme::PILL_TARGET_HEIGHT);
        }
        let font = FontId::new(theme::LABEL_SIZE, theme::medium_family());
        let galley = ui
            .painter()
            .layout_no_wrap(self.label.to_owned(), font, theme::INK);
        let pad = match self.kind {
            PillKind::Primary | PillKind::Danger => 17.0,
            PillKind::Secondary => 15.0,
            PillKind::Ghost | PillKind::GhostDanger => 10.0,
        };
        let icon_w = if self.icon.is_some() {
            theme::ICON_SIZE + 7.0
        } else {
            0.0
        };
        (galley.size().x + icon_w + pad * 2.0).max(self.min_width)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one paint routine keeps every pill state consistent"
    )]
    pub fn show(self, ui: &mut Ui) -> Response {
        let enabled = self.enabled && ui.is_enabled();
        let font = FontId::new(theme::LABEL_SIZE, theme::medium_family());
        let base_text = match self.kind {
            PillKind::Primary | PillKind::Danger => theme::ON_ACCENT,
            PillKind::Secondary | PillKind::Ghost => theme::INK,
            PillKind::GhostDanger => theme::DANGER,
        };
        let text_color = if enabled {
            base_text
        } else {
            base_text.gamma_multiply(0.65)
        };
        let icon_only = self.is_icon_only();
        let pad = match self.kind {
            PillKind::Primary | PillKind::Danger => 17.0,
            PillKind::Secondary => 15.0,
            PillKind::Ghost | PillKind::GhostDanger => 10.0,
        };
        let galley = (!icon_only).then(|| {
            ui.painter()
                .layout_no_wrap(self.label.to_owned(), font, text_color)
        });
        let galley_width = galley.as_ref().map_or(0.0, |galley| galley.size().x);
        let icon_size = theme::ICON_SIZE;
        let icon_w = if self.icon.is_some() && !icon_only {
            icon_size + 7.0
        } else {
            0.0
        };
        let width = if icon_only {
            self.min_width.max(theme::PILL_TARGET_HEIGHT)
        } else {
            (galley_width + icon_w + pad * 2.0).max(self.min_width)
        };
        let sense = if enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let target_height = self.height.max(theme::PILL_TARGET_HEIGHT);
        let (target_rect, response) =
            ui.allocate_exact_size(Vec2::new(width, target_height), sense);
        let visual_size = if icon_only {
            Vec2::splat(self.height)
        } else {
            Vec2::new(width, self.height)
        };
        let rect = egui::Rect::from_center_size(target_rect.center(), visual_size);
        if ui.is_rect_visible(rect) {
            let hovered = enabled && response.hovered();
            let pressed = enabled && response.is_pointer_button_down_on();
            let t = ui
                .ctx()
                .animate_bool_with_time(response.id.with("hover"), hovered, 0.12);
            let (fill, stroke_color, stroke_width) = match self.kind {
                PillKind::Primary => {
                    let target = if pressed {
                        theme::ACCENT_PRESSED
                    } else {
                        theme::ACCENT_HOVER
                    };
                    let t = if pressed { 1.0 } else { t };
                    if enabled {
                        (
                            theme::ACCENT.lerp_to_gamma(target, t),
                            Color32::TRANSPARENT,
                            0.0,
                        )
                    } else {
                        (
                            theme::ACCENT.gamma_multiply(0.55),
                            Color32::TRANSPARENT,
                            0.0,
                        )
                    }
                }
                PillKind::Danger => {
                    let target = if pressed {
                        theme::DANGER
                    } else {
                        theme::DANGER_HOVER
                    };
                    if enabled {
                        (
                            theme::DANGER.lerp_to_gamma(target, t),
                            Color32::TRANSPARENT,
                            0.0,
                        )
                    } else {
                        (
                            theme::DANGER.gamma_multiply(0.55),
                            Color32::TRANSPARENT,
                            0.0,
                        )
                    }
                }
                PillKind::Secondary => {
                    if enabled {
                        if pressed {
                            (theme::ACCENT_SOFT_PRESSED, theme::FOCUS, 1.0)
                        } else {
                            (
                                theme::SURFACE.lerp_to_gamma(theme::SURFACE_HOVER, t),
                                theme::BORDER.lerp_to_gamma(theme::BORDER_STRONG, t),
                                1.0,
                            )
                        }
                    } else {
                        (theme::SURFACE, theme::BORDER.gamma_multiply(0.6), 1.0)
                    }
                }
                PillKind::Ghost | PillKind::GhostDanger => {
                    if enabled {
                        if pressed {
                            match self.kind {
                                PillKind::GhostDanger => (theme::DANGER_SOFT, theme::DANGER, 1.0),
                                _ => (theme::ACCENT_SOFT_PRESSED, Color32::TRANSPARENT, 0.0),
                            }
                        } else {
                            let tint = match self.kind {
                                PillKind::GhostDanger => theme::DANGER_SOFT,
                                _ => theme::ACCENT_SOFT,
                            };
                            (tint.gamma_multiply(t), Color32::TRANSPARENT, 0.0)
                        }
                    } else {
                        (Color32::TRANSPARENT, Color32::TRANSPARENT, 0.0)
                    }
                }
            };
            let painter = ui.painter();
            let radius: egui::CornerRadius = theme::RADIUS_CONTROL.into();
            painter.rect_filled(rect, radius, fill);
            if stroke_width > 0.0 {
                painter.rect_stroke(
                    rect,
                    radius,
                    Stroke::new(stroke_width, stroke_color),
                    egui::StrokeKind::Inside,
                );
            }
            if response.has_focus() {
                focus_ring(ui, rect, theme::FOCUS);
            }
            let icon_color = if enabled {
                match self.kind {
                    PillKind::Primary | PillKind::Danger => theme::ON_ACCENT,
                    PillKind::GhostDanger => theme::DANGER,
                    PillKind::Secondary | PillKind::Ghost => theme::INK_MUTED,
                }
            } else {
                text_color
            };
            if icon_only {
                if let Some(icon) = self.icon {
                    let icon_rect =
                        egui::Rect::from_center_size(rect.center(), Vec2::splat(icon_size));
                    crate::icons::paint(painter, icon_rect, icon, icon_color);
                }
            } else {
                let content_width = icon_w + galley_width;
                let start_x = rect.center().x - content_width / 2.0;
                if let Some(icon) = self.icon {
                    let icon_rect = egui::Rect::from_center_size(
                        egui::pos2(start_x + icon_size / 2.0, rect.center().y),
                        Vec2::splat(icon_size),
                    );
                    crate::icons::paint(painter, icon_rect, icon, icon_color);
                }
                if let Some(galley) = galley {
                    painter.galley(
                        egui::pos2(start_x + icon_w, rect.center().y - galley.size().y / 2.0),
                        galley,
                        text_color,
                    );
                }
            }
        }
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                enabled,
                self.accessible_label.unwrap_or(self.label).to_owned(),
            )
        });
        response
    }
}

/// Content card at rest: flat surface plane with a hairline border.
pub fn card_frame() -> egui::Frame {
    egui::Frame::NONE
        .fill(theme::SURFACE)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .corner_radius(theme::RADIUS_CARD)
        .inner_margin(Margin::same(18))
}

/// Foreground content card used for the banner and focused surfaces.
pub fn raised_frame() -> egui::Frame {
    egui::Frame::NONE
        .fill(theme::SURFACE)
        .stroke(Stroke::new(1.0, theme::BORDER_STRONG))
        .corner_radius(theme::RADIUS_CARD)
        .inner_margin(Margin::same(18))
}

/// Filled square with a centered icon, used for state marks.
pub fn icon_tile(ui: &mut Ui, icon: Icon, background: Color32, foreground: Color32, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter().rect_filled(rect, 0, background);
    crate::icons::paint(
        ui.painter(),
        egui::Rect::from_center_size(rect.center(), Vec2::splat(size * 0.46)),
        icon,
        foreground,
    );
}

/// Status mark: solid square, always beside a text label.
pub fn status_mark(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
    ui.painter().rect_filled(
        egui::Rect::from_center_size(rect.center(), Vec2::splat(7.0)),
        0,
        color,
    );
}

/// Two-pixel square focus ring drawn outside the target.
pub fn focus_ring(ui: &Ui, rect: egui::Rect, color: Color32) {
    ui.painter().rect_stroke(
        rect.expand(2.0),
        egui::CornerRadius::ZERO,
        Stroke::new(2.0, color),
        egui::StrokeKind::Outside,
    );
}

fn compact_chip(
    ui: &mut Ui,
    label: &str,
    fill: Color32,
    color: Color32,
    mark_color: Color32,
) -> Response {
    let font = FontId::new(theme::SMALL_SIZE, theme::medium_family());
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, color);
    // Two 10 px side paddings, the 12 px status mark slot and one item gap.
    let width = 20.0 + 12.0 + ui.spacing().item_spacing.x + galley.size().x;
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, theme::CHIP_HEIGHT), Sense::hover());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let radius: egui::CornerRadius = theme::RADIUS_CONTROL.into();
        painter.rect_filled(rect, radius, fill);
        let mark_center = egui::pos2(rect.left() + 10.0 + 6.0, rect.center().y);
        painter.rect_filled(
            egui::Rect::from_center_size(mark_center, Vec2::splat(7.0)),
            0,
            mark_color,
        );
        let text_left = rect.left() + 10.0 + 12.0 + ui.spacing().item_spacing.x;
        painter.galley(
            egui::pos2(text_left, rect.center().y - galley.size().y / 2.0),
            galley,
            color,
        );
    }
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, label.to_owned()));
    response
}

/// Small filled chip used for observed project state.
pub fn state_chip(ui: &mut Ui, running: bool, active_text: &str, idle_text: &str) -> Response {
    if running {
        compact_chip(
            ui,
            active_text,
            theme::ACCENT_SOFT,
            theme::ACCENT_TEXT,
            theme::SUCCESS,
        )
    } else {
        compact_chip(
            ui,
            idle_text,
            theme::SURFACE_MUTED,
            theme::INK_MUTED,
            theme::STATUS_OFF,
        )
    }
}

/// State chip width for a fixed ledger column, covering every label that can
/// appear in the state cell.
#[must_use]
pub fn state_chip_width(ui: &Ui, labels: &[&str]) -> f32 {
    let font = FontId::new(theme::SMALL_SIZE, theme::medium_family());
    let text_width = |text: &str| {
        ui.painter()
            .layout_no_wrap(text.to_owned(), font.clone(), theme::INK)
            .size()
            .x
    };
    let label = labels
        .iter()
        .map(|text| text_width(text))
        .fold(0.0, f32::max);
    // Two 10 px frame paddings, the 12 px status mark and one item gap.
    20.0 + 12.0 + ui.spacing().item_spacing.x + label
}

/// State chip with a short note underneath, used when the value is last known.
pub fn state_chip_with_note(
    ui: &mut Ui,
    running: bool,
    active_text: &str,
    idle_text: &str,
    note: &str,
) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        state_chip(ui, running, active_text, idle_text);
        ui.label(
            RichText::new(note)
                .size(theme::SMALL_SIZE)
                .color(theme::INK_MUTED),
        );
    });
}

/// State chip for a project whose previous stop or rollback still needs cleanup.
pub fn recovery_chip(ui: &mut Ui, label: &str) -> Response {
    compact_chip(
        ui,
        label,
        theme::WARNING_SOFT,
        theme::WARNING,
        theme::WARNING,
    )
}

/// Recovery chip plus a short note, used when the value is last known.
pub fn recovery_chip_with_note(ui: &mut Ui, label: &str, note: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        recovery_chip(ui, label);
        ui.label(
            RichText::new(note)
                .size(theme::SMALL_SIZE)
                .color(theme::INK_MUTED),
        );
    });
}

/// Compact labelled state used for read-only presets.
pub fn service_chip(ui: &mut Ui, title: &str, value: &str, color: Color32) {
    egui::Frame::NONE
        .fill(theme::SURFACE_MUTED)
        .corner_radius(theme::RADIUS_CONTROL)
        .inner_margin(Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.set_min_width(128.0);
            ui.horizontal(|ui| {
                status_mark(ui, color);
                ui.vertical(|ui| {
                    ui.label(medium(title).size(theme::SMALL_SIZE).color(theme::INK));
                    ui.label(
                        RichText::new(value)
                            .size(theme::SMALL_SIZE)
                            .color(theme::INK_MUTED),
                    );
                });
            });
        });
}

/// Page title block.
pub fn page_header(ui: &mut Ui, title: &str) {
    ui.label(strong(title).size(theme::PAGE_TITLE_SIZE).color(theme::INK));
}

/// Section heading inside a page.
pub fn section_heading(ui: &mut Ui, title: &str, description: &str) {
    ui.label(
        strong(title)
            .size(theme::SECTION_TITLE_SIZE)
            .color(theme::INK),
    );
    ui.label(
        RichText::new(description)
            .size(theme::LABEL_SIZE)
            .color(theme::INK_MUTED),
    );
}

/// Visible form label.
pub fn form_label(ui: &mut Ui, label: &str) -> Response {
    ui.label(medium(label).size(theme::LABEL_SIZE).color(theme::INK))
}

/// Form label inside a two-column grid. Reserves a fixed width and wraps long
/// translations so the field column keeps its width in every language.
pub fn grid_form_label(ui: &mut Ui, label: &str) -> Response {
    ui.allocate_ui_with_layout(
        Vec2::new(theme::FORM_LABEL_WIDTH, 0.0),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.set_max_width(theme::FORM_LABEL_WIDTH);
            ui.add(egui::Label::new(medium(label).size(theme::LABEL_SIZE).color(theme::INK)).wrap())
        },
    )
    .inner
}

/// Single-line form field with the shared height and inner padding.
pub fn single_line_field(ui: &mut Ui, text: &mut String, width: f32, hint: &str) -> Response {
    ui.add(
        egui::TextEdit::singleline(text)
            .margin(Margin::symmetric(10, 10))
            .min_size(Vec2::new(width, theme::FIELD_HEIGHT))
            .desired_width(width)
            .hint_text(hint),
    )
}

/// Multi-line form field with the shared horizontal padding.
pub fn multi_line_field(
    ui: &mut Ui,
    text: &mut String,
    width: f32,
    rows: usize,
    hint: &str,
) -> Response {
    ui.add(
        egui::TextEdit::multiline(text)
            .margin(Margin::symmetric(10, 8))
            .desired_width(width)
            .desired_rows(rows)
            .hint_text(hint),
    )
}

/// Severity of a persistent inline condition.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CalloutKind {
    /// Blocking but recoverable condition.
    Warning,
    /// Failed operation or invalid state.
    Danger,
}

/// Tinted inline plane with a leading icon for persistent conditions.
pub fn callout(ui: &mut Ui, kind: CalloutKind, icon: Icon, content: impl FnOnce(&mut Ui)) {
    let (fill, color) = match kind {
        CalloutKind::Warning => (theme::WARNING_SOFT, theme::WARNING),
        CalloutKind::Danger => (theme::DANGER_SOFT, theme::DANGER),
    };
    egui::Frame::NONE
        .fill(fill)
        .corner_radius(theme::RADIUS_CARD)
        .inner_margin(Margin::symmetric(18, 14))
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                let (rect, _) =
                    ui.allocate_exact_size(Vec2::splat(theme::ICON_SIZE), Sense::hover());
                crate::icons::paint(ui.painter(), rect, icon, color);
                ui.add_space(2.0);
                content(ui);
            });
        });
}

/// Small square icon button used for dismiss and similar affordances.
///
/// The visible square stays compact while the pointer target keeps the shared
/// 44 px minimum size.
pub fn icon_button(ui: &mut Ui, icon: Icon, size: f32, accessible_label: &str) -> Response {
    let visual_size = size.max(theme::COMPACT_CONTROL_HEIGHT);
    let target_size = visual_size.max(theme::PILL_TARGET_HEIGHT);
    let (target_rect, response) = ui.allocate_exact_size(Vec2::splat(target_size), Sense::click());
    let rect = egui::Rect::from_center_size(target_rect.center(), Vec2::splat(visual_size));
    let pressed = response.is_pointer_button_down_on();
    let t = ui
        .ctx()
        .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.12);
    if ui.is_rect_visible(rect) {
        if pressed {
            ui.painter()
                .rect_filled(rect, theme::RADIUS_CONTROL, theme::ACCENT_SOFT_PRESSED);
        } else if t > 0.0 {
            ui.painter().rect_filled(
                rect,
                theme::RADIUS_CONTROL,
                theme::ACCENT_SOFT.gamma_multiply(t),
            );
        }
        let color = if pressed {
            theme::INK
        } else {
            theme::INK_MUTED.lerp_to_gamma(theme::INK, t)
        };
        crate::icons::paint(
            ui.painter(),
            egui::Rect::from_center_size(rect.center(), Vec2::splat(theme::ICON_SIZE)),
            icon,
            color,
        );
    }
    if response.has_focus() {
        focus_ring(ui, rect, theme::FOCUS);
    }
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, accessible_label.to_owned())
    });
    response
}

fn row_with_height<R>(
    ui: &mut Ui,
    height: f32,
    wrap: bool,
    add: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<R> {
    let previous = ui.spacing().interact_size.y;
    ui.spacing_mut().interact_size.y = height;
    let response = if wrap {
        ui.horizontal_wrapped(add)
    } else {
        ui.horizontal(add)
    };
    ui.spacing_mut().interact_size.y = previous;
    response
}

/// Runs a horizontal row with the shared interactive target height so labels,
/// fields and spinners keep their vertical centres aligned with pill controls.
pub fn centered_row<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    row_with_height(ui, theme::PILL_TARGET_HEIGHT, false, add)
}

/// Wrapping variant of [`centered_row`].
pub fn centered_wrapped_row<R>(
    ui: &mut Ui,
    add: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<R> {
    row_with_height(ui, theme::PILL_TARGET_HEIGHT, true, add)
}

/// Compact horizontal row with an explicit minimum height.
pub fn compact_row<R>(
    ui: &mut Ui,
    height: f32,
    add: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<R> {
    row_with_height(ui, height, false, add)
}

/// Vertically centres a block of known height inside a fixed-height ledger cell.
pub fn centered_cell<R>(
    ui: &mut Ui,
    width: f32,
    content_height: f32,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    ui.allocate_ui_with_layout(
        Vec2::new(width, theme::PILL_TARGET_HEIGHT),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(width, content_height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(width);
                    add(ui)
                },
            )
            .inner
        },
    )
    .inner
}

/// Height of a single unwrapped line of text in the given font.
pub fn text_height(ui: &Ui, text: &str, font: FontId) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), font, theme::INK)
        .size()
        .y
}

/// Height of text wrapped to `wrap_width` in the given font.
pub fn wrapped_text_height(ui: &Ui, text: &str, font: FontId, wrap_width: f32) -> f32 {
    ui.painter()
        .layout(text.to_owned(), font, theme::INK, wrap_width)
        .size()
        .y
}

/// Checkbox with a full-width, accessible 44 px minimum clickable row.
#[must_use]
pub fn check_row(ui: &mut Ui, checked: &mut bool, label: &str) -> Response {
    let width = ui.available_width();
    let galley = ui.painter().layout(
        label.to_owned(),
        FontId::new(theme::LABEL_SIZE, theme::medium_family()),
        theme::INK,
        (width - 32.0).max(80.0),
    );
    let height = (galley.size().y + 12.0).max(44.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let pressed = response.is_pointer_button_down_on();
    let t = ui
        .ctx()
        .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.12);
    let activate = response.clicked()
        || (response.has_focus() && ui.input(|input| input.key_pressed(egui::Key::Space)));
    if activate {
        *checked = !*checked;
    }
    let box_rect = egui::Rect::from_min_size(
        egui::pos2(rect.left() + 8.0, rect.center().y - 8.0),
        Vec2::splat(16.0),
    );
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if pressed {
            painter.rect_filled(rect, theme::RADIUS_CONTROL, theme::ACCENT_SOFT_PRESSED);
        } else if t > 0.0 {
            painter.rect_filled(
                rect,
                theme::RADIUS_CONTROL,
                theme::SURFACE_HOVER.gamma_multiply(t),
            );
        }
        painter.rect_filled(box_rect, 0, theme::SURFACE);
        painter.rect_stroke(
            box_rect,
            0,
            Stroke::new(
                1.0,
                if *checked {
                    theme::ACCENT
                } else {
                    theme::BORDER_STRONG
                },
            ),
            egui::StrokeKind::Inside,
        );
        if *checked {
            painter.rect_filled(box_rect, 0, theme::ACCENT);
            crate::icons::paint(painter, box_rect, Icon::Check, theme::ON_ACCENT);
        }
        painter.galley(
            egui::pos2(rect.left() + 32.0, rect.center().y - galley.size().y / 2.0),
            galley,
            theme::INK,
        );
    }
    if response.has_focus() {
        focus_ring(ui, box_rect.expand(1.0), theme::FOCUS);
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, *checked, label.to_owned())
    });
    response
}

/// Centered empty state with an optional primary action inside the card.
///
/// Returns true when the action was clicked.
pub fn empty_card(
    ui: &mut Ui,
    icon: Icon,
    title: &str,
    body: &str,
    action: Option<(&str, Icon)>,
) -> bool {
    let mut clicked = false;
    raised_frame()
        .inner_margin(Margin::symmetric(28, 30))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.vertical_centered(|ui| {
                ui.set_max_width(ui.available_width());
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
                crate::icons::paint(
                    ui.painter(),
                    rect,
                    icon,
                    theme::INK_MUTED.gamma_multiply(0.8),
                );
                ui.add_space(10.0);
                ui.add(
                    egui::Label::new(
                        strong(title)
                            .size(theme::SECTION_TITLE_SIZE)
                            .color(theme::INK),
                    )
                    .wrap(),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(body)
                            .size(theme::LABEL_SIZE)
                            .color(theme::INK_MUTED),
                    )
                    .wrap(),
                );
                if let Some((label, action_icon)) = action {
                    ui.add_space(14.0);
                    clicked = Pill::new(label, PillKind::Primary)
                        .icon(action_icon)
                        .height(theme::COMPACT_CONTROL_HEIGHT)
                        .show(ui)
                        .clicked();
                }
            });
        });
    clicked
}

/// Navigation rail item: icon plus label, selected state and hover.
pub fn rail_item(ui: &mut Ui, label: &str, icon: Icon, selected: bool) -> Response {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 44.0), Sense::click());
    let pressed = response.is_pointer_button_down_on() && !selected;
    let t = ui.ctx().animate_bool_with_time(
        response.id.with("hover"),
        response.hovered() && !selected,
        0.12,
    );
    if ui.is_rect_visible(rect) {
        let radius: egui::CornerRadius = theme::RADIUS_CONTROL.into();
        let painter = ui.painter();
        if selected {
            painter.rect_filled(rect, radius, theme::ACCENT);
        } else if pressed {
            painter.rect_filled(rect, radius, theme::NAV_PRESSED);
        } else if t > 0.0 {
            painter.rect_filled(rect, radius, theme::NAV_HOVER.gamma_multiply(t));
        }
        let text_color = if selected {
            theme::ON_ACCENT
        } else if pressed {
            Color32::WHITE
        } else {
            theme::NAV_MUTED.lerp_to_gamma(Color32::WHITE, t)
        };
        crate::icons::paint(
            painter,
            egui::Rect::from_center_size(
                egui::pos2(rect.left() + 22.0, rect.center().y),
                Vec2::splat(16.0),
            ),
            icon,
            text_color,
        );
        let family = if selected {
            theme::strong_family()
        } else {
            theme::medium_family()
        };
        let galley =
            painter.layout_no_wrap(label.to_owned(), FontId::new(14.0, family), text_color);
        painter.galley(
            egui::pos2(rect.left() + 42.0, rect.center().y - galley.size().y / 2.0),
            galley,
            text_color,
        );
    }
    if response.has_focus() {
        if selected {
            ui.painter().rect_stroke(
                rect.shrink(1.0),
                theme::RADIUS_CONTROL,
                Stroke::new(2.0, theme::ON_ACCENT),
                egui::StrokeKind::Inside,
            );
        } else {
            focus_ring(ui, rect, theme::NAV_MUTED);
        }
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, label.to_owned())
    });
    response
}

/// Keeps the head and tail of a value and elides the middle for fixed-width cells.
#[must_use]
pub fn truncate_middle(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars || max_chars == 0 {
        return text.to_owned();
    }
    if max_chars == 1 {
        return "…".to_owned();
    }
    let keep = max_chars - 1;
    let front = keep.div_ceil(2);
    let back = keep - front;
    let mut out: String = text.chars().take(front).collect();
    out.push('…');
    out.extend(text.chars().skip(count - back));
    out
}

/// Elides the middle of a value until it fits the measured pixel width.
#[must_use]
pub fn truncate_middle_to_width(
    ui: &Ui,
    text: &str,
    font: &FontId,
    color: Color32,
    max_width: f32,
) -> String {
    let measure = |value: &str| {
        ui.painter()
            .layout_no_wrap(value.to_owned(), font.clone(), color)
            .size()
            .x
    };
    if measure(text) <= max_width {
        return text.to_owned();
    }
    let chars = text.chars().collect::<Vec<_>>();
    let mut keep = chars.len().saturating_sub(1);
    while keep > 0 {
        let head = keep.div_ceil(2);
        let tail = keep - head;
        let mut candidate: String = chars.iter().take(head).collect();
        candidate.push('…');
        candidate.extend(chars.iter().skip(chars.len() - tail));
        if measure(&candidate) <= max_width {
            return candidate;
        }
        keep -= 1;
    }
    "…".to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_shapes(output: &egui::FullOutput) -> Vec<(String, egui::Rect)> {
        output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some((
                    text.galley.job.text.clone(),
                    egui::Rect::from_min_size(text.pos, text.galley.size()),
                )),
                _ => None,
            })
            .collect()
    }

    fn rect_shapes(output: &egui::FullOutput) -> Vec<egui::Rect> {
        output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect) => Some(rect.rect),
                _ => None,
            })
            .collect()
    }

    fn run_ui<R>(add: impl FnOnce(&mut Ui) -> R) -> (R, egui::FullOutput) {
        let ctx = egui::Context::default();
        theme::configure_style(&ctx);
        let mut result = None;
        let add = std::cell::RefCell::new(Some(add));
        let output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(520.0, 220.0),
                )),
                ..Default::default()
            },
            |ui| {
                if let Some(add) = add.borrow_mut().take() {
                    result = Some(add(ui));
                }
            },
        );
        (result.expect("closure ran"), output)
    }

    #[test]
    fn middle_truncation_preserves_head_tail_and_length() {
        assert_eq!(truncate_middle("short", 8), "short");
        assert_eq!(truncate_middle("abcdefghij", 7), "abc…hij");
        assert_eq!(truncate_middle("abcdefghij", 1), "…");
        assert_eq!(truncate_middle("café-übung", 5), "ca…ng");
        assert_eq!(truncate_middle("abcdefghij", 7).chars().count(), 7);
    }

    #[test]
    fn pill_keeps_a_compact_visual_with_a_larger_pointer_target() {
        let (rect, output) = run_ui(|ui| {
            Pill::new("Test", PillKind::Primary)
                .height(theme::COMPACT_CONTROL_HEIGHT)
                .show(ui)
                .rect
        });
        assert!((rect.height() - theme::PILL_TARGET_HEIGHT).abs() < f32::EPSILON);
        let label = text_shapes(&output)
            .into_iter()
            .find(|(text, _)| text == "Test")
            .expect("label is painted");
        assert!((label.1.center().y - rect.center().y).abs() < 0.01);
        assert!((label.1.center().x - rect.center().x).abs() < 0.01);
    }

    #[test]
    fn pill_centres_the_icon_and_label_group() {
        let (rect, output) = run_ui(|ui| {
            Pill::new("Save", PillKind::Primary)
                .icon(Icon::Check)
                .height(theme::COMPACT_CONTROL_HEIGHT)
                .show(ui)
                .rect
        });
        let texts = text_shapes(&output);
        let label = texts
            .iter()
            .find(|(text, _)| text == "Save")
            .expect("label is painted");
        let icon = texts
            .iter()
            .find(|(text, _)| text != "Save")
            .expect("icon is painted");
        assert!((label.1.center().y - rect.center().y).abs() < 0.01);
        assert!((icon.1.center().y - rect.center().y).abs() < 0.01);
        let group_center_x = f32::midpoint(icon.1.left(), label.1.right());
        assert!((group_center_x - rect.center().x).abs() < 0.01);
    }

    #[test]
    fn icon_only_pill_keeps_a_square_pointer_target_and_centred_icon() {
        let (rect, output) = run_ui(|ui| {
            Pill::new("", PillKind::Secondary)
                .icon_only(Icon::Trash, "Delete")
                .height(theme::COMPACT_CONTROL_HEIGHT)
                .show(ui)
                .rect
        });
        assert!((rect.width() - theme::PILL_TARGET_HEIGHT).abs() < f32::EPSILON);
        assert!((rect.height() - theme::PILL_TARGET_HEIGHT).abs() < f32::EPSILON);
        let texts = text_shapes(&output);
        assert_eq!(texts.len(), 1, "icon-only pill paints no empty label");
        assert!((texts[0].1.center().x - rect.center().x).abs() < 0.01);
        assert!((texts[0].1.center().y - rect.center().y).abs() < 0.01);
        let visual = rect_shapes(&output)
            .into_iter()
            .find(|shape| {
                (shape.width() - theme::COMPACT_CONTROL_HEIGHT).abs() < 0.01
                    && (shape.height() - theme::COMPACT_CONTROL_HEIGHT).abs() < 0.01
            })
            .expect("icon-only visual is square");
        assert!((visual.center().x - rect.center().x).abs() < 0.01);
        assert!((visual.center().y - rect.center().y).abs() < 0.01);
    }

    #[test]
    fn icon_button_keeps_the_shared_target_and_centres_the_icon() {
        let (rect, output) = run_ui(|ui| icon_button(ui, Icon::Close, 36.0, "Dismiss").rect);
        assert!((rect.width() - theme::PILL_TARGET_HEIGHT).abs() < f32::EPSILON);
        assert!((rect.height() - theme::PILL_TARGET_HEIGHT).abs() < f32::EPSILON);
        let icon = text_shapes(&output)
            .into_iter()
            .find(|(text, _)| !text.is_empty())
            .expect("icon is painted");
        assert!((icon.1.center().x - rect.center().x).abs() < 0.01);
        assert!((icon.1.center().y - rect.center().y).abs() < 0.01);
    }

    #[test]
    fn state_chip_is_compact_and_centres_its_label() {
        let ((expected_width, rect), output) = run_ui(|ui| {
            let expected_width = state_chip_width(ui, &["Active"]);
            let rect = state_chip(ui, true, "Active", "Stopped").rect;
            (expected_width, rect)
        });
        assert!((rect.height() - theme::CHIP_HEIGHT).abs() < f32::EPSILON);
        assert!((rect.width() - expected_width).abs() < 0.01);
        let label = text_shapes(&output)
            .into_iter()
            .find(|(text, _)| text == "Active")
            .expect("chip label is painted");
        assert!((label.1.center().y - rect.center().y).abs() < 0.01);
    }

    #[test]
    fn centered_row_aligns_label_field_and_pill_centres() {
        let mut text = String::new();
        let ((label_rect, field_rect, pill_rect), _output) = run_ui(|ui| {
            let mut metrics = (
                egui::Rect::NOTHING,
                egui::Rect::NOTHING,
                egui::Rect::NOTHING,
            );
            let _ = centered_row(ui, |ui| {
                metrics.0 = form_label(ui, "Path").rect;
                metrics.1 = single_line_field(ui, &mut text, 120.0, "").rect;
                metrics.2 = Pill::new("Browse", PillKind::Secondary)
                    .height(theme::FIELD_HEIGHT)
                    .show(ui)
                    .rect;
            });
            metrics
        });
        assert!((label_rect.center().y - field_rect.center().y).abs() < 0.01);
        assert!((field_rect.center().y - pill_rect.center().y).abs() < 0.01);
        assert!(field_rect.height() >= theme::COMPACT_CONTROL_HEIGHT);
    }

    #[test]
    fn centered_cell_centres_a_two_line_block_in_the_row_height() {
        let ((block, top), _output) = run_ui(|ui| {
            let top = ui.available_rect_before_wrap().top();
            let line_one = "Line one";
            let line_two = "Line two";
            let font = FontId::new(theme::BODY_SIZE, egui::FontFamily::Proportional);
            let height = text_height(ui, line_one, font.clone())
                + ui.spacing().item_spacing.y
                + text_height(ui, line_two, font);
            let (first, second) = centered_cell(ui, 140.0, height, |ui| {
                let first = ui.label(line_one).rect;
                let second = ui.label(line_two).rect;
                (first, second)
            });
            (first.union(second), top)
        });
        let expected_center = top + theme::PILL_TARGET_HEIGHT / 2.0;
        assert!((block.center().y - expected_center).abs() < 0.01);
    }
}
