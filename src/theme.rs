//! Light/dark palettes matching the approved mockups.

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub accent: egui::Color32,
    pub accent_soft: egui::Color32,
    pub bg: egui::Color32,
    pub panel: egui::Color32,
    pub panel2: egui::Color32,
    pub text: egui::Color32,
    pub faint: egui::Color32,
    pub border: egui::Color32,
    pub green: egui::Color32,
    pub amber: egui::Color32,
    pub on_accent: egui::Color32,
}

pub fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            accent: egui::Color32::from_rgb(0x8b, 0x8e, 0xf8),
            accent_soft: egui::Color32::from_rgba_unmultiplied(0x8b, 0x8e, 0xf8, 26),
            bg: egui::Color32::from_rgb(0x17, 0x18, 0x1d),
            panel: egui::Color32::from_rgb(0x1f, 0x21, 0x28),
            panel2: egui::Color32::from_rgb(0x26, 0x28, 0x30),
            text: egui::Color32::from_rgb(0xe8, 0xe9, 0xee),
            faint: egui::Color32::from_rgb(0x8a, 0x8d, 0x98),
            border: egui::Color32::from_rgb(0x33, 0x36, 0x40),
            green: egui::Color32::from_rgb(0x4a, 0xc2, 0x7f),
            amber: egui::Color32::from_rgb(0xe0, 0xa9, 0x4e),
            on_accent: egui::Color32::WHITE,
        }
    } else {
        Palette {
            accent: egui::Color32::from_rgb(0x54, 0x57, 0xd6),
            accent_soft: egui::Color32::from_rgba_unmultiplied(0x54, 0x57, 0xd6, 26),
            bg: egui::Color32::from_rgb(0xf4, 0xf5, 0xf8),
            panel: egui::Color32::from_rgb(0xff, 0xff, 0xff),
            panel2: egui::Color32::from_rgb(0xec, 0xed, 0xf2),
            text: egui::Color32::from_rgb(0x23, 0x25, 0x2b),
            faint: egui::Color32::from_rgb(0x6d, 0x70, 0x7a),
            border: egui::Color32::from_rgb(0xd9, 0xdb, 0xe3),
            green: egui::Color32::from_rgb(0x2e, 0x9e, 0x5f),
            amber: egui::Color32::from_rgb(0xb9, 0x7a, 0x1e),
            on_accent: egui::Color32::WHITE,
        }
    }
}

pub fn visuals(dark: bool) -> egui::Visuals {
    let p = palette(dark);
    let mut v = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    v.panel_fill = p.bg;
    v.window_fill = p.bg;
    v.faint_bg_color = p.panel;
    v.extreme_bg_color = p.panel;
    v.override_text_color = Some(p.text);
    v.hyperlink_color = p.accent;
    v.selection.bg_fill = p.accent;
    v.widgets.noninteractive.bg_fill = p.panel;
    v.widgets.noninteractive.weak_bg_fill = p.panel2;
    v.widgets.inactive.bg_fill = p.panel2;
    v.widgets.inactive.weak_bg_fill = p.panel2;
    v.widgets.hovered.bg_fill = p.panel2;
    v.widgets.hovered.weak_bg_fill = p.panel2;
    v.widgets.active.bg_fill = p.accent;
    v
}