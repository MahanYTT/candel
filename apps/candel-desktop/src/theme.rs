// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

use eframe::egui::{
    self,
    epaint::{Rounding, Shadow, Stroke},
    Color32, FontData, FontDefinitions, FontFamily, FontId, RichText, TextStyle, Visuals,
};

const INTER_REGULAR_TTF: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");
const INTER_SEMIBOLD_TTF: &[u8] = include_bytes!("../assets/fonts/Inter-SemiBold.ttf");
const JETBRAINS_MONO_TTF: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-Medium.ttf");
const APP_ICON_64_RGBA: &[u8] = include_bytes!("../assets/icon_64.rgba");

pub const SEMIBOLD_FAMILY: &str = "inter_semibold";

pub fn load_app_icon() -> egui::IconData {
    egui::IconData {
        rgba: APP_ICON_64_RGBA.to_vec(),
        width: 64,
        height: 64,
    }
}

pub fn font_semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD_FAMILY.into()))
}

pub fn font_regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn font_mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "inter_regular".to_owned(),
        FontData::from_static(INTER_REGULAR_TTF),
    );
    fonts.font_data.insert(
        "inter_semibold".to_owned(),
        FontData::from_static(INTER_SEMIBOLD_TTF),
    );
    fonts.font_data.insert(
        "jetbrains_mono".to_owned(),
        FontData::from_static(JETBRAINS_MONO_TTF),
    );

    if let Some(prop) = fonts.families.get_mut(&FontFamily::Proportional) {
        prop.insert(0, "inter_regular".to_owned());
    }
    if let Some(mono) = fonts.families.get_mut(&FontFamily::Monospace) {
        mono.insert(0, "jetbrains_mono".to_owned());
    }
    fonts.families.insert(
        FontFamily::Name(SEMIBOLD_FAMILY.into()),
        vec!["inter_semibold".to_owned(), "inter_regular".to_owned()],
    );

    ctx.set_fonts(fonts);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy)]
pub struct CandelPalette {
    pub mode: ThemeMode,
    pub bg_canvas: Color32,
    pub bg_chrome: Color32,
    pub bg_dock: Color32,
    pub bg_card: Color32,
    pub bg_hover: Color32,
    pub border_subtle: Color32,
    pub border_strong: Color32,
    pub grid_line: Color32,
    pub ink_primary: Color32,
    pub ink_secondary: Color32,
    pub ink_muted: Color32,
    pub indigo: Color32,
    pub indigo_bright: Color32,
    pub indigo_soft: Color32,
    pub bull: Color32,
    pub bull_soft: Color32,
    pub bear: Color32,
    pub bear_soft: Color32,
    pub amber: Color32,
    pub cyan: Color32,
}

