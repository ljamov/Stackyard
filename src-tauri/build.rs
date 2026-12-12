//! Builds the app, and the list of its actions that AI tools and the
//! `stackyard app` command may run: every `#[tauri::command]` in the app
//! and in the Pro slot, with its arguments, a description and how risky it
//! is (see src/agent.rs and agent-actions.toml).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use quote::ToTokens;
use serde_json::{json, Value};

fn main() {
    actions();
    tauri_build::build()
}

/// One argument of a command.
struct Param {
    name: String,
    ty: String,
}

struct Command {
    name: String,
    /// The file it is in, to tell apart same-named argument types.
    place: String,
    /// What the file's `use` lines name: `Kind` → `stackyard_core::wordpress::Kind`.
    imports: BTreeMap<String, String>,
    doc: String,
    area: String,
    params: Vec<Param>,
    /// `#[tauri::command(rename_all = "snake_case")]`: arguments keep
    /// their own names instead of camelCase.
    snake: bool,
}

/// A struct or enum that arguments can be, with what goes in it.
struct Shape {
    place: String,
    doc: String,
    /// Fields of a struct, or variants of an enum, as `name: type`.
    parts: Vec<String>,
}

fn actions() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest.parent().unwrap().to_path_buf();
    let app = manifest.join("src");
    let pro = root.join("crates/stackyard-pro");
    let core = root.join("crates/stackyard-core/src");
    for dir in [&app, &pro, &core] {
        println!("cargo:rerun-if-changed={}", dir.display());
    }
    println!(
        "cargo:rerun-if-changed={}",
        manifest.join("agent-actions.toml").display()
    );

    let mut commands = Vec::new();
    let mut shapes = BTreeMap::new();
    for (dir, with_commands) in [(&app, true), (&pro.join("src"), true), (&core, false)] {
        for file in rust_files(dir) {
            let Ok(text) = std::fs::read_to_string(&file) else {
                continue;
            };
            let Ok(parsed) = syn::parse_file(&text) else {
                continue;
            };
            let area = area_of(&file, dir);
            let place = file.display().to_string().replace('\\', "/");
            let mut imports = BTreeMap::new();
            for item in &parsed.items {
                if let syn::Item::Use(u) = item {
                    flatten_use(&u.tree, String::new(), &mut imports);
                }
            }
            let first = commands.len();
            walk(
                &parsed.items,
                &area,
                &place,
                with_commands,
                &mut commands,
                &mut shapes,
            );
            for c in &mut commands[first..] {
                c.imports = imports.clone();
            }
        }
    }

    // What the app says about its commands, then what Pro says about its own.
    let mut notes = toml::Table::new();
    for file in [
        manifest.join("agent-actions.toml"),
        pro.join("agent-actions.toml"),
    ] {
        if let Ok(text) = std::fs::read_to_string(&file) {
            match text.parse::<toml::Table>() {
                Ok(table) => notes.extend(table),
                Err(e) => panic!("{}: {e}", file.display()),
            }
        }
    }

    commands.sort_by(|a, b| a.name.cmp(&b.name));
    commands.dedup_by(|a, b| a.name == b.name);
    let list: Vec<Value> = commands
        .iter()
        .filter_map(|c| {
            let note = notes.get(&c.name).and_then(|n| n.as_table());
            let text = |key: &str| note.and_then(|n| n.get(key)).and_then(|v| v.as_str());
            let kind = text("kind").unwrap_or_else(|| default_kind(&c.name));
            if kind == "blocked" {
                return None;
            }
            assert!(
                ["read", "private", "change", "risky", "live"].contains(&kind),
                "agent-actions.toml: {} has kind {kind}",
                c.name
            );
            let about = text("about")
                .map(str::to_string)
                .unwrap_or_else(|| c.doc.clone());
            let params: Vec<Value> = c
                .params
                .iter()
                .map(|p| {
                    let mut param = json!({
                        "name": p.name,
                        "type": tidy(&p.ty),
                        "optional": p.ty.starts_with("Option <"),
                    });
                    if let Some(shape) = shape_of(&p.ty, c, &shapes) {
                        param["shape"] = shape;
                    }
                    param
                })
                .collect();
            let mut action = json!({
                "name": c.name,
                "area": c.area,
                "kind": kind,
                "about": about,
                "snake": c.snake,
                "params": params,
            });
            if let (Some(when), Some(then)) = (text("when"), text("then")) {
                action["when"] = json!(when);
                action["then"] = json!(then);
            }
            Some(action)
        })
        .collect();
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("agent_actions.json");
    std::fs::write(out, serde_json::to_string(&list).unwrap()).unwrap();
}

