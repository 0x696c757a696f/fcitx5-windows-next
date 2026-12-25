#![deny(unsafe_op_in_unsafe_fn)]

//! The candidate window host: what it shows, where, and how a click or a key changes it.

use super::*;

// ---------------------------------------------------------------------------
// Host state
// ---------------------------------------------------------------------------
pub(super) struct Host {
    pub(super) model: CandidateModel,
    pub(super) presentation: CandidatePresentationState,
    pub(super) scroll: CandidateScrollState,
    pub(super) click_guard: CandidateClickGuardState,
    pub(super) focus_watch: CandidateFocusWatchState,
    pub(super) pointer: CandidatePointerState,
    pub(super) arena: CandidateVisualArena,
    pub(super) measure: fcitx5_candidate_core::renderer::MeasureEngine,
    pub(super) window: *mut c_void,
    pub(super) item_rects: Vec<FRect>,
    pub(super) visible_indices: Vec<usize>,
    pub(super) has_scrollbar: bool,
    pub(super) font_dpi_scale: f32,
    pub(super) selection_inflate_x: f32,
    pub(super) selection_inflate_y: f32,
    pub(super) resolved_horizontal: bool,
    pub(super) preedit_panel_text: Vec<u8>,
    pub(super) preedit_panel_rect: Option<(f32, f32, f32, f32)>,
    pub(super) preedit_divider_y: f32,
    pub(super) candidate_top: f32,
    pub(super) viewport_offset: Option<(f32, f32)>,
    pub(super) content_size: FSize,
    pub(super) measure_max_width: f32,
    pub(super) anchor_stride: usize,
    pub(super) candidate_page_size: u32,
    pub(super) last_caret: FrameCaret,
    pub(super) content_locale_utf8: String,
    pub(super) dwrite_locale: Vec<u16>,
    pub(super) visual_config: VisualConfig,
    pub(super) safe_mode: bool,
    pub(super) interaction_test: bool,
    pub(super) candidate_client: Option<CandidateSelectClient>,
    pub(super) captured_test_intent: Option<Fcitx5CandidateSelectionIntent>,
    pub(super) target_foreground: *mut c_void,
    /// Local index of the candidate under the mouse pointer. An index past the candidates is
    /// a page arrow: the previous one first, then the next.
    pub(super) hovered: Option<usize>,
    pub(super) pager: Option<Pager>,
    /// Test-only record of when frames were shown; `None` outside the latency measurement.
    pub(super) frame_times: Option<FrameTimes>,
    pub(super) tracking_mouse_leave: bool,
    /// Refreshed on system setting changes instead of queried every paint.
    pub(super) high_contrast: bool,
    /// Shadow of the frame on screen. The window is larger than the panel by its margin on
    /// every side; layout and hit testing stay in panel coordinates.
    pub(super) shadow: Option<PanelShadow>,
}

impl Host {
    pub(super) fn new(safe_mode: bool, interaction_test: bool) -> Option<Box<Self>> {
        let visual_config = load_visual_config(safe_mode)?;
        let candidate_client = if interaction_test {
            None
        } else {
            let identity = CurrentUserRuntimeIdentity::current()?;
            let engine = identity
                .executable_path()
                .parent()?
                .join("fcitx5-engine.exe");
            let generation = current_runtime_generation_for_current_process();
            let pipe_name = identity.local_endpoint_name(&generation, "engine")?;
            let pipe_units = os_to_wide(pipe_name.as_os_str())?;
            let engine_units = wide(&engine.to_string_lossy());
            CandidateSelectClient::new(pipe_units, engine_units)
        };
        Some(Box::new(Self {
            model: CandidateModel::default(),
            presentation: CandidatePresentationState::default(),
            scroll: CandidateScrollState::default(),
            click_guard: CandidateClickGuardState::default(),
            focus_watch: CandidateFocusWatchState::default(),
            pointer: CandidatePointerState::default(),
            arena: CandidateVisualArena::new(),
            measure: fcitx5_candidate_core::renderer::MeasureEngine::new(),
            window: ptr::null_mut(),
            item_rects: Vec::new(),
            visible_indices: Vec::new(),
            has_scrollbar: false,
            font_dpi_scale: 1.0,
            selection_inflate_x: 0.0,
            selection_inflate_y: 0.0,
            resolved_horizontal: false,
            preedit_panel_text: Vec::new(),
            preedit_panel_rect: None,
            preedit_divider_y: 0.0,
            candidate_top: 0.0,
            viewport_offset: None,
            content_size: FSize::default(),
            measure_max_width: 0.0,
            anchor_stride: 1,
            candidate_page_size: 0,
            last_caret: FrameCaret::default(),
            content_locale_utf8: String::new(),
            dwrite_locale: default_dwrite_locale(),
            visual_config,
            safe_mode,
            interaction_test,
            candidate_client,
            captured_test_intent: None,
            target_foreground: ptr::null_mut(),
            hovered: None,
            pager: None,
            frame_times: FrameTimes::from_environment(),
            tracking_mouse_leave: false,
            high_contrast: system_high_contrast(),
            shadow: None,
        }))
    }

