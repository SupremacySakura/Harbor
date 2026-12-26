use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::{App, Global, Hsla, rgb, rgba};

/// Decoupled Obsidian color palette matching `design/v2-demos/03-modern-dark.html`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HarborTheme {
    pub bg_app: u32,
    pub bg_sidebar: u32,
    pub bg_elevated: u32,
    pub bg_subtle: u32,
    pub bg_term: u32,
    pub bg_term_bar: u32,
    pub bg_status_bar: u32,
    pub bg_modal: u32,
    pub bg_toast: u32,
    pub bg_hover: u32,
    pub bg_active: u32,
    pub text_primary: u32,
    pub text_secondary: u32,
    pub text_muted: u32,
    pub border: u32,
    pub border_strong: u32,
    pub accent: u32,
    pub accent_bright: u32,
    pub accent_soft: u32,
    pub cyan: u32,
    pub cyan_soft: u32,
    pub agent: u32,
    pub agent_soft: u32,
    pub ok: u32,
    pub ok_soft: u32,
    pub warn: u32,
    pub warn_soft: u32,
    pub danger: u32,
    pub danger_soft: u32,
}

impl Global for HarborTheme {}

impl HarborTheme {
    /// Approved Prototype 03 — Modern Dark Workbench (Obsidian).
    pub const fn obsidian() -> Self {
        Self {
            bg_app: 0x0B0C0F,
            bg_sidebar: 0x111318,
            bg_elevated: 0x14171D,
            bg_subtle: 0x0F1116,
            bg_term: 0x090A0D,
            bg_term_bar: 0x101218,
            bg_status_bar: 0x0E1015,
            bg_modal: 0x14171F,
            bg_toast: 0x1E222D,
            bg_hover: 0xFFFF_FF0C,
            bg_active: 0x5E6A_D22B,
            text_primary: 0xECEFF4,
            text_secondary: 0xA6AFBF,
            text_muted: 0x6A7285,
            border: 0xFFFF_FF14,
            border_strong: 0xFFFF_FF24,
            accent: 0x5E6AD2,
            accent_bright: 0x7C87F2,
            accent_soft: 0x5E6A_D22E,
            cyan: 0x38BDF8,
            cyan_soft: 0x38BD_F81F,
            agent: 0xA78BFA,
            agent_soft: 0xA78B_FA29,
            ok: 0x34D399,
            ok_soft: 0x34D3_9921,
            warn: 0xFBBF24,
            warn_soft: 0xFBBF_2424,
            danger: 0xF87171,
            danger_soft: 0xF871_7126,
        }
    }

    pub fn bg_app(self) -> Hsla {
        rgb(self.bg_app).into()
    }

    pub fn bg_sidebar(self) -> Hsla {
        rgb(self.bg_sidebar).into()
    }

    pub fn bg_elevated(self) -> Hsla {
        rgb(self.bg_elevated).into()
    }

    pub fn bg_subtle(self) -> Hsla {
        rgb(self.bg_subtle).into()
    }

    pub fn bg_term(self) -> Hsla {
        rgb(self.bg_term).into()
    }

    pub fn bg_term_bar(self) -> Hsla {
        rgb(self.bg_term_bar).into()
    }

    pub fn bg_status_bar(self) -> Hsla {
        rgb(self.bg_status_bar).into()
    }

    pub fn bg_modal(self) -> Hsla {
        rgb(self.bg_modal).into()
    }

    pub fn bg_toast(self) -> Hsla {
        rgb(self.bg_toast).into()
    }

    pub fn bg_hover(self) -> Hsla {
        rgba(self.bg_hover).into()
    }

    pub fn bg_active(self) -> Hsla {
        rgba(self.bg_active).into()
    }

    pub fn text_primary(self) -> Hsla {
        rgb(self.text_primary).into()
    }

    pub fn text_secondary(self) -> Hsla {
        rgb(self.text_secondary).into()
    }

    pub fn text_muted(self) -> Hsla {
        rgb(self.text_muted).into()
    }

    pub fn border(self) -> Hsla {
        rgba(self.border).into()
    }

    pub fn border_strong(self) -> Hsla {
        rgba(self.border_strong).into()
    }

    pub fn accent(self) -> Hsla {
        rgb(self.accent).into()
    }

    pub fn accent_bright(self) -> Hsla {
        rgb(self.accent_bright).into()
    }

    pub fn accent_soft(self) -> Hsla {
        rgba(self.accent_soft).into()
    }

    pub fn cyan(self) -> Hsla {
        rgb(self.cyan).into()
    }

    pub fn cyan_soft(self) -> Hsla {
        rgba(self.cyan_soft).into()
    }

    pub fn agent(self) -> Hsla {
        rgb(self.agent).into()
    }

    pub fn agent_soft(self) -> Hsla {
        rgba(self.agent_soft).into()
    }

    pub fn ok(self) -> Hsla {
        rgb(self.ok).into()
    }

    pub fn ok_soft(self) -> Hsla {
        rgba(self.ok_soft).into()
    }

    pub fn warn(self) -> Hsla {
        rgb(self.warn).into()
    }

    pub fn warn_soft(self) -> Hsla {
        rgba(self.warn_soft).into()
    }

