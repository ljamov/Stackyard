//! Approval cards: a risky action from an AI tool or a script waits here
//! until the user allows or refuses it in the window (see
//! `stackyard_core::mcp::approval`). "Allow for 10 minutes" lets the same
//! tool go ahead without asking until the time is up.

use std::collections::HashMap;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::Serialize;
use stackyard_core::control::Response;
use tauri::{AppHandle, Emitter};

use crate::CmdResult;

/// How long a card waits before the action is refused.
const WAIT: Duration = Duration::from_secs(150);

#[derive(Debug, Clone, Serialize)]
pub struct Approval {
    pub id: String,
    pub tool: String,
    pub title: String,
    pub summary: String,
    pub client: String,
}

#[derive(Default)]
struct State {
    waiting: HashMap<String, (Approval, Sender<Option<u32>>)>,
    /// Tools allowed for a while, until when.
    granted: HashMap<String, Instant>,
    next: u64,
}

fn state() -> &'static Mutex<State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(Default::default)
}

/// Called by the control server's thread for an `Approve` request; blocks
/// until the user answers or the wait runs out.
pub fn ask(
    app: &AppHandle,
    tool: String,
    title: String,
    summary: String,
    client: String,
) -> Response {
    let (approval, answer) = {
        let mut s = state().lock().unwrap_or_else(|e| e.into_inner());
        if s.granted
            .get(&tool)
            .is_some_and(|until| Instant::now() < *until)
        {
            return Response::Done;
        }
        s.next += 1;
        let approval = Approval {
            id: format!("a{}", s.next),
            tool,
            title,
            summary,
            client,
        };
        let (send, answer) = channel();
        s.waiting
            .insert(approval.id.clone(), (approval.clone(), send));
        (approval, answer)
    };
    let _ = app.emit("approval-asked", &approval);
    crate::show_main_window(app);
    let decision = answer.recv_timeout(WAIT);
    let mut s = state().lock().unwrap_or_else(|e| e.into_inner());
    s.waiting.remove(&approval.id);
    drop(s);
    let _ = app.emit("approval-closed", &approval.id);
    match decision {
        Ok(Some(minutes)) => {
            if minutes > 0 {
                let until = Instant::now() + Duration::from_secs(u64::from(minutes.min(60)) * 60);
                state()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .granted
                    .insert(approval.tool, until);
            }
            Response::Done
        }
        Ok(None) => Response::Failed {
            message: "the user said no".into(),
        },
        Err(_) => Response::Failed {
            message: "nobody answered in Stackyard within a few minutes".into(),
        },
    }
}

/// Cards waiting for an answer, for a window that opened after they came.
#[tauri::command(async)]
pub fn waiting_approvals() -> Vec<Approval> {
    state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .waiting
        .values()
        .map(|(a, _)| a.clone())
        .collect()
}

/// The user's answer: `allow` with `minutes` > 0 also allows the same tool
/// for that long.
#[tauri::command]
pub fn answer_approval(id: String, allow: bool, minutes: Option<u32>) -> CmdResult<()> {
    let s = state().lock().unwrap_or_else(|e| e.into_inner());
    let (_, send) = s.waiting.get(&id).ok_or("that request already ended")?;
    let _ = send.send(allow.then_some(minutes.unwrap_or(0)));
    Ok(())
}
