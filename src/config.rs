use crate::Result;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    env, fs,
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Bookmark {
    pub root: PathBuf,
    pub label: String,
    pub group: String,
    pub trusted: bool,
    pub trusted_identity: Option<RepositoryIdentity>,
    pub vcs: String,
    pub account: String,
}

// A bookmark survives a rename. Trust, however, must not silently follow a
// new checkout that later occupies the same path. Checking directory identity
// tolerates Git's routine atomic replacements of HEAD, config and index.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RepositoryIdentity {
    root: (u64, u64),
    control: (u64, u64),
    common: Option<(u64, u64)>,
    vcs: String,
}
impl RepositoryIdentity {
    pub fn read(root: &Path) -> Result<Self> {
        use std::os::unix::fs::MetadataExt;
        fn id(path: &Path) -> Result<(u64, u64)> {
            let m =
                path.metadata().map_err(|e| format!("无法读取仓库目录 {} · {e}", path.display()))?;
            if !m.is_dir() {
                return Err(format!("仓库目录无效 {}", path.display()));
            }
            Ok((m.dev(), m.ino()))
        }
        fn pointer(path: &Path) -> Result<String> {
            let md = path.metadata().map_err(|e| e.to_string())?;
            if !md.is_file() || md.len() > 65536 {
                return Err("无效的仓库引用文件".into());
            }
            fs::read_to_string(path).map_err(|e| e.to_string())
        }
        let git = root.join(".git");
        let hg = root.join(".hg");
        let (vcs, dir) = if git.is_dir() {
            ("Git", git)
        } else if git.is_file() {
            let line = pointer(&git)?;
            let dest = line
                .trim_end_matches(['\r', '\n'])
                .strip_prefix("gitdir: ")
                .ok_or("无法识别工作树的 Git 路径")?;
            ("Git", root.join(dest))
        } else if hg.is_dir() {
            ("Mercurial", hg)
        } else if root.join("objects").is_dir() && root.join("HEAD").is_file() {
            ("Git", root.to_owned())
        } else {
            return Err("仓库目录已移动或失效".into());
        };
        let link = dir.join(if vcs == "Git" { "commondir" } else { "sharedpath" });
        let common = if link.is_file() {
            Some(id(&dir.join(pointer(&link)?.trim_end_matches(['\r', '\n'])))?)
        } else {
            None
        };
        Ok(Self { root: id(root)?, control: id(&dir)?, common, vcs: vcs.to_owned() })
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Account {
    pub provider: String,
    pub server: String,
    pub user: String,
    pub scope: String,
    pub oauth_client: String,
    pub oauth_scope: String,
}
impl Account {
    pub fn id(&self) -> String {
        let suffix = if self.scope.is_empty() { String::new() } else { format!(" · {}", self.scope) };
        let kind = if self.oauth_client.is_empty() { "" } else { " · OAuth" };
        format!("{} · {} · {}{suffix}{kind}", self.provider, self.user, self.server)
    }
    pub fn git_user(&self) -> &str {
        match (self.provider.as_str(), self.oauth_client.is_empty()) {
            ("Bitbucket Cloud", true) => "x-bitbucket-api-token-auth",
            ("Bitbucket Cloud", false) => "x-token-auth",
            ("GitLab", false) => "oauth2",
            _ => &self.user,
        }
    }
    pub fn matches_url(&self, dest: &url::Url) -> bool {
        let Ok(service) = url::Url::parse(&self.server) else { return false };
        let path = service.path().trim_end_matches('/');
        service.scheme() == "https"
            && dest.origin() == service.origin()
            && dest
                .path()
                .strip_prefix(path)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    }
}

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomAction {
    pub name: String,
    pub program: String,
    pub args: Vec<String>,
    pub shortcut: String,
}

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedView {
    pub page: String,
    pub log_start: usize,
    pub draft: String,
    pub amend: bool,
    pub revision: Vec<String>,
    pub work: bool,
    pub branch: String,
    pub search: String,
    pub field: usize,
    pub file_history: Option<PathBuf>,
    pub paths: Vec<PathBuf>,
    pub staged: bool,
    pub collapsed: Vec<String>,
    pub sort: usize,
    pub file_filter: usize,
    pub scroll: BTreeMap<String, (f64, f64)>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IconPlacement {
    #[default]
    Both,
    MenuBar,
    Dock,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MenuBarScope {
    #[default]
    Open,
    Current,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub views: BTreeMap<PathBuf, SavedView>,
    pub bookmarks: Vec<Bookmark>,
    pub groups: Vec<String>,
    pub open: Vec<PathBuf>,
    pub current: Option<PathBuf>,
    pub recent: Vec<PathBuf>,
    pub theme: String,
    pub material: String,
    pub icon_placement: IconPlacement,
    pub menu_bar_scope: MenuBarScope,
    pub menu_bar_summary: bool,
    pub paths: BTreeMap<String, String>,
    pub network: crate::network::Network,
    pub ai: crate::ai::Settings,
    pub ai_services: BTreeMap<PathBuf, Vec<String>>,
    pub accounts: Vec<Account>,
    pub actions: Vec<CustomAction>,
    pub splits: BTreeMap<String, f64>,
    pub histories: Vec<String>,
    pub ignore_spaces: bool,
    pub visible_spaces: bool,
    pub wrap_diff: bool,
    pub side_by_side: bool,
    pub context: u16,
    pub sort_date: bool,
    pub remote_branches: bool,
    pub tree: bool,
    pub staging_mode: usize,
    pub show_tag_labels: bool,
    pub ignored_files: bool,
    #[serde(skip)]
    pub list_tracked: bool,
    pub force_fetch_tags: bool,
    pub fetch_tags: bool,
    pub tags_descending: bool,
    pub collapse_branches: bool,
    pub bookmark_sort: usize,
    pub sign: bool,
    pub auto_fetch_minutes: u32,
    pub font_size: f64,
    pub file_double_click: String,
    pub confirm_trust: bool,
    pub check_updates: bool,
    pub use_gh_updates: bool,
    pub skipped_version: String,
    pub gravatar: bool,
    pub open_after_clone: bool,
    pub terminal: String,
    pub editor: String,
    pub diff_tool: String,
    pub merge_tool: String,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            views: BTreeMap::new(),
            bookmarks: vec![],
            groups: vec![],
            open: vec![],
            current: None,
            recent: vec![],
            theme: "system".into(),
            material: "standard".into(),
            icon_placement: IconPlacement::Both,
            menu_bar_scope: MenuBarScope::Open,
            menu_bar_summary: false,
            paths: BTreeMap::new(),
            network: crate::network::Network::default(),
            ai: crate::ai::Settings::default(),
            ai_services: BTreeMap::new(),
            accounts: vec![],
            actions: vec![],
            splits: BTreeMap::new(),
            histories: vec![],
            ignore_spaces: false,
            visible_spaces: true,
            wrap_diff: false,
            side_by_side: false,
            context: 3,
            sort_date: true,
            remote_branches: true,
            tree: false,
            staging_mode: 0,
            show_tag_labels: true,
            ignored_files: false,
            list_tracked: false,
            force_fetch_tags: false,
            fetch_tags: false,
            tags_descending: true,
            collapse_branches: false,
            bookmark_sort: 0,
            sign: false,
            auto_fetch_minutes: 0,
            font_size: 12.,
            file_double_click: "stage".into(),
            confirm_trust: true,
            check_updates: true,
            use_gh_updates: true,
            skipped_version: String::new(),
            gravatar: false,
            open_after_clone: true,
            terminal: "Terminal".into(),
            editor: String::new(),
            diff_tool: String::new(),
            merge_tool: String::new(),
        }
    }
}

pub fn data_dir() -> PathBuf {
    env::var_os("GITAA_DATA_DIR").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(env::var_os("HOME").expect("HOME")).join("Library/Application Support/Gitaa")
    })
}

