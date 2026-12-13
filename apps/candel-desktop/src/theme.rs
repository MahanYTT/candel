// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

use eframe::egui::{
    self,
    epaint::{Rounding, Shadow, Stroke},
    Color32, ColorImage, FontData, FontDefinitions, FontFamily, FontId, RichText, TextStyle,
    TextureHandle, TextureOptions, Visuals,
};

const INTER_REGULAR_TTF: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");
const INTER_SEMIBOLD_TTF: &[u8] = include_bytes!("../assets/fonts/Inter-SemiBold.ttf");
const JETBRAINS_MONO_TTF: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-Medium.ttf");
const APP_ICON_64_RGBA: &[u8] = include_bytes!("../assets/icon_64.rgba");
const BRAND_DARK_112X88: &[u8] = include_bytes!("../assets/brand_dark_112x88.rgba");
const BRAND_LIGHT_112X88: &[u8] = include_bytes!("../assets/brand_light_112x88.rgba");

pub const SEMIBOLD_FAMILY: &str = "inter_semibold";

pub fn load_app_icon() -> egui::IconData {
    egui::IconData {
        rgba: APP_ICON_64_RGBA.to_vec(),
        width: 64,
        height: 64,
    }
}

pub struct BrandTextures {
    pub dark: TextureHandle,
    pub light: TextureHandle,
}

impl BrandTextures {
    pub fn load(ctx: &egui::Context) -> Self {
        let dark_img = ColorImage::from_rgba_unmultiplied([112, 88], BRAND_DARK_112X88);
        let light_img = ColorImage::from_rgba_unmultiplied([112, 88], BRAND_LIGHT_112X88);
        Self {
            dark: ctx.load_texture("candel_brand_dark", dark_img, TextureOptions::LINEAR),
            light: ctx.load_texture("candel_brand_light", light_img, TextureOptions::LINEAR),
        }
    }

    pub fn for_mode(&self, mode: ThemeMode) -> &TextureHandle {
        match mode {
            ThemeMode::Dark => &self.dark,
            ThemeMode::Light => &self.light,
        }
    }
}