fn flatten_use(tree: &syn::UseTree, prefix: String, out: &mut BTreeMap<String, String>) {
    let join = |name: &str| {
        if prefix.is_empty() {
            name.to_string()
        } else {
            format!("{prefix}::{name}")
        }
    };
    match tree {
        syn::UseTree::Path(p) => flatten_use(&p.tree, join(&p.ident.to_string()), out),
        syn::UseTree::Name(n) => {
            out.insert(n.ident.to_string(), join(&n.ident.to_string()));
        }
        syn::UseTree::Rename(r) => {
            out.insert(r.rename.to_string(), join(&r.ident.to_string()));
        }
        syn::UseTree::Group(g) => {
            for t in &g.items {
                flatten_use(t, prefix.clone(), out);
            }
        }
        syn::UseTree::Glob(_) => {}
    }
}

fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return files;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            files.extend(rust_files(&path));
        } else if path.extension().is_some_and(|e| e == "rs") {
            files.push(path);
        }
    }
    files
}

/// `wordpress` for src/wordpress.rs or src/wordpress/live.rs.
fn area_of(file: &Path, dir: &Path) -> String {
    let rel = file.strip_prefix(dir).unwrap_or(file);
    let first = rel
        .components()
        .next()
        .map(|c| c.as_os_str().to_string_lossy().into_owned());
    let name = first
        .unwrap_or_default()
        .trim_end_matches(".rs")
        .to_string();
    match name.as_str() {
        "lib" | "main" | "mod" => "general".into(),
        "app" => rel
            .components()
            .nth(1)
            .map(|c| {
                c.as_os_str()
                    .to_string_lossy()
                    .trim_end_matches(".rs")
                    .to_string()
            })
            .filter(|n| n != "mod")
            .unwrap_or_else(|| "pro".into()),
        _ => name,
    }
}

fn walk(
    items: &[syn::Item],
    area: &str,
    place: &str,
    with_commands: bool,
    commands: &mut Vec<Command>,
    shapes: &mut BTreeMap<String, Vec<Shape>>,
) {
    for item in items {
        match item {
            syn::Item::Fn(f) if with_commands => {
                if let Some(snake) = command_attr(&f.attrs) {
                    commands.push(command(f, area, place, snake));
                }
            }
            syn::Item::Mod(m) => {
                if let Some((_, inner)) = &m.content {
                    walk(inner, area, place, with_commands, commands, shapes);
                }
            }
            syn::Item::Struct(s) if derives_deserialize(&s.attrs) => {
                let rename = serde_rename(&s.attrs);
                let parts = s
                    .fields
                    .iter()
                    .filter_map(|f| {
                        let name = f.ident.as_ref()?.to_string();
                        let name = serde_rename(&f.attrs)
                            .filter(|r| !r.contains("_case") && !r.contains("case"))
                            .unwrap_or_else(|| renamed(&name, rename.as_deref()));
                        let ty = f.ty.to_token_stream().to_string();
                        let optional = ty.starts_with("Option <") || has_serde_default(&f.attrs);
                        Some(format!(
                            "{name}{}: {}",
                            if optional { "?" } else { "" },
                            tidy(&ty)
                        ))
                    })
                    .collect();
                shapes.entry(s.ident.to_string()).or_default().push(Shape {
                    place: place.to_string(),
                    doc: doc_of(&s.attrs),
                    parts,
                });
            }
            syn::Item::Enum(e) if derives_deserialize(&e.attrs) => {
                let rename = serde_rename(&e.attrs);
                let parts = e
                    .variants
                    .iter()
                    .map(|v| {
                        let name = serde_rename(&v.attrs).unwrap_or_else(|| {
                            variant_name(&v.ident.to_string(), rename.as_deref())
                        });
                        match &v.fields {
                            syn::Fields::Unit => format!("\"{name}\""),
                            fields => {
                                format!("{name} {}", tidy(&fields.to_token_stream().to_string()))
                            }
                        }
                    })
                    .collect();
                // How a variant with fields is written in JSON.
                let serde = serde_attrs(&e.attrs);
                let quoted = |key: &str| {
                    let at = serde.find(&format!("{key} = \""))? + key.len() + 4;
                    let rest = &serde[at..];
                    Some(rest[..rest.find('"')?].to_string())
                };
                let form = match (quoted("tag"), quoted("content")) {
                    (Some(tag), Some(content)) => {
                        format!("Write it as {{\"{tag}\": variant, \"{content}\": fields}}.")
                    }
                    (Some(tag), None) => format!("Write it as {{\"{tag}\": variant, ...fields}}."),
                    _ if serde.contains("untagged") => "Write just the fields.".into(),
                    _ => "Write a variant with fields as {variant: {fields}}.".into(),
                };
                let mut doc = doc_of(&e.attrs);
                if e.variants
                    .iter()
                    .any(|v| !matches!(v.fields, syn::Fields::Unit))
                {
                    doc = format!("{doc} {form}").trim().to_string();
                }
                shapes.entry(e.ident.to_string()).or_default().push(Shape {
                    place: place.to_string(),
                    doc,
                    parts,
                });
            }
            _ => {}
        }
    }
}

