use super::{
    app::*,
    commands::one,
    native::*,
    tasks::{Payload, Slot},
};
use gitaa::{
    Result,
    runner::Job,
    vcs::{
        patch::Apply,
        repo::{self, File, Source},
    },
};
use std::collections::BTreeSet;

impl App {
    pub fn operation(&mut self, cmd: &str, arg: &str) -> Result<()> {
        match cmd {
            "portrait" => self.edit_portrait(),
            "stage" | "unstage" | "stageAll" | "unstageAll" => {
                self.stage(cmd.starts_with("stage"), cmd.ends_with("All"))
            }
            "applyLines" | "applyHunk" | "discardLines" | "discardHunk" => self.apply_patch(cmd),
            "copyLines" => {
                let content = self
                    .diff_selection()
                    .iter()
                    .map(|&i| self.s.patch.text(i))
                    .collect::<Vec<_>>()
                    .join("\n");
                clip(&content);
                Ok(())
            }
            "copyId" | "copyMessage" => {
                if let Some(r) = self.s.selected_commit() {
                    if cmd == "copyId" {
                        clip(&self.s.revision.join("\n"))
                    } else {
                        clip(&r.description)
                    }
                } else {
                    return Err("请选择提交记录".into());
                }
                Ok(())
            }
            "commit" => self.commit(),
            "aiGen" => self.ai_generate(),
            "commitOptions" => {
                let chk = |s: bool, yes: &'static str, no: &'static str| if s { yes } else { no };
                let mut entries = vec![(chk(self.s.amend, "✓ 修改上次提交", "修改上次提交"), "amend")];
                if self.git() {
                    entries.extend([
                        (chk(self.s.sign, "✓ 签名提交", "签名提交"), "sign"),
                        (chk(self.s.signoff, "✓ 添加 Signed-off-by", "添加 Signed-off-by"), "signoff"),
                        (chk(self.s.skip_hooks, "✓ 跳过校验钩子", "跳过校验钩子"), "skipHooks"),
                        (chk(self.s.clean_message, "✓ 清除注释行", "清除注释行"), "cleanMessage"),
                        ("使用提交模板", "template"),
                    ]);
                } else {
                    entries.push((
                        chk(self.s.close_branch, "✓ 关闭当前分支", "关闭当前分支"),
                        "closeBranch",
                    ))
                }
                entries.extend([("本次提交作者…", "author"), ("设置仓库身份…", "identity")]);
                self.popup(cmd, &entries);
                Ok(())
            }
            "author" => {
                if let Some(name) = one("本次提交作者", "姓名 <电子邮件>", &self.s.author, self.pal)
                {
                    if !name.is_empty()
                        && (!name.contains(" <") || !name.ends_with('>') || name.contains(['\r', '\n']))
                    {
                        return Err("请使用 姓名 <电子邮件> 格式，留空使用仓库身份。".into());
                    }
                    self.s.author = name;
                    self.needs_redraw = true;
                }
                Ok(())
            }
            "closeBranch" => {
                self.s.close_branch = !self.s.close_branch;
                self.needs_redraw = true;
                Ok(())
            }
            "cleanMessage" => {
                self.s.clean_message = !self.s.clean_message;
                self.needs_redraw = true;
                Ok(())
            }
            "amend" => {
                let repo = self.repo()?;
                self.s.amend = !self.s.amend;
                if self.s.amend {
                    let cmd = if repo.is_git() {
                        Job::git(["log", "-1", "--format=%B"])
                    } else {
                        Job::hg(["log", "-r", ".", "-T", "{desc}"])
                    };
                    self.tasks.submit(Slot::Other, "读取提交说明", self.runner(), move |r| {
                        r.text(cmd).map(Payload::Amend)
                    })?;
                }
                self.needs_redraw = true;
                Ok(())
            }
            "sign" | "signoff" | "skipHooks" | "template" => {
                match cmd {
                    "sign" => self.s.sign = !self.s.sign,
                    "signoff" => self.s.signoff = !self.s.signoff,
                    "skipHooks" => self.s.skip_hooks = !self.s.skip_hooks,
                    _ => {
                        if self.s.snapshot.template.is_empty() {
                            return self.preferences("repoSettings", "");
                        }
                        if !self.s.draft.is_empty()
                            && self.s.draft != self.s.snapshot.template
                            && !confirm("替换提交说明？", "将使用仓库提交模板覆盖当前说明。", "替换")
                        {
                            return Ok(());
                        }
                        self.s.draft = self.s.snapshot.template.clone();
                        self.s.clean_message = true;
                    }
                }
                self.needs_redraw = true;
                Ok(())
            }
            "messages" => {
                if self.cfg.histories.is_empty() {
                    info("最近的提交说明", "当前还没有通过 Gitaa 成功提交的记录。");
                    return Ok(());
                }
                let labels = self
                    .cfg
                    .histories
                    .iter()
                    .enumerate()
                    .map(|(i, s)| (s.lines().next().unwrap_or(""), format!("message:{i}")))
                    .collect::<Vec<_>>();
                let view = self.layout.get("commitOptions").ok_or("请先打开文件状态")?;
                super::menu::popup(
                    &super::menu::context(
                        &labels.iter().map(|(t, c)| (*t, c.as_str())).collect::<Vec<_>>(),
                    ),
                    view,
                );
                Ok(())
            }
            "message" => {
                if let Some(m) = self.cfg.histories.get(super::commands::index(arg)?) {
                    self.s.draft = m.clone();
                    self.needs_redraw = true;
                }
                Ok(())
            }
            "identity" => {
                let s = &self.s.snapshot.identity;
                let (name, email) = s.split_once(" <").unwrap_or((s, ""));
                if let Some(fields) = super::commands::ask(
                    "提交身份",
                    "仅修改当前仓库的设置。",
                    &[("姓名", name), ("电子邮件", email.trim_end_matches('>'))],
                    "保存",
                    self.pal,
                ) {
                    if fields.iter().any(|s| s.is_empty() || s.contains(['\n', '\r'])) {
                        return Err("请填写有效的姓名和邮件地址".into());
                    }
                    if self.git() {
                        self.write(
                            "配置提交身份",
                            vec![
                                Job::git(["config", "--local", "user.name", &fields[0]]),
                                Job::git(["config", "--local", "user.email", &fields[1]]),
                            ],
                        )?;
                    } else {
                        self.hg_config("ui", "username", &format!("{} <{}>", fields[0], fields[1]))?;
                    }
                }
                Ok(())
            }
            "fileMenu" => {
                let tool = super::preferences::diff_label(&self.cfg.diff_tool);
                self.popup(
                    cmd,
                    &[
                        ("复制路径", "copyPath"),
                        ("在访达中显示", "revealFile"),
                        (&format!("外部差异工具 · {tool}"), "externalDiff"),
                        ("配置外部差异工具…", "settings:diff"),
                        ("逐行追溯", "blame"),
                        ("文件历史", "fileLog"),
                        ("创建补丁…", "createPatch"),
                    ],
                );
                Ok(())
            }
            "diffOptions" => {
                self.popup(
                    cmd,
                    &[
                        (
                            if self.cfg.side_by_side { "统一差异" } else { "✓ 统一差异" },
                            "diffMode:unified",
                        ),
                        (
                            if self.cfg.side_by_side { "✓ 左右对照" } else { "左右对照" },
                            "diffMode:split",
                        ),
                        ("-", ""),
                        (
                            if self.cfg.ignore_spaces { "✓ 忽略空白" } else { "忽略空白" },
                            "ignoreSpaces",
                        ),
                        (
                            if self.cfg.visible_spaces {
                                "✓ 显示空白字符"
                            } else {
                                "显示空白字符"
                            },
                            "showSpaces",
                        ),
                        (if self.cfg.wrap_diff { "✓ 自动换行" } else { "自动换行" }, "wrapDiff"),
                        ("上下文行数…", "diffContext"),
                        ("字体大小…", "diffFont"),
                        ("差异与合并设置…", "settings:diff"),
                        ("复制所选行", "copyLines"),
                    ],
                );
                Ok(())
            }
            "diffMode" => {
                self.cfg.side_by_side =
                    if arg.is_empty() { self.layout.choice("diffMode") == 1 } else { arg == "split" };
                self.needs_redraw = true;
                self.save();
                Ok(())
            }
            "wrapDiff" => {
                self.cfg.wrap_diff = !self.cfg.wrap_diff;
                self.needs_redraw = true;
                self.save();
                Ok(())
            }
            "showSpaces" => {
                self.cfg.visible_spaces = !self.cfg.visible_spaces;
                self.needs_redraw = true;
                self.save();
                Ok(())
            }
            "ignoreSpaces" | "diffContext" | "diffFont" => {
                if cmd == "ignoreSpaces" {
                    self.cfg.ignore_spaces = !self.cfg.ignore_spaces
                } else if cmd == "diffContext" {
                    if let Some(n) =
                        one("差异设置", "上下文行数", &self.cfg.context.to_string(), self.pal)
                    {
                        self.cfg.context = n.parse::<u16>().map_err(|_| "请输入数字")?.min(10000)
                    }
                } else if let Some(n) =
                    one("差异设置", "字体大小", &self.cfg.font_size.to_string(), self.pal)
                {
                    self.cfg.font_size =
                        n.parse::<u16>().map_err(|_| "请输入数字")?.clamp(9, 36) as f64;
                }
                self.save();
                if let Some(f) = self.s.file.clone() {
                    self.preview(f, self.s.source.clone())?
                }
                Ok(())
            }
            _ => self.extended(cmd, arg),
        }
    }
    pub fn file(&self) -> Result<File> {
        self.s.file.clone().ok_or_else(|| "请先选择文件".into())
    }
    pub fn stage(&mut self, add: bool, all: bool) -> Result<()> {
        let repo = self.repo()?;
        let mut files = self.chosen_files(if add { "pending" } else { "staged" }, all);
        files.retain(|f| !f.whole());
        if files.is_empty() {
            return Err("请先从相应列表中选择文件".into());
        }
        if !repo.is_git() {
            for f in files {
                if add {
                    self.s.hg_selected.insert(f.path);
                } else {
                    self.s.hg_selected.remove(&f.path);
                }
            }
            self.needs_redraw = true;
            return Ok(());
        }
        if add
            && files.iter().any(|f| f.work == '!')
            && !confirm(
                "强制暂存已忽略的文件？",
                "已忽略的文件中可能包含密钥、配置或生成文件。请检查所选内容。",
                "仍然暂存",
            )
        {
            return Ok(());
        }
        if add
            && files.iter().any(|f| f.conflict)
            && !confirm("标记冲突已解决？", "请先确保所选文件中没有遗留的冲突标记。", "标记已解决")
        {
            return Ok(());
        }
        let job = repo::stage(&repo, &files, add, self.s.snapshot.head.is_empty())?;
        self.write(if add { "暂存文件" } else { "取消暂存" }, vec![job])
    }
    fn apply_patch(&mut self, cmd: &str) -> Result<()> {
        if !self.git() {
            return Err("请选择 Git 工作区".into());
        }
        if self.cfg.ignore_spaces {
            return Err("逐行处理前请先关闭“忽略空白”，以保护未显示的更改。".into());
        }
        if !self.can_patch() {
            return Err("所选文件的差异不能按行或块处理，请先检查文件状态。".into());
        }
        let repo = self.repo()?;
        let file = self.file()?;
        let source = self.s.source.clone();
        let mut selection = self.diff_selection();
        if cmd.ends_with("Hunk") {
            selection = selection.iter().flat_map(|&i| self.s.patch.hunk(i)).collect::<BTreeSet<_>>();
        }
        if selection.is_empty() {
            return Err("请在右侧选择要操作的差异行或块".into());
        }
        let mode = if cmd.starts_with("discard") {
            Apply::Discard
        } else {
            match source {
                Source::Index => Apply::Unstage,
                Source::Work => Apply::Stage,
                _ => Apply::ReverseCommit,
            }
        };
        if matches!(mode, Apply::ReverseCommit | Apply::Discard)
            && !confirm(
                "确认反向应用？",
                &format!("将修改工作区中的 {}，所选更改可能无法恢复。", file.path.display()),
                "继续",
            )
        {
            return Ok(());
        }
        let bytes = self.s.patch.select_for_view(&selection, mode, self.layout.split_diff)?;
        let raw = self.s.patch.raw.clone();
        self.tasks.submit(Slot::Write, "应用差异", self.runner(), move |r| {
            let now = repo::diff(r, &repo, &file, &source)?;
            if now.raw != raw || now.truncated {
                return Err("文件已变化，请刷新后重新选择。".into());
            }
            let job = mode.command(bytes);
            let check = job.clone().args;
            let mut trial = job.clone();
            trial.args.insert(check.len() - 1, "--check".into());
            r.execute(trial)?;
            let result = r.execute(job)?;
            Ok(Payload::Written(result.message()))
        })
    }
    fn commit(&mut self) -> Result<()> {
        let repo = self.repo()?;
        if self.page != Page::Status {
            return self.route("status");
        }
        let s = &self.s;
        let message = s.draft.trim().to_owned();
        if message.is_empty() {
            return Err("请输入提交说明".into());
        }
        if s.snapshot.files.iter().any(|f| f.conflict) {
            return Err("请先解决所有冲突".into());
        }
        if s.amend
            && !confirm("修改上次提交？", "提交 ID 会变化，已推送的历史可能需要重新协调。", "修改提交")
        {
            return Ok(());
        }
        let mut commands = vec![];
        let mut push = None;
        let mut include_work = !repo.is_git();
        if repo.is_git() {
            let mut command = Job::git([
                "commit",
                if s.clean_message { "--cleanup=strip" } else { "--cleanup=whitespace" },
                "--file=-",
            ])
            .input(message.clone().into_bytes());
            if !s.author.is_empty() {
                command = command.arg(format!("--author={}", s.author))
            }
            if s.amend {
                command = command.arg("--amend")
            }
            if s.sign {
                command = command.arg("-S")
            } else if s.snapshot.sign_commits {
                command = command.arg("--no-gpg-sign")
            }
            if s.signoff {
                command = command.arg("--signoff")
            }
            if s.skip_hooks {
                command = command.arg("--no-verify")
            }
            if !s.amend && s.snapshot.count(true) == 0 && s.snapshot.operation != "merge" {
                if !s.changed() {
                    return Err("没有可提交的更改".into());
                }
                if !confirm(
                    "暂存并提交所有更改？",
                    "将暂存当前工作区的全部未忽略变更，包括未跟踪文件。",
                    "暂存并提交",
                ) {
                    return Ok(());
                }
                include_work = true;
                let files =
                    s.snapshot.files.iter().filter(|f| f.work != '!').cloned().collect::<Vec<_>>();
                commands.push(repo::stage(&repo, &files, true, s.snapshot.head.is_empty())?);
            }
            commands.push(command);
            if s.push {
                use gitaa::vcs::commands::{Force, PushBranch, push as push_jobs};
                let snap = &s.snapshot;
                if snap.branch == "(detached)" || snap.remotes.is_empty() {
                    return Err("请先检出本地分支并设置远程仓库。".into());
                }
                let remote = snap.remote();
                let new = snap.upstream.is_empty();
                let dest = if new {
                    &snap.branch
                } else {
                    snap.upstream
                        .strip_prefix(&format!("{remote}/"))
                        .ok_or("未找到上游的远程仓库，请手动推送。")?
                };
                let branch = PushBranch { from: snap.branch.clone(), to: dest.into(), track: new };
                push = push_jobs(remote, &[branch], false, Force::Off)?.into_iter().next();
            }
        } else {
            let merge = s.snapshot.operation == "merge";
            let paths = s.hg_selected.clone();
            if merge {
                if !confirm(
                    "提交合并？",
                    "Mercurial 需要一起提交两个父修订的所有已跟踪更改。未跟踪的文件会保留。",
                    "提交合并",
                ) {
                    return Ok(());
                }
            } else if paths.is_empty()
                && !confirm("提交所有已跟踪更改？", "没有指定选中文件。", "提交所有")
            {
                return Ok(());
            }
            if !merge && !paths.is_empty() {
                commands.push(Job::hg(["addremove", "--"]).args(&paths));
            }
            let mut j = Job::hg(["commit", "-l", "-"]).input(message.clone().into_bytes());
            if s.amend {
                j = j.arg("--amend")
            }
            if !s.author.is_empty() {
                j = j.arg("--user").arg(&s.author)
            }
            if s.close_branch {
                if !confirm(
                    "关闭 Mercurial 分支？",
                    &format!("该提交将关闭分支 {}", s.snapshot.branch),
                    "关闭分支",
                ) {
                    return Ok(());
                }
                j = j.arg("--close-branch");
            }
            commands.push(if merge { j } else { j.arg("--").args(paths) });
            if s.push {
                push = Some(Job::hg(["push", "--", s.snapshot.hg_path(true)]))
            }
        }
        let old = (*s.snapshot).clone();
        self.tasks.submit(Slot::Write, "提交更改", self.runner(), move |r| {
            let current = repo::snapshot(r, &repo)?;
            old.verify_commit(&current, include_work)?;
            if push.is_some()
                && (old.upstream != current.upstream
                    || old.remotes != current.remotes
                    || old.push_urls != current.push_urls)
            {
                return Err("远程仓库或跟踪分支已改变，请先刷新再提交。".into());
            }
            for step in commands {
                r.execute(step)?;
            }
            let failure = push.and_then(|j| r.execute(j).err());
            Ok(Payload::Committed(message, failure))
        })?;
        self.needs_redraw = true;
        Ok(())
    }
    pub fn hg_config(&mut self, section: &str, key: &str, value: &str) -> Result<()> {
        if [section, key, value].iter().any(|s| s.contains(['\r', '\n', '\0']))
            || key.contains(['=', '[', ']'])
        {
            return Err("配置值无效".into());
        }
        let file = self.root();
        let update = format!("\n[{section}]\n{key} = {value}\n");
        self.tasks.submit(Slot::Write, "更新 Hg 配置", self.runner(), move |_| {
            gitaa::config::append_local(&file, std::path::Path::new(".hg/hgrc"), &update)?;
            Ok(Payload::Written(String::new()))
        })
    }
}
impl App {
    fn extended(&mut self, cmd: &str, arg: &str) -> Result<()> {
        match cmd {
            "settings" | "globalGit" | "networkSettings" | "tools" | "diagnose" | "repoInfo"
            | "repoSettings" | "signingKey" | "custom" | "run" | "ssh" | "installGuide" => {
                self.preferences(cmd, arg)
            }
            "accounts" | "web" | "pr" | "newRemote" | "prs" => self.services(cmd),
            "branch" | "checkout" | "merge" | "tag" | "stash" | "rebase" | "interactive" | "cherry"
            | "reset" | "revert" | "continue" | "abort" | "skip" => self.branch_action(cmd, arg),
            "stashSelected" => self.branch_action("stash", "selected"),
            "push" | "pull" | "fetch" | "remotes" => self.sync_action(cmd),
            "flow" | "lfs" | "submodule" | "subtree" | "worktree" | "bisect" | "hg" => {
                self.advanced(cmd)
            }
            "quick" | "openVersion" | "discard" | "untrack" | "ignore" | "resolve"
            | "reopenConflict" | "externalMerge" | "externalDiff" | "fileRestore" | "exportFile"
            | "createPatch" | "applyPatch" | "archive" => self.file_action(cmd),
            "finder" | "terminal" | "openFile" | "copyPath" | "revealFile" => {
                let root = if matches!(cmd, "finder" | "terminal") {
                    self.root()
                } else {
                    self.root().join(self.file()?.path)
                };
                if cmd == "copyPath" {
                    let paths = self
                        .s
                        .selected_paths
                        .iter()
                        .map(|p| self.root().join(p).display().to_string())
                        .collect::<Vec<_>>();
                    if paths.is_empty() {
                        clip(&root.to_string_lossy())
                    } else {
                        clip(&paths.join("\n"))
                    }
                    return Ok(());
                }
                super::browser::open_with(
                    &root,
                    match cmd {
                        "terminal" => &self.cfg.terminal,
                        "openFile" => &self.cfg.editor,
                        _ => "",
                    },
                    cmd == "revealFile",
                )
            }
            "fileLog" => {
                let f = self.file()?;
                self.page = Page::History;
                self.s.query.path = Some(f.path);
                self.s.query.search.clear();
                self.needs_redraw = true;
                self.reset_query()
            }
            "blame" => self.annotate(),
            "annotation" => {
                self.last_table = cmd.into();
                Ok(())
            }
            "closeBlame" => {
                self.s.annotations = None;
                self.needs_redraw = true;
                self.preview(self.file()?, self.s.source.clone())
            }
            "annotationCopy" | "annotationId" | "annotationShow" | "double.annotation" => {
                let data = self.s.annotations.as_ref().ok_or("请先打开逐行追溯")?;
                let rows = self.layout.selected("annotation");
                let line = rows.first().and_then(|i| data.get(*i)).ok_or("请选择代码行")?;
                if cmd == "annotationCopy" {
                    clip(
                        &rows
                            .into_iter()
                            .filter_map(|i| data.get(i))
                            .map(|l| l.code.as_str())
                            .collect::<Vec<_>>()
                            .join("\n"),
                    );
                    return Ok(());
                }
                if line.commit.id.is_empty() {
                    return self.route("status");
                }
                if cmd == "annotationId" {
                    clip(&line.commit.id);
                    return Ok(());
                }
                self.route(&format!("jumpTo:{}", line.commit.id))
            }
            "imageMode" => {
                self.s.image_mode = self.layout.choice("imageMode");
                self.needs_redraw = true;
                Ok(())
            }
            _ => Err(format!("未识别的命令 {cmd} {arg}")),
        }
    }
}
