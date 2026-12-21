//! Keeps the window quick: a command without `async` runs on the window's
//! own thread, so while it reads a file, waits on a pipe or asks Windows for
//! a process list, the window can't draw or take a click. Every command is
//! therefore `async` or `#[tauri::command(async)]`, except the few below,
//! which only hand a small change on and must keep the order they were sent
//! in (typed keys, a text box saving as you type).

/// Commands allowed to run on the window's thread, and why.
#[cfg(test)]
const ON_WINDOW_THREAD: &[&str] = &[
    // Keys reach the shell in the order they were typed; the call only
    // queues them for the session's writer thread.
    "console_write",
    "console_resize",
    // Saved as the person types or clicks; a later save must not overtake
    // an earlier one.
    "answer_approval",
    "preview_notes_save",
    "save_interface_settings",
    "save_keybindings",
    "save_project_file",
    "save_site_settings",
    "save_site_workers",
    "set_site_upload_ignore",
    "set_upload_ignore",
    "update_task",
    "webhook_set_forward",
];

#[cfg(test)]
mod tests {
    use super::ON_WINDOW_THREAD;

    /// Names of commands declared as plain `fn` under a bare `#[tauri::command]`.
    fn plain_commands(source: &str) -> Vec<String> {
        let mut found = Vec::new();
        let mut lines = source.lines().peekable();
        while let Some(line) = lines.next() {
            if line.trim() != "#[tauri::command]" {
                continue;
            }
            // Skip other attributes between the command mark and the fn.
            while let Some(next) = lines.peek() {
                let next = next.trim();
                if next.starts_with("#[") {
                    lines.next();
                    continue;
                }
                if !next.contains("async fn") {
                    if let Some(rest) = next.split("fn ").nth(1) {
                        let name: String = rest
                            .chars()
                            .take_while(|c| c.is_alphanumeric() || *c == '_')
                            .collect();
                        found.push(name);
                    }
                }
                break;
            }
        }
        found
    }

    fn sources(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    #[test]
    fn commands_stay_off_the_window_thread() {
        let mut files = Vec::new();
        sources(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut files,
        );
        let mut wrong = Vec::new();
        for file in files {
            let source = std::fs::read_to_string(&file).unwrap();
            for name in plain_commands(&source) {
                if !ON_WINDOW_THREAD.contains(&name.as_str()) {
                    wrong.push(format!("{} in {}", name, file.display()));
                }
            }
        }
        assert!(
            wrong.is_empty(),
            "these commands run on the window's thread; make them `async` or \
             `#[tauri::command(async)]`:\n{}",
            wrong.join("\n")
        );
    }

    #[test]
    fn finds_plain_commands() {
        let source = "#[tauri::command]\npub fn slow() {}\n\
                      #[tauri::command(async)]\nfn fine() {}\n\
                      #[tauri::command]\nasync fn also_fine() {}\n\
                      #[tauri::command]\n#[allow(dead_code)]\nfn hidden() {}\n";
        assert_eq!(plain_commands(source), ["slow", "hidden"]);
    }
}
