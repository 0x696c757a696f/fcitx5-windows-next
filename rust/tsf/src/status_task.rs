//! What the label beside the caret says: the mode or switch that changed, and
//! how a menu entry that takes a while is getting on. Rime deploys and syncs in
//! the background and shows nothing itself, so the label names the entry while
//! it runs and says how it ended.

#![deny(unsafe_op_in_unsafe_fn)]

use fcitx5_protocol_core::{CaretRect, StatusTask};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::WindowsAndMessaging as wam;

use super::input_mode::{user_ui_language, InputModeStatus};
use super::{mode_hint, Fcitx5TsfService_Impl, ModeUpdate};

/// Timer of the service's message-only window.
pub(crate) const STATUS_TASK_TIMER: usize = 0x5354;
/// Shorter than the label stays up, so it does not flicker while waiting.
const POLL_MILLISECONDS: u32 = 500;
/// Compiling large dictionaries can take minutes; after this the label goes
/// away without a verdict.
const MAX_POLLS: u32 = 1200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RunningTask {
    context_id: u64,
    label: String,
    polls: u32,
}

/// What the label says about the menu entry `label`.
pub(crate) fn task_text(language: u16, label: &str, task: StatusTask) -> String {
    const LANG_CHINESE: u16 = 0x04;
    const LANG_JAPANESE: u16 = 0x11;
    const LANG_KOREAN: u16 = 0x12;
    let ended = |chinese: &str, japanese: &str, korean: &str, other: &str| {
        let ending = match language & 0x3ff {
            LANG_CHINESE => chinese,
            LANG_JAPANESE => japanese,
            LANG_KOREAN => korean,
            _ => other,
        };
        format!("{label}{ending}")
    };
    match task {
        StatusTask::Running => format!("{label}…"),
        StatusTask::Failed => {
            let failed = if matches!(language, 0x0404 | 0x0c04 | 0x1404) {
                "失敗"
            } else {
                "失败"
            };
            ended(failed, "に失敗しました", " 실패", ": failed")
        }
        StatusTask::None => ended("完成", "が完了しました", " 완료", ": done"),
    }
}

/// The mouse pointer, where the menu was, for hosts that report no caret.
fn pointer_caret() -> Option<CaretRect> {
    let mut point = POINT::default();
    // SAFETY: `point` is a writable local.
    unsafe { wam::GetCursorPos(&mut point) }.ok()?;
    Some(CaretRect {
        valid: true,
        left: point.x,
        top: point.y,
        right: point.x,
        bottom: point.y,
        dpi: mode_hint::dpi_at(point),
    })
}

impl InputModeStatus {
    /// What to say beside the caret after `previous` became this status: the
    /// new mode, or the switches that turned over. Nothing while the input
    /// method is busy, which has a label of its own.
    pub fn change_text(&self, previous: &Self) -> Option<String> {
        if self.task == StatusTask::Running || previous.task == StatusTask::Running {
            return None;
        }
        if self.hint_text() != previous.hint_text() {
            return Some(self.hint_text());
        }
        if self.states.len() != previous.states.len() {
            return None;
        }
        let changed: Vec<&str> = self
            .states
            .iter()
            .zip(&previous.states)
            .filter(|(now, before)| now.text != before.text)
            .map(|(now, _)| now.text.as_str())
            .collect();
        (!changed.is_empty()).then(|| changed.join(" · "))
    }
}

impl Fcitx5TsfService_Impl {
    /// Runs one entry of the input method's menu.
    pub(super) fn activate_status_action(&self, id: u32, label: &str, is_task: bool) {
        let Some(context_id) = self.focused_context_id() else {
            return;
        };
        let answered = self.update_input_mode(context_id, ModeUpdate::Activate(id));
        if is_task && answered {
            let window = {
                let mut runtime = self.runtime.borrow_mut();
                runtime.running_task = Some(RunningTask {
                    context_id,
                    label: label.to_owned(),
                    polls: 0,
                });
                runtime.candidate_dispatch_window
            };
            self.show_task_text(context_id, label, StatusTask::Running);
            if !window.is_null() {
                // SAFETY: the message-only window belongs to this thread;
                // destroying it on Deactivate also ends the timer.
                unsafe {
                    wam::SetTimer(
                        Some(HWND(window)),
                        STATUS_TASK_TIMER,
                        POLL_MILLISECONDS,
                        None,
                    )
                };
            }
        }
    }