/// Snaps a logical coordinate to the nearest physical half-pixel center so 1px strokes render razor-sharp.
#[inline]
pub fn snap_px(val: f32, pixels_per_point: f32) -> f32 {
    let ppp = pixels_per_point.max(1.0);
    ((val * ppp).floor() + 0.5) / ppp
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

pub fn configure_rendering_and_fonts(ctx: &egui::Context) {
    // Enable vector edge feathering + smooth vector circles (disable low-res atlas bitmap discs)
    ctx.tessellation_options_mut(|opts| {
        opts.feathering = true;
        opts.feathering_size_in_pixels = 1.0_f32;
        opts.prerasterized_discs = false;
    });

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
    pub bg_surface: Color32,
    pub bg_pill_active: Color32,
    pub bg_hover: Color32,
    pub border_subtle: Color32,
    pub border_strong: Color32,
    pub border_window: Color32,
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
                bg_canvas: Color32::from_rgb(10, 12, 16),
                bg_chrome: Color32::from_rgb(14, 17, 23),
                bg_surface: Color32::from_rgb(19, 23, 32),
                bg_pill_active: Color32::from_rgb(30, 36, 50),
                bg_hover: Color32::from_rgb(24, 29, 40),
                border_subtle: Color32::from_rgba_unmultiplied(255, 255, 255, 15),
                border_strong: Color32::from_rgba_unmultiplied(255, 255, 255, 30),
                border_window: Color32::from_rgba_unmultiplied(255, 255, 255, 26),
                grid_line: Color32::from_rgba_unmultiplied(148, 163, 184, 13),
                ink_primary: Color32::from_rgb(242, 244, 248),
                ink_secondary: Color32::from_rgb(154, 163, 181),
                ink_muted: Color32::from_rgb(98, 107, 127),
                indigo: Color32::from_rgb(79, 70, 229),
                indigo_bright: Color32::from_rgb(99, 102, 241),
                indigo_soft: Color32::from_rgba_unmultiplied(99, 102, 241, 30),
                bull: Color32::from_rgb(16, 185, 129),
                bull_soft: Color32::from_rgba_unmultiplied(16, 185, 129, 28),
                bear: Color32::from_rgb(244, 63, 94),
                bear_soft: Color32::from_rgba_unmultiplied(244, 63, 94, 28),
                amber: Color32::from_rgb(245, 158, 11),
                cyan: Color32::from_rgb(56, 189, 248),
            },
            ThemeMode::Light => Self {
                mode,
                bg_canvas: Color32::from_rgb(255, 255, 255),
                bg_chrome: Color32::from_rgb(246, 247, 250),
                bg_surface: Color32::from_rgb(239, 241, 246),
                bg_pill_active: Color32::from_rgb(226, 230, 239),
                bg_hover: Color32::from_rgb(233, 236, 243),
                border_subtle: Color32::from_rgba_unmultiplied(15, 23, 42, 18),
                border_strong: Color32::from_rgba_unmultiplied(15, 23, 42, 34),
                border_window: Color32::from_rgba_unmultiplied(15, 23, 42, 38),
                grid_line: Color32::from_rgba_unmultiplied(15, 23, 42, 13),
                ink_primary: Color32::from_rgb(11, 15, 24),
                ink_secondary: Color32::from_rgb(76, 85, 104),
                ink_muted: Color32::from_rgb(124, 133, 152),
                indigo: Color32::from_rgb(79, 70, 229),
                indigo_bright: Color32::from_rgb(79, 70, 229),
                indigo_soft: Color32::from_rgba_unmultiplied(79, 70, 229, 22),
                bull: Color32::from_rgb(22, 163, 74),
                bull_soft: Color32::from_rgba_unmultiplied(22, 163, 74, 24),
                bear: Color32::from_rgb(225, 29, 72),
                bear_soft: Color32::from_rgba_unmultiplied(225, 29, 72, 24),
                amber: Color32::from_rgb(217, 119, 6),
                cyan: Color32::from_rgb(2, 132, 199),
            },
        }
    }

    pub fn apply(&self, ctx: &egui::Context) {
        let mut style = (*ctx.style()).clone();
        style
            .text_styles
            .insert(TextStyle::Small, font_regular(11.0));
        style
            .text_styles
            .insert(TextStyle::Body, font_regular(12.0));
        style
            .text_styles
            .insert(TextStyle::Button, font_semibold(11.5));
        style
            .text_styles
            .insert(TextStyle::Monospace, font_mono(11.5));
        style
            .text_styles
            .insert(TextStyle::Heading, font_semibold(13.5));

        style.spacing.item_spacing = egui::vec2(5.0, 5.0);
        style.spacing.button_padding = egui::vec2(8.0, 4.0);
        style.spacing.window_margin = egui::Margin::same(10.0_f32);
        style.spacing.scroll = egui::style::ScrollStyle {
            bar_width: 5.0,
            bar_inner_margin: 2.0,
            bar_outer_margin: 1.0,
            ..egui::style::ScrollStyle::solid()
        };

        let mut vis = match self.mode {
            ThemeMode::Dark => Visuals::dark(),
            ThemeMode::Light => Visuals::light(),
        };

        vis.panel_fill = self.bg_chrome;
        vis.window_fill = self.bg_chrome;
        vis.extreme_bg_color = self.bg_surface;
        vis.faint_bg_color = self.bg_surface;
        vis.override_text_color = Some(self.ink_primary);
        vis.window_rounding = Rounding::same(10.0_f32);
        vis.menu_rounding = Rounding::same(8.0_f32);
        vis.window_stroke = Stroke::new(1.0_f32, self.border_strong);
        vis.window_shadow = Shadow {
            offset: egui::vec2(0.0_f32, 10.0_f32),
            blur: 28.0_f32,
            spread: 0.0_f32,
            color: Color32::from_black_alpha(110),
        };

        let r6 = Rounding::same(6.0_f32);
        vis.widgets.noninteractive.bg_fill = self.bg_surface;
        vis.widgets.noninteractive.weak_bg_fill = self.bg_surface;
        vis.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, self.border_subtle);
        vis.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, self.ink_secondary);
        vis.widgets.noninteractive.rounding = r6;

        vis.widgets.inactive.bg_fill = self.bg_surface;
        vis.widgets.inactive.weak_bg_fill = self.bg_surface;
        vis.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, self.border_subtle);
        vis.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, self.ink_primary);
        vis.widgets.inactive.rounding = r6;

        vis.widgets.hovered.bg_fill = self.bg_hover;
        vis.widgets.hovered.weak_bg_fill = self.bg_hover;
        vis.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, self.border_strong);
        vis.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, self.ink_primary);
        vis.widgets.hovered.rounding = r6;

        vis.widgets.active.bg_fill = self.bg_pill_active;
        vis.widgets.active.weak_bg_fill = self.bg_pill_active;
        vis.widgets.active.bg_stroke = Stroke::new(1.0_f32, self.border_strong);
        vis.widgets.active.fg_stroke = Stroke::new(1.0_f32, self.ink_primary);
        vis.widgets.active.rounding = r6;

        vis.selection.bg_fill = self.indigo_soft;
        vis.selection.stroke = Stroke::new(1.0_f32, self.indigo_bright);

        style.visuals = vis;
        ctx.set_style(style);
    }
}