impl CandelPalette {
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self {
                mode,
                bg_canvas: Color32::from_rgb(10, 13, 19),
                bg_chrome: Color32::from_rgb(14, 18, 26),
                bg_dock: Color32::from_rgb(20, 25, 36),
                bg_card: Color32::from_rgb(18, 22, 32),
                bg_hover: Color32::from_rgb(28, 35, 50),
                border_subtle: Color32::from_rgba_unmultiplied(255, 255, 255, 18),
                border_strong: Color32::from_rgba_unmultiplied(255, 255, 255, 36),
                grid_line: Color32::from_rgba_unmultiplied(148, 163, 184, 17),
                ink_primary: Color32::from_rgb(244, 245, 248),
                ink_secondary: Color32::from_rgb(156, 165, 184),
                ink_muted: Color32::from_rgb(104, 114, 136),
                indigo: Color32::from_rgb(79, 70, 229),
                indigo_bright: Color32::from_rgb(99, 102, 241),
                indigo_soft: Color32::from_rgba_unmultiplied(99, 102, 241, 42),
                bull: Color32::from_rgb(16, 185, 129),
                bull_soft: Color32::from_rgba_unmultiplied(16, 185, 129, 36),
                bear: Color32::from_rgb(239, 68, 68),
                bear_soft: Color32::from_rgba_unmultiplied(239, 68, 68, 36),
                amber: Color32::from_rgb(245, 158, 11),
                cyan: Color32::from_rgb(56, 189, 248),
            },
            ThemeMode::Light => Self {
                mode,
                bg_canvas: Color32::from_rgb(255, 255, 255),
                bg_chrome: Color32::from_rgb(245, 246, 249),
                bg_dock: Color32::from_rgb(236, 238, 244),
                bg_card: Color32::from_rgb(255, 255, 255),
                bg_hover: Color32::from_rgb(226, 230, 239),
                border_subtle: Color32::from_rgba_unmultiplied(9, 13, 22, 22),
                border_strong: Color32::from_rgba_unmultiplied(9, 13, 22, 42),
                grid_line: Color32::from_rgba_unmultiplied(15, 23, 42, 16),
                ink_primary: Color32::from_rgb(9, 13, 22),
                ink_secondary: Color32::from_rgb(74, 83, 102),
                ink_muted: Color32::from_rgb(122, 131, 150),
                indigo: Color32::from_rgb(79, 70, 229),
                indigo_bright: Color32::from_rgb(79, 70, 229),
                indigo_soft: Color32::from_rgba_unmultiplied(79, 70, 229, 28),
                bull: Color32::from_rgb(22, 163, 74),
                bull_soft: Color32::from_rgba_unmultiplied(22, 163, 74, 28),
                bear: Color32::from_rgb(220, 38, 38),
                bear_soft: Color32::from_rgba_unmultiplied(220, 38, 38, 28),
                amber: Color32::from_rgb(217, 119, 6),
                cyan: Color32::from_rgb(2, 132, 199),
            },
        }
    }

    pub fn apply(&self, ctx: &egui::Context) {
        let mut style = (*ctx.style()).clone();
        style
            .text_styles
            .insert(TextStyle::Small, font_regular(11.5));
        style
            .text_styles
            .insert(TextStyle::Body, font_regular(13.0));
        style
            .text_styles
            .insert(TextStyle::Button, font_semibold(12.5));
        style
            .text_styles
            .insert(TextStyle::Monospace, font_mono(12.0));
        style
            .text_styles
            .insert(TextStyle::Heading, font_semibold(15.0));

        style.spacing.item_spacing = egui::vec2(6.0, 6.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style.spacing.window_margin = egui::Margin::same(12.0_f32);

        let mut vis = match self.mode {
            ThemeMode::Dark => Visuals::dark(),
            ThemeMode::Light => Visuals::light(),
        };

        vis.panel_fill = self.bg_chrome;
        vis.window_fill = self.bg_chrome;
        vis.extreme_bg_color = self.bg_canvas;
        vis.faint_bg_color = self.bg_dock;
        vis.override_text_color = Some(self.ink_primary);
        vis.window_rounding = Rounding::same(12.0_f32);
        vis.menu_rounding = Rounding::same(10.0_f32);
        vis.window_stroke = Stroke::new(1.0_f32, self.border_strong);
        vis.window_shadow = Shadow {
            offset: egui::vec2(0.0_f32, 8.0_f32),
            blur: 24.0_f32,
            spread: 0.0_f32,
            color: Color32::from_black_alpha(90),
        };

        let r8 = Rounding::same(8.0_f32);
        vis.widgets.noninteractive.bg_fill = self.bg_card;
        vis.widgets.noninteractive.weak_bg_fill = self.bg_card;
        vis.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, self.border_subtle);
        vis.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, self.ink_secondary);
        vis.widgets.noninteractive.rounding = r8;

        vis.widgets.inactive.bg_fill = self.bg_dock;
        vis.widgets.inactive.weak_bg_fill = self.bg_dock;
        vis.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, self.border_subtle);
        vis.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, self.ink_primary);
        vis.widgets.inactive.rounding = r8;

        vis.widgets.hovered.bg_fill = self.bg_hover;
        vis.widgets.hovered.weak_bg_fill = self.bg_hover;
        vis.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, self.border_strong);
        vis.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, self.ink_primary);
        vis.widgets.hovered.rounding = r8;

        vis.widgets.active.bg_fill = self.indigo;
        vis.widgets.active.weak_bg_fill = self.indigo;
        vis.widgets.active.bg_stroke = Stroke::new(1.0_f32, self.indigo_bright);
        vis.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
        vis.widgets.active.rounding = r8;

        vis.selection.bg_fill = self.indigo_soft;
        vis.selection.stroke = Stroke::new(1.0_f32, self.indigo_bright);

        style.visuals = vis;
        ctx.set_style(style);
    }
}

