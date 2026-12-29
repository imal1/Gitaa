use super::{
    app::*,
    commands::{ask, one},
    native::*,
    tasks::{Payload, Slot},
};
use gitaa::{
    Result,
    config::{expand, repo_name},
    runner::{Job, Runner},
    vcs::repo::Repository,
};
use std::{
    ffi::OsStr,
    path::Path,
    process::{Command, Stdio},
};
use url::Url;

pub fn open_with(path: &Path, application: &str, reveal: bool) -> Result<()> {
    let mut c = Command::new("/usr/bin/open");
    if !application.is_empty() {
        c.args(["-a", application]);
    }
    if reveal {
        c.arg("-R");
    }
    c.arg(path).stdin(Stdio::null()).spawn().map(|_| ()).map_err(|e| e.to_string())
}
pub fn clone_name(url: &str) -> String {
    url.trim_end_matches('/')
        .rsplit(['/', ':'])
        .next()
        .unwrap_or_default()
        .trim_end_matches(".git")
        .into()
}
pub fn validate_remote(s: &str) -> Result<()> {
    if s.is_empty()
        || s.starts_with('-')
        || s.contains(['\0', '\r', '\n'])
        || s.contains("::") && !s.contains("://")
    {
        return Err("请输入有效的仓库地址或本地路径".into());
    }
    if let Ok(url) = Url::parse(s)
        && s.contains("://")
        && (!matches!(url.scheme(), "https" | "http" | "ssh" | "git" | "file")
            || url.password().is_some()
            || (matches!(url.scheme(), "http" | "https") && !url.username().is_empty()))
    {
        return Err("请使用受支持的 URL，并通过账户设置保存凭据。".into());
    }
    Ok(())
}
impl App {
    pub fn browser_action(&mut self, cmd: &str, arg: &str) -> Result<()> {
        match cmd {
            "url" => {
                let u = Url::parse(arg).map_err(|e| e.to_string())?;
                if u.scheme() != "gitaa" || u.host_str() != Some("clone") {
                    return Err("不支持的 Gitaa 链接".into());
                }
                let addr =
                    u.query_pairs().find(|(k, _)| k == "url").ok_or("缺少仓库地址")?.1.to_string();
                validate_remote(&addr)?;
                self.home(Page::Clone);
                self.form = Form {
                    name: clone_name(&addr),
                    url: addr,
                    open: self.cfg.open_after_clone,
                    recursive: true,
                    ..Default::default()
                };
            }
            "pickSource" => {
                if let Some(path) = choose_path("选择仓库", true, false, "") {
                    self.form.url = path.to_string_lossy().into();
                    self.form.name = clone_name(&self.form.url);
                    self.probe_source()?;
                }
            }
            "cloneSource" | "checkSource" => self.probe_source()?,
            "formDir" => {
                if self.form.name.is_empty() {
                    self.form.name = repo_name(Path::new(&self.form.dir));
                }
            }
            "pickDir" => {
                let create = self.page != Page::Add;
                let default = if self.form.name.is_empty() {
                    clone_name(&self.form.url)
                } else {
                    self.form.name.clone()
                };
                if let Some(path) = choose_path("选择目录", true, create, &default) {
                    self.form.dir = path.to_string_lossy().into();
                    if self.form.name.is_empty() {
                        self.form.name = repo_name(&path)
                    }
                }
            }
            "cloneOptions" => self.form.expanded = !self.form.expanded,
            "groupEdit" => {
                let mut d = super::dialog::Dialog::new(self.pal);
                let groups = self.cfg.groups.iter().map(String::as_str).collect::<Vec<_>>();
                if groups.is_empty() {
                    return self.browser_action("newGroup", "");
                }
                d.choose(
                    "group",
                    "分组",
                    &groups,
                    groups.iter().position(|s| *s == self.group).unwrap_or(0),
                );
                d.choose("act", "操作", &["重命名", "移除（保留书签）"], 0);
                d.field("name", "新名称", "");
                if !d.run("管理分组", "确定") {
                    return Ok(());
                }
                let old = d.choice("group")?;
                let next = if d.idx("act") == 0 {
                    d.required("name")?
                } else {
                    if !confirm("移除分组？", "书签及子分组将移到根目录。本地文件保持不变。", "移除")
                    {
                        return Ok(());
                    }
                    String::new()
                };
                self.cfg.move_group(&old, &next)?;
                self.group = next;
                self.save();
            }
            "bookmarkSort" => {
                self.cfg.bookmark_sort = self.layout.choice("bookmarkSort");
                self.save()
            }
            "group" | "dstGroup" => {
                let key = if cmd == "group" { "group" } else { "dstGroup" };
                let pos = self.layout.choice(key);
                self.group = match (cmd, pos) {
                    (_, 0) => String::new(),
                    ("group", 1) => "未分组".to_string(),
                    _ => self
                        .cfg
                        .groups
                        .get(pos - if cmd == "group" { 2 } else { 1 })
                        .cloned()
                        .unwrap_or_default(),
                };
            }
            "newGroup" => {
                if let Some(name) = one(
                    "新建文件夹",
                    "分组（/ 表示子组）",
                    if self.cfg.groups.contains(&self.group) { &self.group } else { "" },
                    self.pal,
                )
                .filter(|s| !s.is_empty())
                {
                    self.cfg.add_group(&name)?;
                    self.group = name;
                    self.save();
                }
            }
            "submitForm" => return self.submit_form(),
            "account" => {
                let next = self.layout.choice("account");
                if next != self.account {
                    self.search.clear();
                }
                self.account = next;
                self.load_hosted()?;
            }
            _ => {
                let table = self.layout.tables.get("bookmarks").ok_or("请先选择仓库")?;
                let row = table
                    .selected()
                    .first()
                    .copied()
                    .or_else(|| table.clicked())
                    .ok_or("请先选择仓库")?;
                let &idx = self.bookmark_ids.get(row).ok_or("请选择仓库")?;
                if self.page == Page::Remote {
                    let url = self.hosted.get(idx).ok_or("未找到远程仓库")?.1.clone();
                    if cmd == "copyUrl" {
                        clip(&url);
                        return Ok(());
                    }
                    self.home(Page::Clone);
                    self.form = Form {
                        name: clone_name(&url),
                        url,
                        open: self.cfg.open_after_clone,
                        account: self
                            .cfg
                            .accounts
                            .get(self.account)
                            .map(|a| a.id())
                            .unwrap_or_default(),
                        recursive: true,
                        ..Default::default()
                    };
                } else {
                    let b = self.cfg.bookmarks.get(idx).cloned().ok_or("未找到书签")?;
                    match cmd {
                        "bookmarkEdit" => {
                            if let Some(values) = ask(
                                "编辑书签",
                                "分组留空表示根目录。",
                                &[("名称", &b.label), ("文件夹", &b.group)],
                                "保存",
                                self.pal,
                            ) {
                                if values[0].is_empty() {
                                    return Err("名称不能为空".into());
                                }
                                self.cfg.add_group(&values[1])?;
                                self.cfg.bookmarks[idx].label = values[0].clone();
                                self.cfg.bookmarks[idx].group = values[1].clone();
                                self.save();
                            }
                        }
                        "bookmarkRemove" => {
                            if confirm("移除书签？", "本地文件和仓库将保留。", "移除")
                            {
                                self.cfg.bookmarks.remove(idx);
                                self.save();
                            }
                        }
                        "bookmarkUp" | "bookmarkDown" => {
                            let other =
                                if cmd == "bookmarkUp" { row.checked_sub(1) } else { Some(row + 1) };
                            let Some(target) = other.and_then(|i| self.bookmark_ids.get(i)).copied()
                            else {
                                return Ok(());
                            };
                            let mut ordered = self.bookmark_ids.clone();
                            let mut positions = ordered.clone();
                            positions.sort_unstable();
                            let target = ordered.iter().position(|i| *i == target).unwrap();
                            ordered.swap(row, target);
                            let updated = ordered
                                .iter()
                                .map(|&i| self.cfg.bookmarks[i].clone())
                                .collect::<Vec<_>>();
                            for (i, b) in positions.into_iter().zip(updated) {
                                self.cfg.bookmarks[i] = b
                            }
                            self.cfg.bookmark_sort = 2;
                            self.save();
                        }
                        "bookmarkCopy" => clip(&b.root.display().to_string()),
                        "bookmarkWeb" | "bookmarkInfo" => {
                            let repo = Repository::discover(&b.root)?;
                            if !self.allow_repository(&repo) {
                                return Ok(());
                            }
                            let mut runner = Runner::new(&repo.root, self.cfg.clone());
                            runner.explicit_bare = repo.bare;
                            if cmd == "bookmarkInfo" {
                                self.tasks.submit(Slot::Other, "仓库信息", runner, move |r| {
                                    let snapshot = gitaa::vcs::repo::snapshot(r, &repo)?;
                                    Ok(Payload::Text(super::preferences::repository_info(
                                        &repo, &snapshot,
                                    )))
                                })?;
                            } else {
                                self.tasks.submit(
                                    Slot::Other,
                                    "读取远程仓库",
                                    runner,
                                    move |r| {
                                        let remotes = if repo.is_git() {
                                            gitaa::vcs::repo::git_remotes(r)?
                                        } else {
                                            gitaa::vcs::hg::snapshot(r)?.remotes
                                        };
                                        Ok(Payload::BookmarkWeb(remotes))
                                    },
                                )?;
                            }
                        }
                        "bookmarkFinder" => open_with(&b.root, "", false)?,
                        "bookmarkTerminal" => open_with(&b.root, &self.cfg.terminal, false)?,
                        _ => self.open(&b.root)?,
                    }
                }
            }
        }
        self.needs_redraw = true;
        Ok(())
    }
    pub fn open_bookmark_remote(&mut self, urls: Vec<(String, String)>) -> Result<()> {
        let links = urls
            .iter()
            .filter_map(|(name, address)| {
                let url = super::hosting::remote_url(address).ok()?;
                let account = self.cfg.accounts.iter().find(|a| a.matches_url(&url));
                Some((name, super::hosting::website(account, &url)))
            })
            .collect::<Vec<_>>();
        if links.is_empty() {
            return Err("这个书签尚未配置可在浏览器中打开的远程仓库。".into());
        }
        let index = if links.len() > 1 {
            let mut d = super::dialog::Dialog::new(self.pal);
            let list = links.iter().map(|(n, u)| format!("{n}  ·  {u}")).collect::<Vec<_>>();
            d.choose("remote", "远程网站", &list.iter().map(String::as_str).collect::<Vec<_>>(), 0);
            if !d.run("查看远程", "打开") {
                return Ok(());
            }
            d.idx("remote")
        } else {
            0
        };
        open_url(&links[index].1);
        Ok(())
    }
    pub fn add_bookmark(&mut self, p: &Path) {
        let group =
            if self.cfg.groups.contains(&self.group) { self.group.clone() } else { String::new() };
        let b = self.cfg.bookmark(p);
        if !self.form.name.trim().is_empty() {
            b.label = self.form.name.trim().into()
        }
        b.group = group;
    }
    fn probe_source(&mut self) -> Result<()> {
        let addr = self.form.url.trim().to_owned();
        if addr.is_empty() {
            self.form.verification = None;
            return Ok(());
        }
        validate_remote(&addr)?;
        let local = expand(&addr);
        let name = clone_name(&addr);
        if self.form.name.trim().is_empty()
            || self.form.verification.as_ref().is_some_and(|(old, _)| clone_name(old) == self.form.name)
        {
            self.form.name = name.clone();
        }
        if self.form.dir.is_empty() || self.form.dir == self.form.destination_suggestion {
            let default = expand("~/Documents");
            let base = if default.is_dir() { default } else { expand("~/") };
            self.form.destination_suggestion = base.join(name).to_string_lossy().into_owned();
            self.form.dir = self.form.destination_suggestion.clone()
        }
        if local.is_absolute() && local.is_dir() {
            if let Ok(repo) = Repository::discover(&local)
                && Some(&repo.root) == local.canonicalize().ok().as_ref()
            {
                self.form.kind = usize::from(!repo.is_git());
                self.form.verification = Some((addr, format!("这是一个 {} 仓库", repo.kind.name())));
            } else {
                self.form.verification = Some((addr, "此目录未包含仓库".into()));
            }
            return Ok(());
        }
        self.form.verification = Some((addr.clone(), "正在检查远程仓库…".into()));
        let kind = self.form.kind;
        let mut job = if kind == 1 {
            Job::hg(["identify", "-i", "--", &addr])
        } else {
            Job::git(["ls-remote", "--symref", "--", &addr, "HEAD"])
        };
        if !self.form.account.is_empty() {
            job = job.env("GITAA_SELECTED_ACCOUNT", &self.form.account);
        }
        self.tasks.submit(Slot::Probe, "检查仓库类型", self.runner(), move |r| {
            let note = match r.execute(job) {
                Ok(_) => format!("这是一个 {} 仓库", if kind == 1 { "Mercurial" } else { "Git" }),
                Err(e) if r.cancel.stopped() => return Err(e),
                Err(e) => format!("无法连接 · {}", e.lines().next().unwrap_or("请检查地址和账户")),
            };
            Ok(Payload::Probe(addr, kind, note))
        })
    }
    fn submit_form(&mut self) -> Result<()> {
        if self.form.dir.trim().is_empty() {
            return Err("请选择本地路径".into());
        }
        let path = expand(self.form.dir.trim());
        if !path.is_absolute() {
            return Err("请选择完整路径".into());
        }
        if self.page == Page::Add {
            let repo = Repository::discover(&path)?;
            if self.form.open && !self.allow_repository(&repo) {
                return Ok(());
            }
            self.add_bookmark(&repo.root);
            self.cfg.bookmark(&repo.root).vcs = repo.kind.name().to_owned();
            if self.form.open {
                self.open(&repo.root)?
            } else {
                self.home(Page::Local)
            }
            self.save();
            return Ok(());
        }
        if self.tasks.busy(&path) {
            return Err("该目标路径正在执行克隆或创建，请等待完成或先取消。".into());
        }
        if path.exists()
            && (!path.is_dir() || path.read_dir().map_err(|e| e.to_string())?.next().is_some())
        {
            if self.page == Page::Clone || path.join(".git").exists() || path.join(".hg").exists() {
                return Err("目标目录不为空，无法克隆或覆盖已有仓库。".into());
            }
            if !confirm(
                "在现有目录中创建仓库？",
                &format!("保留该目录中的文件。\n{}", path.display()),
                "创建",
            ) {
                return Ok(());
            }
        }
        let hg = self.form.kind == 1;
        self.tasks.retire(Slot::Probe);
        let mut job = if hg { Job::hg(["init"]) } else { Job::git(["init"]) };
        let mut starter = vec![];
        if self.page == Page::Create && !hg {
            if !self.form.branch.is_empty() {
                let name = gitaa::vcs::commands::branch_name(&self.form.branch)?;
                job = job.arg(format!("--initial-branch={name}"));
            }
            if self.form.bare {
                if self.form.readme || self.form.ignore {
                    return Err("裸仓库没有工作区，无法添加 README 或 .gitignore。".into());
                }
                if path.exists() && path.read_dir().map_err(|e| e.to_string())?.next().is_some() {
                    return Err("请为裸仓库指定一个空目录。".into());
                }
                job = job.arg("--bare")
            }
            if self.form.readme {
                starter.push(("README.md", format!("# {}\n", repo_name(&path))))
            }
            if self.form.ignore {
                starter.push((".gitignore", ".DS_Store\n".to_owned()))
            }
            for (name, _) in &starter {
                if path.join(name).symlink_metadata().is_ok() {
                    return Err(format!("已有 {name}，不会覆盖现有文件。"));
                }
            }
        }
        if self.page == Page::Clone {
            let addr = self.form.url.trim();
            validate_remote(addr)?;
            job = if hg { Job::hg(["clone"]) } else { Job::git(["clone", "--progress"]) };
            if !hg && self.form.bare {
                job = job.arg("--bare")
            }
            if !hg && self.form.single {
                job = job.arg("--single-branch")
            }
            if !self.form.bare && self.form.no_checkout {
                job = job.arg(if hg { "--noupdate" } else { "--no-checkout" })
            }
            if !hg && self.form.recursive && !self.form.no_checkout && !self.form.bare {
                job = job.arg("--recurse-submodules")
            }
            if !hg && self.form.skip_lfs {
                job = job.env("GIT_LFS_SKIP_SMUDGE", "1")
            }
            if !self.form.branch.is_empty() {
                job = job.arg(if hg { "--rev" } else { "--branch" }).arg(&self.form.branch)
            }
            if !hg && !self.form.depth.is_empty() {
                if self.form.depth.parse::<u32>().unwrap_or_default() == 0 {
                    return Err("克隆深度应为正整数".into());
                }
                job = job.arg("--depth").arg(&self.form.depth)
            }
            job = job.arg("--").arg(if addr.starts_with("~/") {
                expand(addr).into_os_string()
            } else {
                OsStr::new(addr).to_owned()
            });
        } else {
            job = job.arg("--")
        }
        job = job.arg(&path);
        let label = self.form.name.trim().to_owned();
        let open = self.form.open;
        let account = self.form.account.clone();
        if !account.is_empty() {
            let a = self.cfg.accounts.iter().find(|a| a.id() == account).ok_or("找不到该账户")?;
            if !Url::parse(&self.form.url).is_ok_and(|u| a.matches_url(&u)) {
                return Err("克隆地址与 HTTPS 账户不匹配，请重新选择。".into());
            }
            job = job.env("GITAA_SELECTED_ACCOUNT", &account);
        }
        let group =
            if self.cfg.groups.contains(&self.group) { self.group.clone() } else { String::new() };
        let parent = path.parent().filter(|d| d.is_dir()).ok_or("父目录不存在")?.to_path_buf();
        let runner = Runner::new(parent, self.cfg.clone());
        let cancel = runner.cancel.clone();
        let display_name = if label.is_empty() { repo_name(&path) } else { label.clone() };
        let title = if self.page == Page::Clone {
            format!("克隆 {display_name}")
        } else {
            format!("创建 {display_name}")
        };
        let target_key = path.clone();
        self.tasks.submit_for(Slot::Write, title, target_key, runner, move |r| {
            r.execute(job)?;
            let root = Repository::discover(&path)?.root;
            for (name, data) in starter {
                use std::io::Write;
                std::fs::OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .open(root.join(name))
                    .and_then(|mut f| f.write_all(data.as_bytes()))
                    .map_err(|e| format!("已创建仓库，但无法创建 {name}。{e}"))?;
            }
            Ok(Payload::Created { root, label, group, account, open })
        })?;
        self.form.pending = Some(cancel);
        self.needs_redraw = true;
        Ok(())
    }
}