/// `Some(snake)` for `#[tauri::command]` or `#[tauri::command(rename_all = "snake_case")]`.
fn command_attr(attrs: &[syn::Attribute]) -> Option<bool> {
    let attr = attrs.iter().find(|a| {
        let path = a.path();
        path.segments.last().is_some_and(|s| s.ident == "command")
            && (path.segments.len() == 1 || path.segments[0].ident == "tauri")
    })?;
    Some(attr.to_token_stream().to_string().contains("snake_case"))
}

fn command(f: &syn::ItemFn, area: &str, place: &str, snake: bool) -> Command {
    let params = f
        .sig
        .inputs
        .iter()
        .filter_map(|arg| {
            let syn::FnArg::Typed(arg) = arg else {
                return None;
            };
            let syn::Pat::Ident(name) = &*arg.pat else {
                return None;
            };
            let ty = arg.ty.to_token_stream().to_string();
            let injected = [
                "State <",
                "AppHandle",
                "Window",
                "Webview",
                "ipc ::",
                "Channel <",
            ];
            (!injected.iter().any(|t| ty.contains(t))).then(|| Param {
                name: name.ident.to_string().trim_start_matches('_').to_string(),
                ty,
            })
        })
        .collect();
    Command {
        name: f.sig.ident.to_string(),
        place: place.to_string(),
        imports: BTreeMap::new(),
        doc: doc_of(&f.attrs),
        area: area.to_string(),
        params,
        snake,
    }
}

fn doc_of(attrs: &[syn::Attribute]) -> String {
    let lines: Vec<String> = attrs
        .iter()
        .filter(|a| a.path().is_ident("doc"))
        .filter_map(|a| match &a.meta {
            syn::Meta::NameValue(nv) => match &nv.value {
                syn::Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Str(s),
                    ..
                }) => Some(s.value()),
                _ => None,
            },
            _ => None,
        })
        .map(|l| l.trim().to_string())
        .collect();
    lines.join(" ").trim().to_string()
}

fn derives_deserialize(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("derive") && a.to_token_stream().to_string().contains("Deserialize")
    })
}

fn serde_attrs(attrs: &[syn::Attribute]) -> String {
    attrs
        .iter()
        .filter(|a| a.path().is_ident("serde"))
        .map(|a| a.to_token_stream().to_string())
        .collect::<Vec<_>>()
        .join(" ")
}

/// `rename_all = "..."` or `rename = "..."`.
fn serde_rename(attrs: &[syn::Attribute]) -> Option<String> {
    let text = serde_attrs(attrs);
    let at = text
        .find("rename_all = \"")
        .map(|i| i + 14)
        .or_else(|| text.find("rename = \"").map(|i| i + 10))?;
    let rest = &text[at..];
    Some(rest[..rest.find('"')?].to_string())
}

fn has_serde_default(attrs: &[syn::Attribute]) -> bool {
    serde_attrs(attrs).contains("default")
}

fn renamed(field: &str, rule: Option<&str>) -> String {
    match rule {
        Some("camelCase") => camel(field),
        Some("kebab-case") => field.replace('_', "-"),
        _ => field.to_string(),
    }
}

fn variant_name(variant: &str, rule: Option<&str>) -> String {
    let words = split_words(variant);
    match rule {
        Some("lowercase") => variant.to_lowercase(),
        Some("snake_case") => words.join("_"),
        Some("kebab-case") => words.join("-"),
        Some("camelCase") => camel(&words.join("_")),
        _ => variant.to_string(),
    }
}

fn split_words(name: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    for c in name.chars() {
        if c.is_uppercase() || words.is_empty() {
            words.push(String::new());
        }
        words.last_mut().unwrap().extend(c.to_lowercase());
    }
    words
}