impl Config {
    pub fn load() -> Result<Self> {
        Self::read(&data_dir().join("settings.json"))
    }
    pub fn read(file: &Path) -> Result<Self> {
        match fs::read(file) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|e| format!("配置文件无法读取 {}: {e}", file.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.to_string()),
        }
    }
    pub fn save(&self) -> Result<()> {
        self.write(&data_dir().join("settings.json"))
    }
    pub fn write(&self, path: &Path) -> Result<()> {
        fs::create_dir_all(path.parent().ok_or("设置路径无效")?).map_err(|e| e.to_string())?;
        let data = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        let now =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        let temp = path.with_extension(format!("{}.{}.tmp", std::process::id(), now.as_nanos()));
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)
            .map_err(|e| e.to_string())?;
        if let Err(e) =
            f.write_all(&data).and_then(|_| f.sync_all()).and_then(|_| fs::rename(&temp, path))
        {
            let _ = fs::remove_file(temp);
            return Err(e.to_string());
        }
        Ok(())
    }
    pub fn bookmark(&mut self, path: &Path) -> &mut Bookmark {
        let i = self.bookmarks.iter().position(|b| b.root == path).unwrap_or_else(|| {
            self.bookmarks.push(Bookmark {
                root: path.to_owned(),
                label: repo_name(path),
                ..Default::default()
            });
            self.bookmarks.len() - 1
        });
        &mut self.bookmarks[i]
    }
    pub fn opened(&mut self, root: &Path) {
        self.bookmark(root);
        if !self.open.iter().any(|p| p == root) {
            self.open.push(root.to_owned());
        }
        self.current = Some(root.to_owned());
        self.recent.retain(|p| p != root);
        self.recent.insert(0, root.to_owned());
        self.recent.truncate(24);
    }
    pub fn add_group(&mut self, group: &str) -> Result<()> {
        if group.is_empty() {
            return Ok(());
        }
        let mut prefix = String::new();
        let parts = group.split('/').collect::<Vec<_>>();
        if parts.iter().any(|p| {
            p.trim() != *p
                || p.is_empty()
                || matches!(*p, "." | ".." | "全部分组" | "未分组" | "根目录")
                || p.contains(['\n', '\r'])
        }) {
            return Err("分组名称无效，嵌套分组可用 / 分隔。".into());
        }
        for part in parts {
            if !prefix.is_empty() {
                prefix.push('/')
            }
            prefix.push_str(part);
            if !self.groups.contains(&prefix) {
                self.groups.push(prefix.clone())
            }
        }
        self.groups.sort();
        Ok(())
    }
    pub fn move_group(&mut self, old: &str, next: &str) -> Result<()> {
        if old == next {
            return Ok(());
        }
        let prefix = format!("{old}/");
        if !self.groups.iter().any(|s| s == old)
            || next.starts_with(&prefix)
            || self.groups.iter().any(|s| s == next)
        {
            return Err("目标分组已存在或位于原分组中。".into());
        }
        self.add_group(next)?;
        let rename = |value: &str| -> String {
            if value == old {
                next.into()
            } else if let Some(tail) = value.strip_prefix(&prefix) {
                if next.is_empty() { tail.into() } else { format!("{next}/{tail}") }
            } else {
                value.into()
            }
        };
        let mut groups =
            self.groups.iter().map(|s| rename(s)).filter(|s| !s.is_empty()).collect::<Vec<_>>();
        groups.sort();
        groups.dedup();
        self.groups = groups;
        for b in &mut self.bookmarks {
            b.group = rename(&b.group)
        }
        Ok(())
    }
    pub fn title(&self, p: &Path) -> String {
        self.bookmarks
            .iter()
            .find(|b| b.root == p && !b.label.is_empty())
            .map(|b| b.label.clone())
            .unwrap_or_else(|| repo_name(p))
    }
    pub fn record_commit(&mut self, message: &str) {
        self.histories.retain(|m| m != message);
        self.histories.insert(0, message.to_owned());
        self.histories.truncate(30);
    }
    pub fn tool(&self, name: &str) -> PathBuf {
        self.paths.get(name).filter(|p| !p.is_empty()).map(PathBuf::from).unwrap_or_else(|| {
            if name == "git" { PathBuf::from("/usr/bin/git") } else { PathBuf::from(name) }
        })
    }
}
pub fn repo_name(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().to_string()
}
pub fn expand(s: &str) -> PathBuf {
    if let Some(rest) = s.strip_prefix("~/") {
        PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(rest)
    } else {
        PathBuf::from(s)
    }
}

/// Append only to a regular, private repository file. Never follow a redirected
/// metadata directory or a link into another checkout.
pub fn append_local(base: &Path, relative: &Path, text: &str) -> Result<()> {
    use std::os::unix::fs::MetadataExt;
    if !relative.components().all(|c| matches!(c, std::path::Component::Normal(_))) {
        return Err("设置路径无效".into());
    }
    let base = base.canonicalize().map_err(|e| e.to_string())?;
    let path = base.join(relative);
    let parent = path.parent().ok_or("设置路径无效")?;
    if parent.canonicalize().map_err(|e| e.to_string())? != parent {
        return Err("不写入符号链接目录".into());
    }
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(&path)
        .map_err(|e| format!("无法更新 {}，请检查权限和符号链接。{e}", path.display()))?;
    let stat = f.metadata().map_err(|e| e.to_string())?;
    if !stat.is_file() || stat.nlink() != 1 {
        return Err("拒绝修改特殊文件或硬链接".into());
    }
    f.write_all(text.as_bytes()).map_err(|e| e.to_string())
}
