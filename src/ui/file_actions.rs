use super::{
    app::*,
    commands::one,
    dialog::Dialog,
    native::*,
    tasks::{Payload, Slot},
};
use gitaa::{
    Result,
    runner::Job,
    vcs::repo::{File, Source},
};
use objc2::{class, msg_send, runtime::AnyObject};
use std::{
    fs,
    path::{Component, Path, PathBuf},
};

fn safe_relative(p: &Path) -> bool {
    !p.as_os_str().is_empty()
        && p.components().all(|c| matches!(c,Component::Normal(s) if s!=".git"&&s!=".hg"))
}
fn trash(path: &Path) -> Result<()> {
    let url: Obj = unsafe {
        msg_send![class!(NSURL),fileURLWithPath:&*ns(path.to_str().ok_or("无法移至废纸篓的文件名")?)]
    };
    let manager: Obj = unsafe { msg_send![class!(NSFileManager), defaultManager] };
    let ok: bool = send!(manager,trashItemAtURL:&*url,resultingItemURL:std::ptr::null_mut::<*mut AnyObject>(),error:std::ptr::null_mut::<*mut AnyObject>());
    if ok { Ok(()) } else { Err(format!("无法移至废纸篓，文件已保留 {}", path.display())) }
}
impl App {
    fn working_selection(&self) -> Vec<File> {
        if self.s.inspecting() {
            return vec![];
        }
        let key = if self.s.source == Source::Index
            || !self.git() && self.s.file.as_ref().is_some_and(|f| self.s.hg_selected.contains(&f.path))
        {
            "staged"
        } else {
            "pending"
        };
        self.chosen_files(key, false)
    }
    pub fn file_action(&mut self, cmd: &str) -> Result<()> {
        let repo = self.repo()?;
        let git = repo.is_git();
        let mut d = Dialog::new(self.pal);
        match cmd {
            "discard" => {
                let mut files = self.working_selection();
                files.retain(|f| !f.whole());
                if files.is_empty() {
                    if self.page != Page::Status {
                        return self.route("status");
                    }
                    return Err("请选择要丢弃的文件".into());
                }
                if files.iter().any(|f| f.conflict) {
                    return self.file_action("resolve");
                }
                let names = files.iter().take(9).map(|f| f.name()).collect::<Vec<_>>().join("\n");
                let index = git && self.s.source == Source::Index;
                let warning = if index {
                    "从 HEAD 恢复暂存区和工作区。所选文件中未暂存的改动也会丢失。"
                } else if git {
                    "从暂存区恢复已跟踪文件。未跟踪的文件移入废纸篓。"
                } else {
                    "恢复所选文件到父修订版本，未跟踪的文件移入废纸篓。"
                };
                if !confirm(
                    "丢弃文件更改？",
                    &format!("{warning}\n\n共 {} 个文件\n{names}", files.len()),
                    "丢弃更改",
                ) {
                    return Ok(());
                }
                if self.tasks.busy(&repo.root) {
                    return Err("请等待当前操作完成".into());
                }
                let to_check = files.iter().flat_map(|f| f.paths()).cloned().collect::<Vec<_>>();
                let mut pending_trash = vec![];
                let mut paths = vec![];
                for f in files.drain(..) {
                    if !safe_relative(&f.path) {
                        return Err("路径无效".into());
                    }
                    if f.untracked() && !index {
                        let absolute = repo.root.join(&f.path);
                        if absolute.is_dir() && !absolute.is_symlink() {
                            return Err("请逐个处理未跟踪的目录，目录不会被自动删除。".into());
                        }
                        let parent = absolute
                            .parent()
                            .ok_or("不支持的路径")?
                            .canonicalize()
                            .map_err(|e| e.to_string())?;
                        if !parent.starts_with(&repo.root) {
                            return Err("路径位于仓库外部".into());
                        }
                        pending_trash.push(absolute);
                    } else {
                        if index && let Some(prev) = f.previous {
                            paths.push(prev)
                        }
                        paths.push(f.path);
                    }
                }
                let j = if !git {
                    Job::hg(["revert", "--"])
                } else if index {
                    if self.s.snapshot.head.is_empty() {
                        return Err("首个提交前请先取消暂存，再将未跟踪文件移入废纸篓。".into());
                    }
                    Job::git([
                        "--literal-pathspecs",
                        "restore",
                        "--source=HEAD",
                        "--staged",
                        "--worktree",
                        "--",
                    ])
                } else {
                    Job::git(["--literal-pathspecs", "restore", "--worktree", "--"])
                };
                let before = (*self.s.snapshot).clone();
                self.tasks.submit(Slot::Write, "丢弃更改", self.runner(), move |r| {
                    let now = gitaa::vcs::repo::snapshot(r, &repo)?;
                    before.verify_restore(&now, &to_check)?;
                    let log = if paths.is_empty() {
                        String::new()
                    } else {
                        super::tasks::sequence(r, vec![j.args(paths)])?
                    };
                    for path in pending_trash {
                        if r.cancel.stopped() {
                            return Err("已取消".into());
                        }
                        // NSFileManager performs the move within this worker's pool.
                        objc2::rc::autoreleasepool(|_| trash(&path))?
                    }
                    Ok(Payload::Written(log))
                })
            }
            "untrack" => {
                let files = self.working_selection();
                if files.is_empty() {
                    return Err("请先选择已跟踪文件".into());
                }
                if !confirm("停止跟踪？", "索引中的文件将被移除，现有工作区文件会保留。", "停止跟踪")
                {
                    return Ok(());
                }
                let j = if git {
                    Job::git(["--literal-pathspecs", "rm", "--cached", "--"])
                } else {
                    Job::hg(["forget", "--"])
                };
                self.write("停止跟踪", vec![j.args(files.iter().map(|f| &f.path))])
            }
            "ignore" => {
                let f = self.file()?;
                let mut value = f.path.to_string_lossy().into_owned();
                if git {
                    for ch in ['\\', '*', '?', '[', ']', ' '] {
                        value = value.replace(ch, &format!("\\{ch}"))
                    }
                    value = format!("/{value}");
                } else {
                    value = format!("glob:{value}")
                }
                d.field("pattern", "忽略规则", &value);
                if git {
                    d.choose("scope", "应用范围", &["仓库 .gitignore", "仅本地 .git/info/exclude"], 0)
                }
                if !d.run("忽略文件", "添加") {
                    return Ok(());
                }
                let rule = d.required("pattern")?;
                if rule.contains(['\n', '\r']) {
                    return Err("请使用单行规则".into());
                }
                let local = d.idx("scope") == 1;
                self.tasks.submit(Slot::Write, "添加忽略规则", self.runner(), move |r| {
                    let (base, path) = if local {
                        let common = r.dir.join(r.text(Job::git(["rev-parse", "--git-common-dir"]))?);
                        if common.is_symlink() {
                            return Err("不写入符号链接目录".into());
                        }
                        if !common.join("info").exists() {
                            fs::create_dir(common.join("info")).map_err(|e| e.to_string())?
                        }
                        (common, Path::new("info/exclude"))
                    } else {
                        (r.dir.clone(), Path::new(if git { ".gitignore" } else { ".hgignore" }))
                    };
                    gitaa::config::append_local(&base, path, &format!("\n{rule}\n"))?;
                    Ok(Payload::Written(base.join(path).display().to_string()))
                })
            }
            "reopenConflict" => {
                let resolved = &self.s.snapshot.resolved;
                if resolved.is_empty() {
                    return Err("未找到可重新打开的冲突文件。".into());
                }
                let names =
                    resolved.iter().map(|path| gitaa::vcs::repo::path_label(path)).collect::<Vec<_>>();
                let selected = resolved
                    .iter()
                    .position(|p| self.s.file.as_ref().is_some_and(|file| file.path == *p))
                    .unwrap_or(0);
                d.choose(
                    "file",
                    "已解决的文件",
                    &names.iter().map(String::as_str).collect::<Vec<_>>(),
                    selected,
                );
                d.note(if git {
                    "从 Git 记录的合并阶段恢复冲突标记。"
                } else {
                    "保留文件内容，重新标记为未解决。"
                });
                if !d.run("重新打开冲突", "继续") {
                    return Ok(());
                }
                let i = d.idx("file");
                if !git {
                    return self.guarded_changes(
                        "重新打开冲突",
                        vec![Job::hg(["resolve", "--unmark", "--"]).arg(&resolved[i])],
                    );
                }
                if !confirm(
                    "放弃此文件的解决结果？",
                    &format!("工作区和暂存区的以下文件将重新进入冲突状态。\n{}", names[i]),
                    "重新打开冲突",
                ) {
                    return Ok(());
                }
                let job =
                    Job::git(["--literal-pathspecs", "checkout", "--merge", "--"]).arg(&resolved[i]);
                self.guarded_changes("重新打开冲突", vec![job])
            }
            "resolve" | "externalMerge" => {
                let conflicts: Vec<_> = self.s.snapshot.files.iter().filter(|f| f.conflict).collect();
                if conflicts.is_empty() {
                    return Err("未检测到冲突文件".into());
                }
                let names = conflicts.iter().map(|f| f.name()).collect::<Vec<_>>();
                let pos = conflicts.iter().position(|f| Some(*f) == self.s.file.as_ref()).unwrap_or(0);
                d.choose(
                    "file",
                    "冲突文件",
                    &names.iter().map(String::as_str).collect::<Vec<_>>(),
                    pos,
                );
                d.choose(
                    "mode",
                    "解决方式",
                    &[
                        "启动外部合并工具",
                        "标记为已解决",
                        "保留当前一侧（ours）",
                        "采用另一侧（theirs）",
                        "删除该文件",
                        "在编辑器中打开",
                    ],
                    if cmd == "externalMerge" { 0 } else { 1 },
                );
                d.note("变基期间 ours 指正在变基到的历史，theirs 指被重放的提交。");
                let batch =
                    self.working_selection().into_iter().filter(|f| f.conflict).collect::<Vec<_>>();
                if batch.len() > 1 {
                    d.tick("batch", &format!("对选中的全部 {} 个冲突文件应用此操作", batch.len()), true)
                }
                if !d.run("解决冲突", "继续") {
                    return Ok(());
                }
                let selected = if d.on("batch") {
                    batch.iter().collect::<Vec<_>>()
                } else {
                    vec![conflicts[d.idx("file")]]
                };
                let mode = d.idx("mode");
                if mode == 5 {
                    for file in selected {
                        super::browser::open_with(&repo.root.join(&file.path), &self.cfg.editor, false)?
                    }
                    return Ok(());
                }
                let remove = |f: &File| {
                    mode == 4
                        || git
                            && match mode {
                                2 => f.index == 'D' || (f.index, f.work) == ('U', 'A'),
                                3 => f.work == 'D' || (f.index, f.work) == ('A', 'U'),
                                _ => false,
                            }
                };
                if mode >= 2 {
                    let files = selected
                        .iter()
                        .take(12)
                        .map(|file| {
                            format!("{}    {}", if remove(file) { "删除" } else { "覆盖" }, file.name())
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    let message = format!(
                        "所选 {} 个文件的手动修改将丢失。若选定的一侧没有该文件，它将被删除。\n\n{files}",
                        selected.len()
                    );
                    if !confirm("覆盖冲突文件？", &message, "确认") {
                        return Ok(());
                    }
                }
                let mut jobs = vec![];
                for file in selected {
                    let path = &file.path;
                    if git {
                        if remove(file) {
                            jobs.push(Job::git(["--literal-pathspecs", "rm", "--"]).arg(path));
                        } else if mode == 0 {
                            let tool = if self.cfg.merge_tool.is_empty() {
                                "opendiff"
                            } else {
                                &self.cfg.merge_tool
                            };
                            jobs.push(
                                Job::git([
                                    "--literal-pathspecs",
                                    "mergetool",
                                    "--no-prompt",
                                    &format!("--tool={tool}"),
                                    "--",
                                ])
                                .arg(path),
                            );
                        } else {
                            if mode != 1 {
                                jobs.push(
                                    Job::git([
                                        "--literal-pathspecs",
                                        "checkout",
                                        if mode == 2 { "--ours" } else { "--theirs" },
                                        "--",
                                    ])
                                    .arg(path),
                                );
                            }
                            jobs.push(Job::git(["--literal-pathspecs", "add", "--"]).arg(path));
                        }
                    } else {
                        if mode == 4 {
                            jobs.push(Job::hg(["remove", "--force", "--"]).arg(path));
                        }
                        jobs.push(
                            match mode {
                                1 | 4 => Job::hg(["resolve", "--mark", "--"]),
                                _ => Job::hg([
                                    "resolve",
                                    "--tool",
                                    match mode {
                                        2 => "internal:local",
                                        3 => "internal:other",
                                        _ => "opendiff",
                                    },
                                    "--",
                                ]),
                            }
                            .arg(path),
                        );
                    }
                }
                self.guarded_changes("解决冲突", jobs)
            }
            "externalDiff" => {
                let f = self.file()?;
                let mut j = if git {
                    let tool =
                        if self.cfg.diff_tool.is_empty() { "opendiff" } else { &self.cfg.diff_tool };
                    Job::git([
                        "--literal-pathspecs",
                        "difftool",
                        "--no-prompt",
                        &format!("--tool={tool}"),
                    ])
                } else {
                    Job::hg(["--config", "extensions.extdiff=", "extdiff", "--program", "opendiff"])
                };
                j = match &self.s.source {
                    Source::Index if git => j.arg("--cached"),
                    Source::Revision { base, oid } if git => {
                        if base.is_empty() {
                            j.arg(oid)
                        } else {
                            j.args([base, oid])
                        }
                    }
                    Source::Revision { oid, .. } => j.args(["--change", oid]),
                    _ => j,
                };
                self.write("外部比较", vec![j.arg("--").arg(f.path)])
            }
            "openVersion" | "quick" => {
                use gitaa::vcs::content::PreviewFile;
                let f = self.file()?;
                let src = self.s.source.clone();
                let quick = cmd == "quick";
                let editor = self.cfg.editor.clone();
                self.tasks.submit(
                    Slot::Preview,
                    if quick { "快速查看" } else { "打开只读副本" },
                    self.runner(),
                    move |r| {
                        let preview = if src == Source::Work && f.work != 'D' {
                            None
                        } else {
                            Some(PreviewFile::new(r, git, &f, &src)?)
                        };
                        let path = preview
                            .as_ref()
                            .map_or_else(|| r.dir.join(&f.path), |v| v.path().to_path_buf());
                        let job = if quick {
                            Job::new("/usr/bin/qlmanage", ["-p"])
                        } else if !editor.is_empty() {
                            Job::new("/usr/bin/open", ["-a", &editor])
                        } else {
                            Job::new("/usr/bin/open", ["-t"])
                        };
                        r.execute(job.arg(path))?;
                        Ok(Payload::Previewed(if quick { None } else { preview }))
                    },
                )
            }
            "fileRestore" | "exportFile" => {
                let f = self.file()?;
                if cmd == "fileRestore" {
                    let Source::Revision { ref oid, .. } = self.s.source else {
                        return Err("请选择历史版本中的文件".into());
                    };
                    let files = self.chosen_files("revisionFiles", false);
                    if files.is_empty() {
                        return Err("请选择要还原的文件".into());
                    }
                    let names = files.iter().take(10).map(File::name).collect::<Vec<_>>().join("\n");
                    let scope = format!(
                        "还原到 {}，覆盖工作区中的 {} 个文件。此版本不存在的文件会被移除。\n\n{names}",
                        oid.get(..10).unwrap_or(oid),
                        files.len()
                    );
                    if !confirm("将文件还原到所选版本？", &scope, "还原") {
                        return Ok(());
                    }
                    let j = if git {
                        Job::git([
                            "--literal-pathspecs",
                            "restore",
                            "--source",
                            oid,
                            "--worktree",
                            "--",
                        ])
                    } else {
                        Job::hg(["revert", "-r", oid, "--"])
                    };
                    return self
                        .guarded_changes("还原文件", vec![j.args(files.iter().map(|f| &f.path))]);
                }
                let name = f.path.file_name().unwrap_or_default().to_string_lossy();
                let Some(path) = choose_path("导出文件", false, true, &name) else { return Ok(()) };
                let job = gitaa::vcs::content::selected_blob(git, &f, &self.s.source)?;
                self.export("导出文件", job, path)
            }
            "createPatch" => {
                let mut options = if git {
                    vec!["未暂存更改", "已暂存更改", "当前提交", "所选提交的邮件补丁"]
                } else {
                    vec!["工作区", "当前修订"]
                };
                let idx = match &self.s.source {
                    Source::Work => 0,
                    Source::Index => 1,
                    _ => {
                        if git {
                            2
                        } else {
                            1
                        }
                    }
                };
                if self.s.revision.is_empty() {
                    options.truncate(if git { 2 } else { 1 })
                }
                d.choose("kind", "来源", &options, idx.min(options.len() - 1));
                if self.s.file.is_some() {
                    d.tick("single", "仅包含当前文件", false);
                }
                if !d.run("创建补丁", "选取位置…") {
                    return Ok(());
                }
                let Some(path) = choose_path("导出补丁", false, true, "changes.patch") else {
                    return Ok(());
                };
                let mut j = if git {
                    match d.idx("kind") {
                        0 => Job::git(["--literal-pathspecs", "diff", "--binary", "--no-ext-diff"]),
                        1 => Job::git([
                            "--literal-pathspecs",
                            "diff",
                            "--binary",
                            "--no-ext-diff",
                            "--cached",
                        ]),
                        2 => Job::git([
                            "--literal-pathspecs",
                            "show",
                            "--format=",
                            "--binary",
                            "--no-ext-diff",
                            &self.revision(""),
                        ]),
                        _ => Job::git([
                            "--literal-pathspecs",
                            "format-patch",
                            "--stdout",
                            "-1",
                            &self.revision(""),
                        ]),
                    }
                } else if d.idx("kind") == 0 {
                    Job::hg(["diff", "--git"])
                } else {
                    Job::hg(["export", "--git", "-r", &self.revision("")])
                };
                if d.on("single") {
                    j = j.arg("--").arg(self.file()?.path)
                }
                self.export("创建补丁", j, path)
            }
            "applyPatch" => {
                let Some(path) = choose_path("应用补丁", false, false, "") else { return Ok(()) };
                d.note(&path.to_string_lossy());
                if git {
                    d.choose(
                        "mode",
                        "应用方式",
                        &["工作区", "工作区和索引", "仅索引", "邮件补丁（git am）"],
                        0,
                    );
                    d.tick("reverse", "反向应用", false);
                    d.tick("dry", "仅检查", true);
                }
                if !d.run("应用补丁", "确定") {
                    return Ok(());
                }
                let mut j = if git { Job::git(["apply"]) } else { Job::hg(["import", "--no-commit"]) };
                if git {
                    match d.idx("mode") {
                        1 => j = j.arg("--index"),
                        2 => j = j.arg("--cached"),
                        3 => {
                            if d.on("dry") || d.on("reverse") {
                                return Err("邮件补丁不支持反向或仅检查，请取消这两个选项。".into());
                            }
                            j = Job::git(["am", "--3way"]);
                        }
                        _ => {}
                    }
                    if d.on("dry") {
                        j = j.arg("--check")
                    }
                    if d.on("reverse") {
                        j = j.arg("--reverse")
                    }
                }
                self.write("应用补丁", vec![j.arg("--").arg(path)])
            }
            "archive" => {
                let Some(rev) = one("归档", "提交或分支", &self.revision(""), self.pal) else {
                    return Ok(());
                };
                let Some(path) = choose_path("保存归档", false, true, "repository.zip") else {
                    return Ok(());
                };
                let id = gitaa::vcs::commands::operand(&rev)?;
                let gzip = path.to_string_lossy().ends_with(".tar.gz");
                let job = if git {
                    Job::git(["archive", if gzip { "--format=tar.gz" } else { "--format=zip" }, id])
                } else {
                    Job::hg(["archive", "-r", id, "-t", if gzip { "tgz" } else { "zip" }, "-"])
                };
                self.export("归档", job, path)
            }
            _ => Err("当前文件操作不可用".into()),
        }
    }
    fn export(&mut self, title: &str, job: Job, path: PathBuf) -> Result<()> {
        let allow_empty = title == "导出文件";
        self.tasks.submit(Slot::Write, title, self.runner(), move |r| {
            let line = job.display();
            let len = r.export(job, &path, allow_empty)?;
            Ok(Payload::Written(format!("$ {line}\n已保存到 {} · {len} B", path.display())))
        })
    }
}