/// Flat matte squircle segmented button matching `candel.app` `.hb-dock` / `.seg-btn`.
pub fn seg_button(
    ui: &mut egui::Ui,
    pal: &CandelPalette,
    label: &str,
    active: bool,
    mono: bool,
) -> egui::Response {
    let font = if mono {
        font_mono(11.5)
    } else if active {
        font_semibold(12.0)
    } else {
        font_regular(12.0)
    };
    let text_col = if active {
        match pal.mode {
            ThemeMode::Dark => Color32::WHITE,
            ThemeMode::Light => pal.indigo,
        }
    } else {
        pal.ink_secondary
    };

    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), text_col);
    let desired = egui::vec2(galley.size().x + 16.0, 26.0);
    let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click());

    if ui.is_rect_visible(rect) {
        let fill = if active {
            pal.indigo_soft
        } else if resp.hovered() {
            pal.bg_hover
        } else {
            Color32::TRANSPARENT
        };
        if fill != Color32::TRANSPARENT {
            ui.painter().rect_filled(rect, 6.0, fill);
        }
        if active {
            ui.painter()
                .rect_stroke(rect, 6.0, Stroke::new(1.0_f32, pal.indigo_bright));
        }
        let final_col = if resp.hovered() && !active {
            pal.ink_primary
        } else {
            text_col
        };
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            label,
            font,
            final_col,
        );
    }
    resp
}

/// Indicator / layer pill chip with colored status dot (replaces raw checkboxes).
pub fn indicator_chip(
    ui: &mut egui::Ui,
    pal: &CandelPalette,
    label: &str,
    active: &mut bool,
    dot_color: Color32,
) -> bool {
    let font = if *active {
        font_semibold(11.5)
    } else {
        font_regular(11.5)
    };
    let text_col = if *active {
        pal.ink_primary
    } else {
        pal.ink_muted
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), text_col);
    let desired = egui::vec2(galley.size().x + 24.0, 25.0);
    let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click());
    let mut changed = false;
    if resp.clicked() {
        *active = !*active;
        changed = true;
    }

    if ui.is_rect_visible(rect) {
        let fill = if *active {
            Color32::from_rgba_unmultiplied(dot_color.r(), dot_color.g(), dot_color.b(), 26)
        } else if resp.hovered() {
            pal.bg_hover
        } else {
            pal.bg_dock
        };
        let border = if *active {
            Color32::from_rgba_unmultiplied(dot_color.r(), dot_color.g(), dot_color.b(), 110)
        } else {
            pal.border_subtle
        };
        ui.painter().rect_filled(rect, 7.0, fill);
        ui.painter()
            .rect_stroke(rect, 7.0, Stroke::new(1.0_f32, border));

        let dot_pos = egui::pos2(rect.left() + 9.0, rect.center().y);
        let dot_c = if *active { dot_color } else { pal.ink_muted };
        ui.painter().circle_filled(dot_pos, 3.0, dot_c);
        ui.painter().text(
            egui::pos2(rect.left() + 16.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            font,
            if resp.hovered() {
                pal.ink_primary
            } else {
                text_col
            },
        );
    }
    changed
}

/// Primary Candel Indigo CTA pill button or subtle secondary pill button.
pub fn pill_action_button(
    ui: &mut egui::Ui,
    pal: &CandelPalette,
    label: &str,
    primary: bool,
    enabled: bool,
) -> egui::Response {
    let font = font_semibold(12.0);
    let fg = if !enabled {
        pal.ink_muted
    } else if primary {
        Color32::WHITE
    } else {
        pal.ink_primary
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), fg);
    let desired = egui::vec2(galley.size().x + 22.0, 28.0);
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(desired, sense);

    if ui.is_rect_visible(rect) {
        let fill = if !enabled {
            pal.bg_dock
        } else if primary {
            if resp.hovered() {
                pal.indigo_bright
            } else {
                pal.indigo
            }
        } else if resp.hovered() {
            pal.bg_hover
        } else {
            pal.bg_dock
        };
        let border = if primary && enabled {
            pal.indigo_bright
        } else {
            pal.border_subtle
        };
        ui.painter().rect_filled(rect, 8.0, fill);
        ui.painter()
            .rect_stroke(rect, 8.0, Stroke::new(1.0_f32, border));
        ui.painter()
            .text(rect.center(), egui::Align2::CENTER_CENTER, label, font, fg);
    }
    resp
}

pub fn card_frame(pal: &CandelPalette) -> egui::Frame {
    egui::Frame::none()
        .fill(pal.bg_card)
        .stroke(Stroke::new(1.0_f32, pal.border_subtle))
        .rounding(Rounding::same(10.0_f32))
        .inner_margin(egui::Margin::same(10.0_f32))
}

pub fn dock_frame(pal: &CandelPalette) -> egui::Frame {
    egui::Frame::none()
        .fill(pal.bg_dock)
        .stroke(Stroke::new(1.0_f32, pal.border_subtle))
        .rounding(Rounding::same(8.0_f32))
        .inner_margin(egui::Margin::symmetric(3.0_f32, 2.0_f32))
}

pub fn muted_text(pal: &CandelPalette, s: impl Into<String>, size: f32) -> RichText {
    RichText::new(s)
        .font(font_regular(size))
        .color(pal.ink_muted)
}
