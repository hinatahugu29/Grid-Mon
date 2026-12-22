//! MCP セッション状態管理（文書・パスの一体型 Undo/Redo とワークスペースルート検証）。

use std::path::{Component, Path, PathBuf};

use gridmark_core::document::{ApproxSize, Document, History};

const MAX_UNDO: usize = 50;

/// Undo / Redo で文書と保存先パスを一体で復元するためのスナップショット。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SessionState {
    pub doc: Document,
    pub path: Option<PathBuf>,
}

impl ApproxSize for SessionState {
    fn approx_size(&self) -> usize {
        self.doc.approx_size()
            + self
                .path
                .as_ref()
                .map_or(0, |p| p.as_os_str().len())
    }
}

pub(crate) struct Session {
    pub doc: Document,
    pub path: Option<PathBuf>,
    pub history: History<SessionState>,
    pub workspace_root: Option<PathBuf>,
}

impl Session {
    pub fn new(workspace_root: Option<PathBuf>) -> Self {
        let canonical_root = workspace_root.map(|r| std::fs::canonicalize(&r).unwrap_or(r));
        Self {
            doc: Document::default(),
            path: None,
            history: History::new(MAX_UNDO),
            workspace_root: canonical_root,
        }
    }

    pub fn snapshot(&self) -> SessionState {
        SessionState {
            doc: self.doc.clone(),
            path: self.path.clone(),
        }
    }

    pub fn push_undo(&mut self) {
        self.history.push(self.snapshot());
    }

    pub fn push_undo_if_changed(&mut self, before: SessionState) {
        if self.doc != before.doc || self.path != before.path {
            self.history.push(before);
        }
    }

    pub fn restore(&mut self, state: SessionState) {
        self.doc = state.doc;
        self.path = state.path;
    }

    /// `workspace_root` が設定されている場合、パスがその配下に収まることを検証して解決する。
    pub fn resolve_path(&self, raw: &str, must_exist: bool) -> Result<PathBuf, String> {
        let p = PathBuf::from(raw);
        let Some(root) = &self.workspace_root else {
            return Ok(p);
        };
        let abs = if p.is_absolute() {
            p
        } else {
            root.join(p)
        };
        let normalized = normalize_lexical(&abs);
        if must_exist {
            let canon = std::fs::canonicalize(&normalized)
                .map_err(|e| format!("{} を解決できません: {e}", abs.display()))?;
            if !canon.starts_with(root) {
                return Err(format!(
                    "許可されたディレクトリ外のパスにはアクセスできません: {}",
                    abs.display()
                ));
            }
            return Ok(canon);
        }
        // 新規作成パスは存在する最も深い祖先を canonicalize してシンボリックリンク脱出を防ぐ
        let mut probe = normalized.as_path();
        let mut tail = Vec::new();
        while !probe.exists() {
            let Some(name) = probe.file_name() else {
                break;
            };
            tail.push(name.to_os_string());
            let Some(parent) = probe.parent() else {
                break;
            };
            probe = parent;
        }
        let mut resolved = if probe.exists() {
            std::fs::canonicalize(probe).unwrap_or_else(|_| probe.to_path_buf())
        } else {
            normalized
        };
        for seg in tail.into_iter().rev() {
            resolved.push(seg);
        }
        if !resolved.starts_with(root) {
            return Err(format!(
                "許可されたディレクトリ外のパスへは書き込めません: {}",
                abs.display()
            ));
        }
        Ok(resolved)
    }
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}