fn camel(name: &str) -> String {
    let mut out = String::new();
    let mut up = false;
    for c in name.chars() {
        if c == '_' {
            up = true;
        } else if up {
            out.extend(c.to_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// `Option<Vec<String>>` from the spaced-out `Option < Vec < String > >`.
fn tidy(ty: &str) -> String {
    let mut out = ty.replace(" < ", "<").replace(" >", ">").replace("< ", "<");
    for (from, to) in [
        (" , ", ", "),
        (" :: ", "::"),
        (" : ", ": "),
        ("& ", "&"),
        ("{ ", "{"),
        (" }", "}"),
    ] {
        out = out.replace(from, to);
    }
    out.replace("crate::", "")
}

/// The type's own name and the module it is named with, if any:
/// `("Choice", Some("merge"))` for `Option<merge::Choice>`.
fn type_name(ty: &str) -> Option<(&str, Option<&str>)> {
    let words: Vec<&str> = ty
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|w| !w.is_empty())
        .collect();
    let at = words
        .iter()
        .rposition(|w| !["Option", "Vec", "String", "HashMap", "BTreeMap", "Box"].contains(w))?;
    let module = at
        .checked_sub(1)
        .map(|i| words[i])
        .filter(|w| w.starts_with(|c: char| c.is_lowercase()) && ty.contains("::"));
    Some((words[at], module))
}

/// The type of that name meant here: from the module it is named with, else
/// the one nearest to `place` (same crate, same folder).
fn pick<'a>(
    shapes: &'a BTreeMap<String, Vec<Shape>>,
    name: &str,
    module: Option<&str>,
    place: &str,
) -> Option<&'a Shape> {
    let all = shapes.get(name)?;
    if let Some(module) = module {
        let own = |s: &&Shape| {
            s.place.ends_with(&format!("/{module}.rs"))
                || s.place.ends_with(&format!("/{module}/mod.rs"))
        };
        let inside = |s: &&Shape| s.place.contains(&format!("/{module}/"));
        if let Some(found) = all.iter().find(own).or_else(|| all.iter().find(inside)) {
            return Some(found);
        }
    }
    let shared = |s: &Shape| {
        s.place
            .chars()
            .zip(place.chars())
            .take_while(|(a, b)| a == b)
            .count()
    };
    all.iter().max_by_key(|s| shared(s))
}

/// The fields of a struct (or the choices of an enum) an argument is.
fn shape_of(ty: &str, command: &Command, shapes: &BTreeMap<String, Vec<Shape>>) -> Option<Value> {
    let (name, module) = type_name(ty)?;
    // `use stackyard_core::wordpress::Kind` says which Kind.
    let imported = command
        .imports
        .get(name)
        .and_then(|path| path.rsplit("::").nth(1))
        .filter(|m| !["crate", "super", "self"].contains(m));
    let shape = pick(shapes, name, module.or(imported), &command.place)?;
    let nested: Vec<Value> = shape
        .parts
        .iter()
        .filter_map(|part| {
            let ty = part.split_once(": ")?.1;
            let (inner, module) = type_name(ty)?;
            if inner == name {
                return None;
            }
            let s = pick(shapes, inner, module, &shape.place)?;
            Some(json!({ "name": inner, "parts": s.parts, "about": s.doc }))
        })
        .collect();
    Some(json!({
        "name": name,
        "about": shape.doc,
        "parts": shape.parts,
        "uses": nested,
    }))
}

/// How risky a command is, by its name, unless agent-actions.toml says.
/// read: changes nothing. private: reads the user's data (database rows,
/// files on servers). change: changes something that is easy to change
/// back. risky: deletes, overwrites or restores; asks first. live: touches
/// a live server or the internet; always asks. blocked: never for agents.
fn default_kind(name: &str) -> &'static str {
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
    if has(&[
        "push",
        "fix_live",
        "undo_live",
        "live_backup",
        "live_posts_move",
        "remote_run",
        "remote_undo",
    ]) {
        return "live";
    }
    if has(&[
        "remove",
        "drop",
        "delete",
        "uninstall",
        "clear",
        "reset",
        "restore",
        "import",
        "merge",
        "undo",
        "repair",
        "replace",
        "change_prefix",
        "set_password",
        "add_admin",
        "login_as",
        "cleanup_run",
        "forget",
        "trash",
        "pull",
        "move",
        "bring",
        "roll_back",
        "install_update",
    ]) {
        return "risky";
    }
    let reads = [
        "list_", "get_", "read_", "inspect_", "check_", "find_", "preview_", "measure_",
    ];
    let read_ends = [
        "_status",
        "_log",
        "_logs",
        "_list",
        "_history",
        "_states",
        "_usage",
        "_info",
        "_backups",
        "_overview",
        "_report",
        "_paths",
        "_size",
        "_sizes",
        "_files",
        "_connections",
        "_layout",
        "_settings",
        "_servers",
        "_server",
        "_tables",
        "_editors",
        "_shells",
        "_busy",
        "_check",
        "_changes",
        "_catching",
        "_workers",
        "_thumbnail",
        "_screenshot",
        "_extensions",
        "_snapshots",
        "_blueprints",
        "_starters",
        "_parked",
        "_modules",
        "_tools",
        "_apps",
    ];
    if (reads.iter().any(|p| name.starts_with(p)) || read_ends.iter().any(|e| name.ends_with(e)))
        && !has(&[
            "save", "set_", "add_", "install", "_run", "start", "stop", "open",
        ])
    {
        return "read";
    }
    "change"
}
