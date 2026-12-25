//! Paints a laid-out candidate frame: theme conversion, bitmap render and DC blit.

#![deny(unsafe_op_in_unsafe_fn)]

use super::*;

#[cfg(windows)]
fn render_theme(theme: &Fcitx5CandidateRenderThemeInput) -> renderer::RenderTheme {
    renderer::RenderTheme {
        background: RenderColor::rgba(
            theme.background_r,
            theme.background_g,
            theme.background_b,
            255,
        ),
        text: RenderColor::rgba(theme.text_r, theme.text_g, theme.text_b, 255),
        selected_background: RenderColor::rgba(
            theme.selected_background_r,
            theme.selected_background_g,
            theme.selected_background_b,
            255,
        ),
        selected_text: RenderColor::rgba(
            theme.selected_text_r,
            theme.selected_text_g,
            theme.selected_text_b,
            255,
        ),
        comment_color: RenderColor::rgba(theme.comment_r, theme.comment_g, theme.comment_b, 255),
        label: RenderColor::rgba(theme.label_r, theme.label_g, theme.label_b, 255),
        selected_label: RenderColor::rgba(
            theme.selected_label_r,
            theme.selected_label_g,
            theme.selected_label_b,
            255,
        ),
        selected_comment: RenderColor::rgba(
            theme.selected_comment_r,
            theme.selected_comment_g,
            theme.selected_comment_b,
            255,
        ),
        border: RenderColor::rgba(theme.border_r, theme.border_g, theme.border_b, 255),
        scrollbar: RenderColor::rgba(theme.scrollbar_r, theme.scrollbar_g, theme.scrollbar_b, 255),
        preedit_background: RenderColor::rgba(
            theme.preedit_background_r,
            theme.preedit_background_g,
            theme.preedit_background_b,
            255,
        ),
        preedit_text: RenderColor::rgba(
            theme.preedit_text_r,
            theme.preedit_text_g,
            theme.preedit_text_b,
            255,
        ),
        hover_background: (theme.hover_a != 0)
            .then(|| RenderColor::rgba(theme.hover_r, theme.hover_g, theme.hover_b, theme.hover_a)),
        selected_mark: (theme.mark_a != 0)
            .then(|| RenderColor::rgba(theme.mark_r, theme.mark_g, theme.mark_b, theme.mark_a)),
        selection_inflate_x: theme.selection_inflate_x,
        selection_inflate_y: theme.selection_inflate_y,
        corner_radius: theme.corner_radius,
    }
}

/// Colors (RGB, alpha forced to 255 by the painter) + selection inflate +
/// corner radius for `render_frame`.
#[cfg(windows)]
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Fcitx5CandidateRenderThemeInput {
    pub background_r: u8,
    pub background_g: u8,
    pub background_b: u8,
    pub text_r: u8,
    pub text_g: u8,
    pub text_b: u8,
    pub selected_background_r: u8,
    pub selected_background_g: u8,
    pub selected_background_b: u8,
    pub selected_text_r: u8,
    pub selected_text_g: u8,
    pub selected_text_b: u8,
    pub comment_r: u8,
    pub comment_g: u8,
    pub comment_b: u8,
    pub label_r: u8,
    pub label_g: u8,
    pub label_b: u8,
    pub selected_label_r: u8,
    pub selected_label_g: u8,
    pub selected_label_b: u8,
    pub selected_comment_r: u8,
    pub selected_comment_g: u8,
    pub selected_comment_b: u8,
    pub border_r: u8,
    pub border_g: u8,
    pub border_b: u8,
    pub scrollbar_r: u8,
    pub scrollbar_g: u8,
    pub scrollbar_b: u8,
    pub preedit_background_r: u8,
    pub preedit_background_g: u8,
    pub preedit_background_b: u8,
    pub preedit_text_r: u8,
    pub preedit_text_g: u8,
    pub preedit_text_b: u8,
    /// Pointer hover fill; an alpha of zero derives it from the selection color.
    pub hover_r: u8,
    pub hover_g: u8,
    pub hover_b: u8,
    pub hover_a: u8,
    /// Accent bar at the leading edge of the selection; an alpha of zero draws none.
    pub mark_r: u8,
    pub mark_g: u8,
    pub mark_b: u8,
    pub mark_a: u8,
    pub selection_inflate_x: f32,
    pub selection_inflate_y: f32,
    pub corner_radius: f32,
}