    pub(super) fn apply_content_locale(&mut self, locale: &[u8]) {
        self.content_locale_utf8 = if content_locale_valid(locale) {
            String::from_utf8_lossy(locale).into_owned()
        } else {
            String::new()
        };
        let next = content_locale_or_default(self.content_locale_utf8.as_bytes());
        if wide_eq_ordinal(&self.dwrite_locale, &next) {
            return;
        }
        self.dwrite_locale = next;
    }

    pub(super) fn update(&mut self, response: &KeyResponse) {
        self.apply_content_locale(&response.content_locale_utf8);
        self.measure.set_family(&self.visual_config.font_family);
        if response.caret.valid {
            self.last_caret = FrameCaret {
                left: response.caret.left as f32,
                top: response.caret.top as f32,
                right: response.caret.right as f32,
                bottom: response.caret.bottom as f32,
                dpi: response.caret.dpi as f32,
                valid: true,
            };
        }
        let requested_font_scale = self.last_caret.dpi / 96.0;
        if requested_font_scale != self.font_dpi_scale {
            self.font_dpi_scale = requested_font_scale;
        }
        self.item_rects.clear();
        self.hovered = None;
        self.pager = None;
        self.visible_indices.clear();
        self.has_scrollbar = false;
        self.preedit_panel_text.clear();
        self.preedit_panel_rect = None;
        self.preedit_divider_y = 0.0;

        let caret_point = Point {
            x: self.last_caret.left as i32,
            y: self.last_caret.top as i32,
        };
        let mut monitor_info = MonitorInfo {
            cb_size: std::mem::size_of::<MonitorInfo>() as u32,
            monitor: Rect::default(),
            work: Rect::default(),
            flags: 0,
        };
        // SAFETY: monitor_info is initialized with its size and writable.
        unsafe {
            let monitor = MonitorFromPoint(caret_point, MONITOR_DEFAULTTONEAREST);
            GetMonitorInfoW(monitor, &mut monitor_info);
        }
        let work_area = FRect {
            left: monitor_info.work.left as f32,
            top: monitor_info.work.top as f32,
            right: monitor_info.work.right as f32,
            bottom: monitor_info.work.bottom as f32,
        };
        let focus_pid = if self.interaction_test {
            std::process::id()
        } else {
            let mut process_id = 0_u32;
            // SAFETY: process_id is a valid writable DWORD.
            unsafe {
                let foreground = GetForegroundWindow();
                if !foreground.is_null() {
                    GetWindowThreadProcessId(foreground, &mut process_id);
                }
            }
            process_id
        };
        let config = FrameConfig {
            orientation: self.visual_config.orientation,
            overflow: self.visual_config.overflow,
            writing: self.visual_config.writing,
            preedit_panel: self.visual_config.preedit_panel,
            label_style: self.visual_config.label_style,
            label_visible: self.visual_config.label_visible,
            scroll_mode: self.visual_config.scroll_mode,
            max_width_dip: self.visual_config.max_width_dip,
            padding_x_dip: self.visual_config.padding_x_dip,
            padding_y_dip: self.visual_config.padding_y_dip,
            row_gap_dip: self.visual_config.row_gap_dip,
            column_gap_dip: self.visual_config.column_gap_dip,
            item_padding_x_dip: self.visual_config.item_padding_x_dip,
            item_padding_y_dip: self.visual_config.item_padding_y_dip,
            label_gap_dip: self.visual_config.label_gap_dip,
            font_size_dip: self.visual_config.font_size_dip,
            label_font_scale: self.visual_config.label_font_scale,
            annotation_font_scale: self.visual_config.annotation_font_scale,
        };
        let mut state = FrameState {
            model: &mut self.model,
            presentation: &mut self.presentation,
            scroll: &mut self.scroll,
            click_guard: &mut self.click_guard,
            focus_watch: &mut self.focus_watch,
            arena: &mut self.arena,
            measure: &mut self.measure,
            content_locale: &self.content_locale_utf8,
            configured_labels: &self.visual_config.labels,
        };
        let outcome = frame_update(
            &mut state,
            config,
            response,
            &mut self.last_caret,
            work_area,
            focus_pid,
        );
        let outputs = match outcome {
            FrameUpdateOutcome::Ignored => return,
            FrameUpdateOutcome::Dismiss => {
                self.dismiss_presentation();
                return;
            }
            FrameUpdateOutcome::HidePopup => {
                self.hide_popup();
                return;
            }
            FrameUpdateOutcome::Proceed(outputs) => outputs,
        };
        self.item_rects = outputs.item_rects;
        if !outputs.horizontal
            && !self.visual_config.scroll_mode
            && matches!(self.visual_config.writing, FrameWriting::Horizontal)
        {
            widen_list_rows(&mut self.item_rects, outputs.window_width);
        }
        self.visible_indices = outputs.visible_indices;
        self.pager = outputs.pager;
        self.has_scrollbar = outputs.has_scrollbar;
        self.font_dpi_scale = outputs.font_scale;
        // High contrast keeps hard edges, as the system's own windows do there.
        self.shadow = (self.visual_config.shadow && !self.high_contrast)
            .then(|| PanelShadow::for_scale(outputs.font_scale));
        self.selection_inflate_x = outputs.selection_inflate_x;
        self.selection_inflate_y = outputs.selection_inflate_y;
        self.resolved_horizontal = outputs.horizontal;
        self.candidate_top = outputs.candidate_top;
        self.viewport_offset = outputs.viewport_offset;
        self.content_size = outputs.content_size;
        self.measure_max_width = outputs.measure_max_width;
        self.anchor_stride = outputs.anchor_stride;
        self.preedit_panel_rect = outputs
            .preedit_panel
            .map(|rect| (rect.left, rect.top, rect.right, rect.bottom));
        self.preedit_divider_y = outputs.preedit_divider_y;
        self.preedit_panel_text = if self.preedit_panel_rect.is_some() {
            outputs.preedit_utf8
        } else {
            Vec::new()
        };
        self.candidate_page_size = response.candidate_page_size;
        self.target_foreground =
            // SAFETY: plain Win32 query.
            unsafe { GetForegroundWindow() };
        let window = self.window;
        let margin = self.shadow_margin();
        // The new frame goes in together with its position and size, before the
        // window shows, so stale pixels never appear for a frame.
        self.present_at(&Rect {
            left: outputs.window_left as i32,
            top: outputs.window_top as i32,
            right: outputs.window_left as i32 + outputs.window_width as i32,
            bottom: outputs.window_top as i32 + outputs.window_height as i32,
        });
        // SAFETY: window is a valid HWND created by the Rust window host.
        unsafe {
            // The focus watch only runs while the window shows, so a hidden
            // candidate window never wakes the process.
            if IsWindowVisible(window) == 0 {
                SetTimer(
                    window,
                    K_FOCUS_WATCH_TIMER,
                    K_FOCUS_WATCH_INTERVAL_MS,
                    ptr::null_mut(),
                );
            }
            SetWindowPos(
                window,
                HWND_TOPMOST,
                outputs.window_left as i32 - margin,
                outputs.window_top as i32 - margin,
                outputs.window_width as i32 + margin * 2,
                outputs.window_height as i32 + margin * 2,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        if let Some(frame_times) = self.frame_times.as_mut() {
            frame_times.shown(response.metadata.revision);
        }
    }

    /// Scrolls the candidate viewport one wheel step and moves the item rects
    /// with it, so paint and hit testing keep agreeing without a relayout.
    pub(super) fn scroll_viewport(&mut self, delta: i32) {
        let Some((dx, dy)) = self.viewport_offset else {
            return;
        };
        let Some(client) = self.panel_bounds() else {
            return;
        };
        let extent_x = (client.right - client.left) as f32;
        let extent_y = (client.bottom - client.top) as f32 - self.candidate_top;
        let vertical = self.content_size.height > extent_y + 0.5;
        let (current, max) = if vertical {
            (dy, self.content_size.height - extent_y)
        } else {
            (dx, self.content_size.width - extent_x)
        };
        let next = self.scroll.wheel_viewport(current, max, delta);
        let shift = next - current;
        self.hovered = None;
        for rect in &mut self.item_rects {
            if vertical {
                rect.top -= shift;
                rect.bottom -= shift;
            } else {
                rect.left -= shift;
                rect.right -= shift;
            }
        }
        self.viewport_offset = Some(if vertical { (dx, next) } else { (next, dy) });
    }

    pub(super) fn hide_popup(&mut self) {
        let window = self.window;
        // SAFETY: window is a valid HWND.
        unsafe {
            ShowWindow(window, SW_HIDE);
            if GetCapture() == window {
                ReleaseCapture();
            }
            KillTimer(window, K_CLICK_GUARD_TIMER);
            KillTimer(window, K_FOCUS_WATCH_TIMER);
        }
        self.pointer.clear();
        self.click_guard.clear();
        if let Some(frame_times) = self.frame_times.as_mut() {
            frame_times.flush();
        }
    }

    pub(super) fn dismiss_presentation(&mut self) {
        self.hide_popup();
        self.presentation.reset();
        self.model.reset();
        self.item_rects.clear();
        self.hovered = None;
        self.pager = None;
        self.visible_indices.clear();
        self.has_scrollbar = false;
        self.preedit_panel_text.clear();
        self.preedit_panel_rect = None;
        self.preedit_divider_y = 0.0;
        self.candidate_top = 0.0;
        self.viewport_offset = None;
        self.resolved_horizontal = false;
        self.target_foreground = ptr::null_mut();
        self.focus_watch.reset();
    }

    pub(super) fn focus_target_process_id(&self) -> u32 {
        self.focus_watch.target()
    }

    pub(super) fn foreground_target_is_valid(&self) -> bool {
        let mut process_id = 0_u32;
        // SAFETY: process_id is a valid writable DWORD.
        unsafe {
            let foreground = GetForegroundWindow();
            if !foreground.is_null() {
                GetWindowThreadProcessId(foreground, &mut process_id);
            }
        }
        self.focus_watch.is_valid(process_id, self.interaction_test)
    }

    /// What is under a window-local point: a candidate's local index, or past those the
    /// previous-page arrow and then the next-page arrow.
    /// The candidate or page arrow under a point given in window client coordinates.
    pub(super) fn hit_test_client(&self, x: f32, y: f32) -> Option<usize> {
        let margin = self.shadow_margin() as f32;
        self.hit_test(x - margin, y - margin)
    }

    pub(super) fn hit_test(&self, x: f32, y: f32) -> Option<usize> {
        hit_test_candidate(&self.item_rects, x, y).or_else(|| {
            let turn = self.pager?.hit(x, y)?;
            Some(self.item_rects.len() + usize::from(turn == PageTurn::Next))
        })
    }

    fn page_turn_at(&self, local_index: usize) -> Option<PageTurn> {
        let pager = self.pager?;
        match local_index.checked_sub(self.item_rects.len())? {
            0 if pager.has_previous => Some(PageTurn::Previous),
            1 if pager.has_next => Some(PageTurn::Next),
            _ => None,
        }
    }

    /// Sends the engine the choice of a candidate, or a page turn for an arrow's index.
    pub(super) fn dispatch_candidate(&mut self, local_index: usize) -> bool {
        if !self.foreground_target_is_valid() {
            return false;
        }
        let turn = self.page_turn_at(local_index);
        let Some(current) = self.model.semantic_snapshot() else {
            return false;
        };
        let candidate_id = if let Some(turn) = turn {
            turn.candidate_id(current.identity.composition_id)
        } else {
            let Some(candidate) = self
                .visible_indices
                .get(local_index)
                .and_then(|index| current.candidates.get(*index))
            else {
                return false;
            };
            candidate.id
        };
        let intent = fcitx5_candidate_selection_intent(
            self.focus_target_process_id(),
            current.identity.engine_epoch,
            current.identity.context_id,
            current.identity.composition_id,
            current.identity.revision,
            candidate_id,
        );
        if !selection_intent_valid(intent) {
            return false;
        }
        if !self.click_guard.begin() {
            return false;
        }
        let window = self.window;
        // SAFETY: window is a valid HWND.
        unsafe {
            SetTimer(
                window,
                K_CLICK_GUARD_TIMER,
                K_CLICK_GUARD_INTERVAL_MS,
                ptr::null_mut(),
            );
        }
        if self.interaction_test {
            self.captured_test_intent = Some(intent);
            return true;
        }
        let Some(client) = self.candidate_client.as_mut() else {
            self.click_guard.clear();
            // SAFETY: window is a valid HWND.
            unsafe { KillTimer(window, K_CLICK_GUARD_TIMER) };
            return false;
        };
        if !client.select(
            intent.target_process_id,
            intent.engine_epoch,
            intent.context_id,
            intent.composition_id,
            intent.revision,
            intent.candidate_id,
        ) {
            self.click_guard.clear();
            // SAFETY: window is a valid HWND.
            unsafe { KillTimer(window, K_CLICK_GUARD_TIMER) };
            return false;
        }
        true
    }

    // -- paint --------------------------------------------------------------
    /// Repaints the window where it is.
    pub(super) fn paint_once(&mut self) -> bool {
        self.panel_bounds()
            .is_none_or(|bounds| self.present_at(&bounds))
    }

    /// Width of the shadow border around the panel in the window on screen.
    pub(super) fn shadow_margin(&self) -> i32 {
        self.shadow.map_or(0, |shadow| shadow.margin)
    }

    /// The panel's rectangle on screen: the window without its shadow border.
    pub(super) fn panel_bounds(&self) -> Option<Rect> {
        let mut bounds = Rect::default();
        // SAFETY: window is a valid HWND and bounds a valid writable RECT.
        if unsafe { GetWindowRect(self.window, &mut bounds) } == 0 {
            return None;
        }
        let margin = self.shadow_margin();
        Some(Rect {
            left: bounds.left + margin,
            top: bounds.top + margin,
            right: bounds.right - margin,
            bottom: bounds.bottom - margin,
        })
    }

    /// Puts the current frame on screen at `bounds`. Without candidates there
    /// is nothing to show and the window keeps its content.
    pub(super) fn present_at(&self, bounds: &Rect) -> bool {
        let opacity = if self.interaction_test {
            1.0
        } else {
            self.visual_config.opacity.clamp(0.2, 1.0)
        };
        self.with_frame(
            bounds.right - bounds.left,
            bounds.bottom - bounds.top,
            |frame| {
                // SAFETY: window is the live layered HWND of this thread.
                unsafe { present_frame(frame, self.window, bounds.left, bounds.top, opacity) }
            },
        )
        .unwrap_or(true)
    }

    pub(super) fn set_hovered(&mut self, hovered: Option<usize>) {
        if self.hovered == hovered {
            return;
        }
        self.hovered = hovered;
        self.paint_once();
    }

    /// Runs `draw` with the current frame laid out for a window of this size.
    pub(super) fn with_frame<R>(
        &self,
        width: i32,
        height: i32,
        draw: impl FnOnce(&FramePaint<'_>) -> R,
    ) -> Option<R> {
        if width <= 0 || height <= 0 || self.arena.built_outputs().is_empty() {
            return None;
        }
        let scale = self.font_dpi_scale;
        let high_contrast = self.high_contrast;
        let colors = &self.visual_config.colors;
        let resolved: Fcitx5CandidateResolvedColors = resolve_paint_colors(
            PaintColors::to_config_color(colors.background),
            PaintColors::to_config_color(colors.candidate_text),
            PaintColors::to_config_color(colors.selected_background),
            PaintColors::to_config_color(colors.selected_candidate_text),
            PaintColors::to_config_color(colors.comment_text),
            PaintColors::to_config_color(colors.border),
            PaintColors::to_config_color(colors.preedit_text),
            high_contrast,
        );
        let secondary = resolve_secondary_colors(
            PaintColors::to_config_color(colors.label_text),
            PaintColors::to_config_color(colors.selected_label_text),
            PaintColors::to_config_color(colors.selected_comment_text),
            resolved.selected_background,
            high_contrast,
        );
        let c = &resolved;
        let vc = &self.visual_config;
        // A theme's hover color applies as written; without one the renderer derives a tint.
        let bytes = |color: Option<Rgba>| {
            color.map_or([0; 4], |color| {
                let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
                [byte(color.r), byte(color.g), byte(color.b), byte(color.a)]
            })
        };
        let hover = bytes(vc.colors.hover_background);
        // The mark is the theme's accent; high contrast keeps to the system's selection.
        let mark = bytes(vc.colors.selected_mark.filter(|_| !high_contrast));
        let theme = Fcitx5CandidateRenderThemeInput {
            background_r: c.background[0],
            background_g: c.background[1],
            background_b: c.background[2],
            text_r: c.text[0],
            text_g: c.text[1],
            text_b: c.text[2],
            selected_background_r: c.selected_background[0],
            selected_background_g: c.selected_background[1],
            selected_background_b: c.selected_background[2],
            selected_text_r: c.selected_text[0],
            selected_text_g: c.selected_text[1],
            selected_text_b: c.selected_text[2],
            comment_r: c.comment[0],
            comment_g: c.comment[1],
            comment_b: c.comment[2],
            label_r: secondary.label[0],
            label_g: secondary.label[1],
            label_b: secondary.label[2],
            selected_label_r: secondary.selected_label[0],
            selected_label_g: secondary.selected_label[1],
            selected_label_b: secondary.selected_label[2],
            selected_comment_r: secondary.selected_comment[0],
            selected_comment_g: secondary.selected_comment[1],
            selected_comment_b: secondary.selected_comment[2],
            border_r: c.border[0],
            border_g: c.border[1],
            border_b: c.border[2],
            scrollbar_r: c.border[0],
            scrollbar_g: c.border[1],
            scrollbar_b: c.border[2],
            preedit_background_r: c.background[0],
            preedit_background_g: c.background[1],
            preedit_background_b: c.background[2],
            preedit_text_r: c.preedit_text[0],
            preedit_text_g: c.preedit_text[1],
            preedit_text_b: c.preedit_text[2],
            hover_r: hover[0],
            hover_g: hover[1],
            hover_b: hover[2],
            hover_a: hover[3],
            mark_r: mark[0],
            mark_g: mark[1],
            mark_b: mark[2],
            mark_a: mark[3],
            selection_inflate_x: self.selection_inflate_x,
            selection_inflate_y: self.selection_inflate_y,
            corner_radius: device_corner_radius(vc.corner_radius_dip, scale),
        };
        let built: &[Fcitx5CandidateVisualBuildOutput] = self.arena.built_outputs();
        let candidates: Vec<CandidateRenderData> = self
            .visible_indices
            .iter()
            .filter_map(|index| built.get(*index))
            .map(|output| CandidateRenderData {
                label: output.label.clone(),
                reserved_label: output.reserved_label.clone(),
                text: output.text.clone(),
                comment: output.comment.clone(),
            })
            .collect();
        if candidates.len() != self.item_rects.len() {
            return None;
        }
        let presentation_output = self.presentation.output();
        let selected = (presentation_output.has_selected != 0)
            .then(|| {
                self.visible_indices
                    .iter()
                    .position(|index| *index == presentation_output.selected)
            })
            .flatten();
        let preedit = String::from_utf8_lossy(&self.preedit_panel_text);
        let frame = FramePaint {
            candidates: &candidates,
            item_rects: &self.item_rects,
            window_width: width as f32,
            window_height: height as f32,
            candidate_top: self.candidate_top,
            viewport_offset: self.viewport_offset,
            content_size: self.content_size,
            writing: match vc.writing {
                FrameWriting::VerticalRl => AxisWritingMode::VerticalRl,
                FrameWriting::VerticalLr => AxisWritingMode::VerticalLr,
                FrameWriting::Horizontal => AxisWritingMode::Horizontal,
            },
            theme,
            // Host::update already converted the DIP configuration to device
            // pixels, so paint measures at scale 1.0 exactly like the frame.
            geometry: RenderGeometry {
                font_size: vc.font_size_dip * scale,
                label_font_size: vc.font_size_dip * vc.label_font_scale * scale,
                comment_font_size: vc.font_size_dip * vc.annotation_font_scale * scale,
                label_gap: vc.label_gap_dip * scale,
                item_padding_x: vc.item_padding_x_dip * scale,
                item_padding_y: vc.item_padding_y_dip * scale,
                preedit_height: self.candidate_top,
                scroll_mode: vc.scroll_mode,
                max_width: self.measure_max_width,
                window_padding_x: vc.padding_x_dip * scale,
                window_padding_y: vc.padding_y_dip * scale,
                anchor_stride: self.anchor_stride,
            },
            preedit: Some(preedit.as_ref()),
            font_family: self.measure.family(),
            high_contrast,
            selected,
            hovered: self
                .hovered
                .filter(|index| *index < self.item_rects.len() && Some(*index) != selected),
            pager: self.pager,
            pager_hovered: self.hovered.and_then(|index| self.page_turn_at(index)),
            shadow: self.shadow,
        };
        Some(draw(&frame))
    }

    pub(super) fn paint_to_device_context(&self, dc: *mut c_void) {
        if dc.is_null() {
            return;
        }
        let Some(panel) = self.panel_bounds() else {
            return;
        };
        let (width, height) = (panel.right - panel.left, panel.bottom - panel.top);
        self.with_frame(width, height, |frame| {
            // SAFETY: dc is the live DC the caller asked to print into.
            unsafe { render_frame_to_dc(frame, dc, width, height) }
        });
    }
}

/// Makes every row of a one-column list as wide as the window allows, mirroring its left
/// margin, so the selection and the pointer target span the row instead of hugging each
/// candidate's own text. Rows that do not share a left edge are not a list and stay as they are.
pub(super) fn widen_list_rows(rects: &mut [FRect], window_width: f32) {
    let Some(left) = rects.first().map(|rect| rect.left) else {
        return;
    };
    if rects.iter().any(|rect| (rect.left - left).abs() > 0.5) {
        return;
    }
    let right = window_width - left;
    for rect in rects {
        rect.right = rect.right.max(right);
    }
}

impl Host {
    pub(super) fn caret_rect_from_last(&self) -> CaretRect {
        CaretRect {
            valid: self.last_caret.valid,
            left: self.last_caret.left as i32,
            top: self.last_caret.top as i32,
            right: self.last_caret.right as i32,
            bottom: self.last_caret.bottom as i32,
            dpi: self.last_caret.dpi as u32,
        }
    }
}
