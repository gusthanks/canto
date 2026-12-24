//! What the theme engine's CSS does on screen.

use super::*;

gtk_tests! {
    dimmed_text_reads_in_the_light_look => assert_dimmed_text_reads_in_the_light_look,
}

/// The contrast between the darkest pixel inside `label` (a glyph's core)
/// and the window's background next to it.
fn text_contrast(window: &gtk::Window, label: &gtk::Label) -> f64 {
    use crate::app::theme::{relative_luminance, wcag_contrast_ratio};

    let pixels = pixels_in(window, label.upcast_ref());
    let rgb = |px: &[u8]| (px[0], px[1], px[2]);
    // The first pixel is the label's top left corner: background
    let background = rgb(&pixels[..4]);
    let text = pixels
        .chunks_exact(4)
        .map(rgb)
        .min_by(|a, b| {
            relative_luminance(a.0, a.1, a.2).total_cmp(&relative_luminance(b.0, b.1, b.2))
        })
        .unwrap_or(background);
    wcag_contrast_ratio(text, background)
}

/// In the light look libadwaita's secondary ("dimmed") text is under the
/// 4.5:1 the project asks of text, and the theme engine's `--dim-opacity`
/// (`dim_opacity_css`) brings it there. Measured on a render, so it also
/// proves that this libadwaita takes the variable from the app's CSS.
/// Renders "dimmed-text-light".
fn assert_dimmed_text_reads_in_the_light_look() {
    libadwaita::StyleManager::default().set_color_scheme(libadwaita::ColorScheme::ForceLight);
    no_animations();
    let label = gtk::Label::new(Some("Secondary text"));
    label.add_css_class("title-1");
    label.add_css_class("dimmed");
    label.set_margin_top(24);
    label.set_margin_bottom(24);
    label.set_margin_start(24);
    label.set_margin_end(24);
    let window = gtk::Window::new();
    window.set_default_size(420, 140);
    window.set_child(Some(&label));
    window.present();
    wait_mapped(&label, 300);
    wait_frames(&label, 2);

    let before = text_contrast(&window, &label);
    check(
        "libadwaita's own dimmed text is under 4.5:1 in the light look (the defect)",
        before > 2.0 && before < 4.5,
        format!("{before:.2}:1"),
    );

    let css = crate::app::theme::dim_opacity_css(None, false).unwrap_or_default();
    let provider = gtk::CssProvider::new();
    provider.load_from_string(&css);
    let display = gtk::prelude::WidgetExt::display(&window);
    gtk::style_context_add_provider_for_display(
        &display,
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
    );
    pump(300);
    wait_frames(&label, 2);

    let after = text_contrast(&window, &label);
    check(
        "with the theme's dim opacity it reaches 4.5:1 (0.1 allowed for rounding)",
        after >= 4.4,
        format!("{after:.2}:1 with {:?}", css.trim()),
    );
    distinct_colors(window.upcast_ref(), "dimmed-text-light");

    gtk::style_context_remove_provider_for_display(&display, &provider);
    window.destroy();
}