/// One frame to paint, positioned exactly as the frame update laid it out.
#[cfg(windows)]
pub struct FramePaint<'a> {
    pub candidates: &'a [CandidateRenderData],
    /// Window-local content rects from the frame update, one per candidate.
    pub item_rects: &'a [Rect],
    pub window_width: f32,
    pub window_height: f32,
    /// Window-local y where the candidate area starts, below the preedit row.
    pub candidate_top: f32,
    pub viewport_offset: Option<(f32, f32)>,
    pub content_size: Size,
    pub writing: axis_layout::WritingMode,
    pub theme: Fcitx5CandidateRenderThemeInput,
    pub geometry: RenderGeometry,
    pub preedit: Option<&'a str>,
    /// Must be the family the frame was measured with.
    pub font_family: &'a str,
    pub high_contrast: bool,
    pub selected: Option<usize>,
    /// Candidate under the mouse pointer; never the selected one.
    pub hovered: Option<usize>,
    /// Window-local page arrows and the one under the mouse pointer.
    pub pager: Option<crate::pager::Pager>,
    pub pager_hovered: Option<crate::pager::PageTurn>,
    /// Shadow around the panel when it is put on screen. The window is then larger than the
    /// frame by the shadow's margin on every side.
    pub shadow: Option<crate::shadow::PanelShadow>,
}

/// Paints `frame` into `dc` without laying the candidates out again, so the
/// pixels land on the same rects the window uses for hit testing.
///
/// # Safety
///
/// `dc` must be a live device context for the call.
#[cfg(windows)]
pub unsafe fn render_frame_to_dc(
    frame: &FramePaint<'_>,
    dc: *mut c_void,
    client_width: i32,
    client_height: i32,
) -> bool {
    let render = render_frame(frame);
    if render.pixels.is_empty() {
        return false;
    }
    // SAFETY: `dc` validity is the caller's contract.
    unsafe {
        crate::window_host::blit_bgra_to_dc(
            dc,
            render.pixels.as_ptr(),
            render.pixels.len(),
            render.stride as usize,
            client_width,
            client_height,
        ) != 0
    }
}

/// Paints `frame` and puts it on screen as the whole content of the layered
/// `window`, moved to `left`/`top` and sized to the frame in the same step.
///
/// # Safety
///
/// `window` must be a live layered HWND of this thread.
#[cfg(windows)]
pub unsafe fn present_frame(
    frame: &FramePaint<'_>,
    window: *mut c_void,
    left: i32,
    top: i32,
    opacity: f32,
) -> bool {
    let render = render_frame(frame);
    let opacity = (opacity.clamp(0.0, 1.0) * 255.0) as u8;
    let Some(shadow) = frame.shadow.filter(|_| !render.pixels.is_empty()) else {
        // SAFETY: `window` validity is the caller's contract.
        return unsafe {
            crate::window_host::update_layered_window(
                window,
                left,
                top,
                &render.pixels,
                render.stride as usize,
                opacity,
            )
        };
    };
    let pixels = shadow.surround(
        &render.pixels,
        render.width,
        render.height,
        frame.theme.corner_radius,
    );
    // SAFETY: `window` validity is the caller's contract.
    unsafe {
        crate::window_host::update_layered_window(
            window,
            left - shadow.margin,
            top - shadow.margin,
            &pixels,
            (render.width as usize + shadow.margin as usize * 2) * 4,
            opacity,
        )
    }
}

/// Renders `frame` to a window-sized BGRA bitmap.
#[cfg(windows)]
pub(crate) fn render_frame(frame: &FramePaint<'_>) -> RenderWindowOutput {
    let preedit = frame.preedit.filter(|text| !text.is_empty());
    let candidate_top = if preedit.is_some() {
        frame.candidate_top
    } else {
        0.0
    };
    let window = Rect {
        left: 0.0,
        top: 0.0,
        right: frame.window_width,
        bottom: (frame.window_height - candidate_top).max(0.0),
    };
    // The frame stores content rects; the renderer insets item padding itself.
    let pad_x = frame.geometry.item_padding_x.max(0.0);
    let pad_y = frame.geometry.item_padding_y.max(0.0);
    let items: Vec<axis_layout::AxisLayoutItem> = frame
        .item_rects
        .iter()
        .map(|rect| {
            let rect = Rect {
                left: rect.left - pad_x,
                top: rect.top - pad_y - candidate_top,
                right: rect.right + pad_x,
                bottom: rect.bottom + pad_y - candidate_top,
            };
            axis_layout::AxisLayoutItem {
                rect,
                visible: rect.left < window.right
                    && rect.right > window.left
                    && rect.top < window.bottom
                    && rect.bottom > window.top,
                writing: frame.writing,
            }
        })
        .collect();
    let axis_result = axis_layout::AxisLayoutResult {
        window,
        placement: Placement::Unlocked,
        first_visible: items.iter().position(|item| item.visible).unwrap_or(0),
        items,
        viewport_offset: frame.viewport_offset,
        content_size: frame.content_size,
    };
    let geometry = RenderGeometry {
        preedit_height: candidate_top,
        ..frame.geometry
    };
    renderer::render_candidate_window(&renderer::RenderWindowInput {
        axis_result: &axis_result,
        candidates: frame.candidates,
        theme: &render_theme(&frame.theme),
        geometry: &geometry,
        font_family: frame.font_family,
        preedit,
        dpi_scale: 1.0,
        high_contrast: frame.high_contrast,
        selected: frame.selected,
        hovered: frame.hovered,
        pager: frame.pager,
        pager_hovered: frame.pager_hovered,
    })
}