    pub fn danger(self) -> Hsla {
        rgb(self.danger).into()
    }

    pub fn danger_soft(self) -> Hsla {
        rgba(self.danger_soft).into()
    }
}

impl Default for HarborTheme {
    fn default() -> Self {
        Self::obsidian()
    }
}

/// Applies Harbor's Obsidian palette to both [`HarborTheme`] and `gpui-component`'s [`Theme`].
pub fn apply_obsidian_theme(cx: &mut App) {
    let palette = HarborTheme::obsidian();
    cx.set_global(palette);

    // Switch component registry to dark first, then customize tokens in a second update
    // so the mode reload does not overwrite our Obsidian colors.
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |theme| {
        theme.colors.background = palette.bg_app();
        theme.colors.foreground = palette.text_primary();
        theme.colors.primary = palette.accent();
        theme.colors.primary_hover = palette.accent_bright();
        theme.colors.primary_active = palette.accent();
        theme.colors.primary_foreground = rgb(0xFFFFFF).into();
        theme.colors.secondary = palette.bg_elevated();
        theme.colors.secondary_hover = rgba(0xFFFF_FF14).into();
        theme.colors.secondary_active = rgba(0xFFFF_FF1E).into();
        theme.colors.secondary_foreground = palette.text_primary();
        theme.colors.accent = palette.accent_soft();
        theme.colors.accent_foreground = palette.text_primary();
        theme.colors.border = palette.border();
        theme.colors.input = palette.border_strong();
        theme.colors.muted = palette.bg_subtle();
        theme.colors.muted_foreground = palette.text_muted();
        theme.colors.popover = palette.bg_modal();
        theme.colors.popover_foreground = palette.text_primary();
        theme.colors.danger = palette.danger();
        theme.colors.danger_hover = rgb(0xFB8A8A).into();
        theme.colors.danger_active = rgb(0xEF4444).into();
        theme.colors.danger_foreground = rgb(0xFFFFFF).into();
        theme.colors.success = palette.ok();
        theme.colors.success_foreground = rgb(0x090A0D).into();
        theme.colors.warning = palette.warn();
        theme.colors.warning_foreground = rgb(0x090A0D).into();
        theme.colors.info = palette.cyan();
        theme.colors.info_foreground = rgb(0x090A0D).into();
        theme.colors.ring = palette.accent_bright();
        theme.colors.caret = palette.cyan();
        theme.colors.selection = rgba(0x5E6A_D255).into();
        theme.colors.sidebar = palette.bg_sidebar();
        theme.colors.sidebar_border = palette.border();
        theme.colors.sidebar_foreground = palette.text_primary();
        theme.colors.list = palette.bg_app();
        theme.colors.list_hover = palette.bg_hover();
        theme.colors.list_active = palette.bg_active();
        theme.colors.list_active_border = rgba(0x7C87_F252).into();
        theme.colors.list_head = palette.bg_subtle();
        theme.colors.button = palette.bg_elevated();
        theme.colors.button_hover = rgba(0xFFFF_FF14).into();
        theme.colors.button_active = rgba(0xFFFF_FF1F).into();
        theme.colors.button_foreground = palette.text_primary();
        theme.colors.button_primary = palette.accent();
        theme.colors.button_primary_hover = palette.accent_bright();
        theme.colors.button_primary_active = palette.accent();
        theme.colors.button_primary_foreground = rgb(0xFFFFFF).into();
        theme.colors.button_secondary = palette.bg_elevated();
        theme.colors.button_secondary_hover = rgba(0xFFFF_FF14).into();
        theme.colors.button_secondary_active = rgba(0xFFFF_FF1F).into();
        theme.colors.button_secondary_foreground = palette.text_primary();
        theme.colors.button_danger = palette.danger();
        theme.colors.button_danger_hover = rgb(0xFB8A8A).into();
        theme.colors.button_danger_active = rgb(0xEF4444).into();
        theme.colors.button_danger_foreground = rgb(0xFFFFFF).into();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn obsidian_palette_matches_approved_prototype_03() {
        let theme = HarborTheme::obsidian();
        assert_eq!(theme.bg_app, 0x0B0C0F);
        assert_eq!(theme.bg_sidebar, 0x111318);
        assert_eq!(theme.bg_elevated, 0x14171D);
        assert_eq!(theme.bg_subtle, 0x0F1116);
        assert_eq!(theme.bg_term, 0x090A0D);
        assert_eq!(theme.bg_term_bar, 0x101218);
        assert_eq!(theme.text_primary, 0xECEFF4);
        assert_eq!(theme.text_secondary, 0xA6AFBF);
        assert_eq!(theme.text_muted, 0x6A7285);
        assert_eq!(theme.accent, 0x5E6AD2);
        assert_eq!(theme.accent_bright, 0x7C87F2);
        assert_eq!(theme.cyan, 0x38BDF8);
        assert_eq!(theme.agent, 0xA78BFA);
        assert_eq!(theme.ok, 0x34D399);
        assert_eq!(theme.warn, 0xFBBF24);
        assert_eq!(theme.danger, 0xF87171);
    }

    #[test]
    fn default_theme_is_obsidian() {
        assert_eq!(HarborTheme::default(), HarborTheme::obsidian());
    }
}
