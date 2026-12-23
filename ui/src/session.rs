use super::*;
use serde_json::{Value, json};
use std::os::windows::ffi::{OsStrExt, OsStringExt};

fn file() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("IraFiles/session.json"))
}
pub fn cache_path() -> std::io::Result<PathBuf> {
    let path = file().ok_or_else(|| std::io::Error::other("Missing local profile"))?;
    std::fs::create_dir_all(path.parent().unwrap())?;
    Ok(path.with_file_name("search.idx"))
}
pub(super) fn encode(path: &std::path::Path) -> Vec<u16> {
    path.as_os_str().encode_wide().collect()
}
pub(super) fn paths(value: &Value) -> Vec<PathBuf> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            let units: Vec<u16> = serde_json::from_value(v.clone()).ok()?;
            let path = PathBuf::from(std::ffi::OsString::from_wide(&units));
            (path.is_absolute() && !units.contains(&0)).then_some(path)
        })
        .collect()
}
fn history(batches: &[files::Batch]) -> Value {
    let start = batches.len().saturating_sub(50);
    Value::Array(
        batches[start..]
            .iter()
            .map(|batch| {
                Value::Array(
                    batch
                        .iter()
                        .map(|change| {
                            json!([
                                encode(&change.from),
                                encode(&change.to),
                                change.identity.to_bytes()
                            ])
                        })
                        .collect(),
                )
            })
            .collect(),
    )
}

fn restore_history(value: &Value) -> Option<Vec<files::Batch>> {
    let batches = value.as_array()?;
    if batches.len() > 50 {
        return None;
    }
    batches
        .iter()
        .map(|batch| {
            batch
                .as_array()?
                .iter()
                .map(|item| {
                    let tuple = item.as_array()?;
                    if tuple.len() != 3 {
                        return None;
                    }
                    let [from, to]: [PathBuf; 2] =
                        paths(&Value::Array(tuple[..2].to_vec())).try_into().ok()?;
                    if [&from, &to].iter().any(|p| {
                        p.components()
                            .any(|c| matches!(c, std::path::Component::ParentDir))
                    }) {
                        return None;
                    }
                    let id = serde_json::from_value(tuple[2].clone()).ok()?;
                    Some(files::Change {
                        from,
                        to,
                        identity: irafiles::operations::Identity::from_bytes(id),
                    })
                })
                .collect()
        })
        .collect()
}

pub fn favorite(path: PathBuf) -> Place {
    Place {
        title: browser::label(&path),
        glyph: "\u{e734}",
        path,
        free: None,
        total: None,
    }
}

impl Explorer {
    pub fn restore(&mut self) {
        let Some(data) = file()
            .and_then(|f| std::fs::read(f).ok())
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        else {
            return;
        };
        self.favorites = paths(&data["favorites"])
            .into_iter()
            .map(favorite)
            .collect();
        self.undo = restore_history(&data["undo"]).unwrap_or_default();
        self.redo = restore_history(&data["redo"]).unwrap_or_default();
        self.show_command_bar = data["show_command_bar"].as_bool().unwrap_or(false);
        self.confirm_trash = data["confirm_trash"].as_bool().unwrap_or(false);
        self.sidebar.visible = data["sidebar_visible"].as_bool().unwrap_or(true);
        if let Some(w) = data["sidebar_width"].as_f64() {
            self.sidebar.width = (w as f32).clamp(sidebar::MIN_WIDTH, sidebar::MAX_WIDTH);
        }
        if let Some(arr) = data["sidebar_collapsed"].as_array() {
            for (i, v) in arr.iter().take(4).enumerate() {
                if let Some(b) = v.as_bool() {
                    self.sidebar.collapsed[i] = b;
                }
            }
        }
        self.theme = match data["theme"].as_str() {
            Some("dark") => Theme::Dark,
            Some("light") => Theme::Light,
            Some("black") => Theme::Black,
            _ => Theme::default(),
        };
        if std::env::args_os().nth(1).is_some() {
            return;
        }
        let roots = paths(&data["tabs"]);
        if !roots.is_empty() {
            self.active = (data["active"].as_u64().unwrap_or(0) as usize).min(roots.len() - 1);
            self.side = data["side"]
                .as_u64()
                .map(|v| v as usize)
                .filter(|&i| i < roots.len() && i != self.active);
            self.tabs = roots
                .into_iter()
                .map(|p| Tab::new(p, &self.engine))
                .collect();
        }
    }
    pub fn close_ready(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.jobs.is_empty() || !self.transfers.is_empty() {
            self.message = Some("Wait for file operations to finish before closing".into());
            cx.notify();
            return false;
        }
        if let Err(e) = self.save_session() {
            eprintln!("Session save failed: {e}");
        }
        true
    }

    fn save_session(&self) -> std::io::Result<()> {
        let Some(path) = file() else { return Ok(()) };
        let theme = match self.theme {
            Theme::Black => "black",
            Theme::Dark => "dark",
            Theme::Light => "light",
        };
        let data = json!({
            "undo": history(&self.undo),
            "redo": history(&self.redo),
            "tabs": self.tabs.iter().map(|t| encode(&t.root)).collect::<Vec<_>>(),
            "active": self.active,
            "side": self.side,
            "favorites": self.favorites.iter().map(|p| encode(&p.path)).collect::<Vec<_>>(),
            "show_command_bar": self.show_command_bar,
            "confirm_trash": self.confirm_trash,
            "sidebar_visible": self.sidebar.visible,
            "sidebar_width": self.sidebar.width,
            "sidebar_collapsed": self.sidebar.collapsed,
            "theme": theme
        });
        let parent = path.parent().unwrap();
        std::fs::create_dir_all(parent)?;
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer(&mut temp, &data)?;
        temp.persist(path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{files, history, json, restore_history};
    #[test]
    fn history_rejects_bad_paths_and_replaced_files() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("old");
        std::fs::write(&source, b"data")?;
        let (undo, error) = files::apply(files::plan(std::slice::from_ref(&source), "new")?);
        assert!(error.is_none());
        let mut value = history(&[undo]);
        let batch = restore_history(&value).unwrap().pop().unwrap();
        value[0][0][0] = json!([65]);
        assert!(restore_history(&value).is_none());
        let new = dir.path().join("new");
        std::fs::rename(&new, dir.path().join("moved"))?;
        std::fs::write(&new, b"replacement")?;
        assert!(files::apply(batch).1.is_some());
        assert!(!source.exists());
        Ok(())
    }
}