    /// One look at the running entry.
    pub(super) fn poll_status_task(&self) {
        let running = {
            let mut runtime = self.runtime.borrow_mut();
            runtime.running_task.take()
        };
        let Some(mut running) = running else {
            self.stop_status_task_timer();
            return;
        };
        let answered = self.update_input_mode(running.context_id, ModeUpdate::Query);
        let task = self
            .runtime
            .borrow()
            .input_mode_item
            .as_ref()
            .and_then(|item| item.status_field(|status: &InputModeStatus| status.task));
        running.polls += 1;
        match task {
            Some(task) if answered && task != StatusTask::Running => {
                self.stop_status_task_timer();
                self.show_task_text(running.context_id, &running.label, task);
            }
            _ if running.polls < MAX_POLLS => {
                self.show_task_text(running.context_id, &running.label, StatusTask::Running);
                self.runtime.borrow_mut().running_task = Some(running);
            }
            _ => self.stop_status_task_timer(),
        }
    }

    fn stop_status_task_timer(&self) {
        let window = self.runtime.borrow().candidate_dispatch_window;
        if !window.is_null() {
            // SAFETY: the window belongs to this thread; a timer that is
            // already gone only makes the call fail.
            let _ = unsafe { wam::KillTimer(Some(HWND(window)), STATUS_TASK_TIMER) };
        }
    }

    fn show_task_text(&self, context_id: u64, label: &str, task: StatusTask) {
        let caret = self
            .runtime
            .borrow()
            .engine_client
            .as_ref()
            .and_then(|client| client.caret_for(context_id))
            .or_else(mode_hint::gui_thread_caret)
            .or_else(pointer_caret);
        self.show_mode_hint(&task_text(user_ui_language(), label, task), None, caret);
    }
}

#[cfg(test)]
mod tests {
    use fcitx5_protocol_core::StatusArea;

    use super::*;

    #[test]
    fn a_switch_that_turned_over_is_named() {
        let with = |payload: &str| {
            let head = "im\trime\tRime\t中州韻\t白\nmode\t白霜拼音\t0\n";
            InputModeStatus::from_status_area(StatusArea::parse(&format!("{head}{payload}")))
        };
        let before = with("state\t简体\t1\nstate\t半角\t1\nstate\t拆分关\t0\n");
        let after = with("state\t繁体\t1\nstate\t半角\t1\nstate\t拆分关\t0\n");
        assert_eq!(after.tooltip(), "Fcitx5 · 中州韻 · 白霜拼音 · 繁体 · 半角");
        assert_eq!(after.change_text(&before).as_deref(), Some("繁体"));
        assert_eq!(after.change_text(&after), None);
        let busy = with("task\trunning\n");
        assert_eq!(busy.change_text(&before), None);
        assert_eq!(after.change_text(&busy), None);
        let mut latin = after.clone();
        latin.latin = true;
        assert_eq!(latin.change_text(&after).as_deref(), Some("英"));
        assert_eq!(latin.tooltip(), "Fcitx5 · 中州韻 · 白霜拼音");
    }

    #[test]
    fn a_task_names_its_entry_and_how_it_ended() {
        let text = |language, task| task_text(language, "重新部署", task);
        assert_eq!(text(0x0804, StatusTask::Running), "重新部署…");
        assert_eq!(text(0x0804, StatusTask::None), "重新部署完成");
        assert_eq!(text(0x0804, StatusTask::Failed), "重新部署失败");
        assert_eq!(text(0x0404, StatusTask::Failed), "重新部署失敗");
        assert_eq!(
            task_text(0x0409, "Deploy", StatusTask::None),
            "Deploy: done"
        );
    }
}