/// Borderless ghost navigation pill (23px tall) — active state uses a calm neutral surface pill, zero neon outlines.
pub fn ghost_tab_pill(
    ui: &mut egui::Ui,
    pal: &CandelPalette,
    label: &str,
    active: bool,
    mono: bool,
) -> egui::Response {
    let font = if mono {
        font_mono(11.0)
    } else if active {
        font_semibold(11.5)
    } else {
        font_regular(11.5)
    };
    let fg = if active {
        pal.ink_primary
    } else {
        pal.ink_secondary
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), fg);
    let desired = egui::vec2(galley.size().x + 13.0, 23.0);
    let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click());

    if ui.is_rect_visible(rect) {
        if active {
            ui.painter().rect_filled(rect, 5.0, pal.bg_pill_active);
        } else if resp.hovered() {
            ui.painter().rect_filled(rect, 5.0, pal.bg_hover);
        }
        let col = if resp.hovered() || active {
            pal.ink_primary
        } else {
            pal.ink_secondary
        };
        ui.painter()
            .text(rect.center(), egui::Align2::CENTER_CENTER, label, font, col);
    }
    resp
}

/// Flush Linear/TradingView-style underline panel tab (28px tall, 2px bottom accent bar when active).
pub fn underline_panel_tab(
    ui: &mut egui::Ui,
    pal: &CandelPalette,
    label: &str,
    active: bool,
    width: f32,
) -> egui::Response {
    let font = if active {
        font_semibold(11.5)
    } else {
        font_regular(11.5)
    };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 28.0), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        if resp.hovered() && !active {
            ui.painter()
                .rect_filled(rect.shrink(1.0), 4.0, pal.bg_hover);
        }
        let col = if active || resp.hovered() {
            pal.ink_primary
        } else {
            pal.ink_muted
        };
        ui.painter()
            .text(rect.center(), egui::Align2::CENTER_CENTER, label, font, col);
        if active {
            let bar = egui::Rect::from_min_max(
                egui::pos2(rect.left() + 6.0, rect.bottom() - 2.0),
                egui::pos2(rect.right() - 6.0, rect.bottom()),
            );
            ui.painter().rect_filled(bar, 1.0, pal.indigo_bright);
        }
    }
    resp
}

/// Compact 24px action button (Primary Indigo CTA or subtle surface button).
pub fn compact_button(
    ui: &mut egui::Ui,
    pal: &CandelPalette,
    label: &str,
    primary: bool,
    enabled: bool,
) -> egui::Response {
    let font = font_semibold(11.5);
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
    let desired = egui::vec2(galley.size().x + 16.0, 24.0);
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(desired, sense);

    if ui.is_rect_visible(rect) {
        let fill = if !enabled {
            pal.bg_surface
        } else if primary {
            if resp.hovered() {
                pal.indigo_bright
            } else {
                pal.indigo
            }
        } else if resp.hovered() {
            pal.bg_pill_active
        } else {
            pal.bg_surface
        };
        ui.painter().rect_filled(rect, 6.0, fill);
        if !primary {
            ui.painter()
                .rect_stroke(rect, 6.0, Stroke::new(1.0_f32, pal.border_subtle));
        }
        ui.painter()
            .text(rect.center(), egui::Align2::CENTER_CENTER, label, font, fg);
    }
    resp
}

/// Subtle 14px vertical hairline divider for the top command bar.
pub fn v_divider(ui: &mut egui::Ui, pal: &CandelPalette) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(7.0, 16.0), egui::Sense::hover());
    let x = snap_px(r.center().x, ui.ctx().pixels_per_point());
    ui.painter().line_segment(
        [
            egui::pos2(x, r.top() + 1.0),
            egui::pos2(x, r.bottom() - 1.0),
        ],
        Stroke::new(1.0_f32, pal.border_subtle),
    );
}

pub fn surface_card(pal: &CandelPalette) -> egui::Frame {
    egui::Frame::none()
        .fill(pal.bg_surface)
        .stroke(Stroke::new(1.0_f32, pal.border_subtle))
        .rounding(Rounding::same(8.0_f32))
        .inner_margin(egui::Margin::same(9.0_f32))
}

pub fn muted_text(pal: &CandelPalette, s: impl Into<String>, size: f32) -> RichText {
    RichText::new(s)
        .font(font_regular(size))
        .color(pal.ink_muted)
}
