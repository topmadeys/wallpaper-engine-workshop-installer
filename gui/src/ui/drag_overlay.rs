//! Full-window overlay shown while files or links are dragged over the app.

use egui::{
    Align2, Color32, CornerRadius, FontFamily, FontId, Id, LayerId, Order, Stroke, StrokeKind,
};

use crate::theme::Palette;

pub fn show(context: &egui::Context, palette: &Palette) {
    let screen = context.screen_rect();
    let painter = context.layer_painter(LayerId::new(Order::Foreground, Id::new("drop_overlay")));

    painter.rect_filled(screen, CornerRadius::ZERO, Color32::from_black_alpha(185));

    let inner = screen.shrink(18.0);
    painter.rect_stroke(
        inner,
        CornerRadius::same(18),
        Stroke::new(2.0_f32, palette.accent),
        StrokeKind::Inside,
    );

    painter.text(
        inner.center() - egui::vec2(0.0, 14.0),
        Align2::CENTER_CENTER,
        "Drop Workshop links here",
        FontId::new(26.0, FontFamily::Proportional),
        Color32::WHITE,
    );
    painter.text(
        inner.center() + egui::vec2(0.0, 22.0),
        Align2::CENTER_CENTER,
        "Release to add them to the download queue",
        FontId::new(14.0, FontFamily::Proportional),
        Color32::from_rgb(200, 205, 220),
    );
}
