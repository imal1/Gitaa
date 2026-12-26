use super::{app::*, dialog::Dialog, native::*};
use gitaa::{
    Result,
    runner::Job,
    vcs::{
        commands::{branch_name, operand},
        repo::RefKind,
    },
};
use std::path::{Component, Path};
fn relative(s: &str) -> Result<&str> {
    let path = Path::new(operand(s)?);
    if path.components().any(|p| !matches!(p,Component::Normal(name) if name!=".git"&&name!=".hg")) {
        return Err("请使用仓库内的相对路径。".into());
    }
    Ok(s)
}
impl App {
    pub fn advanced(&mut self, key: &str) -> Result<()> {
        let repo = self.repo()?;
        if key == "hg" {
            return self.hg_tools();
        }
        if !repo.is_git() && !matches!(key, "flow" | "bisect") {
            return Err("这个操作仅适用于 Git 仓库。".into());
        }
        let mut d = Dialog::new(self.pal);
        let snap = &self.s.snapshot;
        let label = match key {
            "flow" => {
                if repo.is_git() {
                    "Git Flow"
                } else {
                    "Hg Flow"
                }
            }
            "lfs" => "Git LFS",
            "submodule" => "子模块",
            "subtree" => "子树",
            "worktree" => "工作树",
            "bisect" => "二分查找",
            _ => return Err("高级操作无效".into()),
        };
        let mut extra = vec![];
        let mut show = false;
        let j = match key {
            "lfs" => {
                d.note("使用外部 git-lfs。缺少时请在设置中指定路径。");
                d.choose(
                    "action",
                    "操作",
                    &[
                        "在当前仓库初始化",
                        "跟踪模式",
                        "取消跟踪模式",
                        "查看跟踪规则",
                        "已跟踪文件",
                        "状态",
                        "获取对象",
                        "拉取",
                        "推送",
                        "检出本地对象",
                        "锁定文件",
                        "解除锁定",
                        "查看锁",
                        "检查存储",
                        "清理预览",
                        "清理未使用的对象",
                        "统计大文件",
                        "迁入 LFS",
                        "迁出 LFS",
                        "更新 Git LFS 钩子",
                        "卸载当前仓库的 LFS",
                    ],
                    0,
                );
                d.field(
                    "file",
                    "文件或匹配模式",
                    self.s.file.as_ref().map(|f| f.path.to_str().unwrap_or("")).unwrap_or("*.psd"),
                );
                d.field("remote", "远程仓库", snap.remote());
                d.tick("all", "包含全部引用（获取、推送或迁移）", false);
                if !d.run(label, "执行") {
                    return Ok(());
                }
                let mut j = Job::new("git-lfs", Vec::<String>::new());
                let action = d.idx("action");
                show = matches!(action,3..=5|12..=14|16);
                match action {
                    0 => j.args(["install", "--local"]),
                    1 | 2 => j
                        .arg(if action == 1 { "track" } else { "untrack" })
                        .arg("--")
                        .arg(d.required("file")?),
                    3 => j.arg("track"),
                    4 => j.args(["ls-files", "--long"]),
                    5 => j.arg("status"),
                    6..=8 => {
                        j = j.arg(["fetch", "pull", "push"][action - 6]);
                        if d.on("all") && action != 7 {
                            j = j.arg("--all")
                        }
                        j = j.arg(operand(&d.val("remote"))?);
                        if action == 8 && !d.on("all") {
                            j = j.arg("HEAD");
                        }
                        j
                    }
                    9 => j.arg("checkout"),
                    10..=12 => {
                        let remote = d.required("remote")?;
                        j = j
                            .arg(["lock", "unlock", "locks"][action - 10])
                            .arg(format!("--remote={}", operand(&remote)?));
                        if action != 12 {
                            j = j.arg("--").arg(d.required("file")?);
                        }
                        j
                    }
                    13 => j.arg("fsck"),
                    14 => j.args(["prune", "--dry-run"]),
                    16..=18 => {
                        let verb = ["info", "import", "export"][action - 16];
                        let mut migration = j.args(["migrate", verb, "--skip-fetch"]);
                        if d.on("all") {
                            migration = migration.arg("--everything")
                        }
                        if action == 16 {
                            migration
                        } else {
                            use super::tasks::{Payload, Slot, sequence};
                            if self.s.changed() || !snap.operation.is_empty() {
                                return Err("迁移前请先结束当前操作并提交或贮藏所有更改。".into());
                            }
                            let pattern = d.required("file")?;
                            if pattern.split(',').any(|part| part.trim().is_empty()) {
                                return Err("请用逗号分隔非空的文件模式。".into());
                            }
                            let range = if d.on("all") {
                                "所有本地引用"
                            } else {
                                "当前分支未推送的提交"
                            };
                            if !confirm(
                                "迁移大文件？",
                                &format!("匹配范围 {pattern}\n迁移将重写{range}的历史。请先做好备份。"),
                                "迁移",
                            ) {
                                return Ok(());
                            }
                            if action == 18 {
                                migration =
                                    migration.arg(format!("--remote={}", operand(&d.val("remote"))?))
                            }
                            let before = (**snap).clone();
                            self.needs_redraw = true;
                            return self.tasks.submit(Slot::Write, label, self.runner(), move |r| {
                                let now = gitaa::vcs::repo::snapshot(r, &repo)?;
                                before.verify_destructive_change(&now)?;
                                let attrs = r.text(
                                    Job::git(["cat-file", "blob", "HEAD:.gitattributes"]).allow(128),
                                )?;
                                let files = gitaa::vcs::commands::lfs_patterns(&attrs, &pattern);
                                let mut jobs = vec![
                                    migration
                                        .arg(format!("--include={}", files.join(",")))
                                        .arg("--yes"),
                                ];
                                if action == 17 {
                                    // Only hydrate matching clean pointers with local content.
                                    jobs.push(Job::new("git-lfs", ["checkout", "--"]).args(files));
                                }
                                sequence(r, jobs).map(Payload::Written)
                            });
                        }
                    }
                    19 => j.arg("update"),
                    20 => {
                        if !confirm(
                            "卸载仓库的 LFS 设置？",
                            "仅清理此仓库的 LFS 过滤器和相关钩子，不删除历史中的 LFS 文件。",
                            "卸载",
                        ) {
                            return Ok(());
                        }
                        j.args(["uninstall", "--local"])
                    }
                    _ => {
                        if !confirm(
                            "清理 LFS 存储？",
                            "请先运行清理预览。将验证远程副本后删除本地不再使用的对象。",
                            "清理",
                        ) {
                            return Ok(());
                        }
                        j.args(["prune", "--verify-remote"])
                    }
                }
            }
            "flow" => {
                if repo.is_git() && !snap.flow.contains_key("branch.master") {
                    return self.flow_init();
                }
                use gitaa::vcs::flow::{Flow, TYPES, prefix};
                if repo.is_git() {
                    d.choose(
                        "engine",
                        "执行工具",
                        &["系统 Git", "外部 git-flow（使用工具自身配置）"],
                        0,
                    );
                    d.note("外部工具受已安装的版本限制。系统 Git 支持五种分支类型。");
                } else {
                    d.note("使用 hg flow 扩展。操作遵循当前仓库的分支配置。");
                }
                d.choose(
                    "action",
                    "操作",
                    &["初始化 / 修改设置", "开始", "完成", "发布", "跟踪远程", "列出分支", "拉取"],
                    0,
                );
                let active = TYPES
                    .iter()
                    .enumerate()
                    .find_map(|(i, typ)| {
                        let pre = prefix(snap, typ);
                        if pre.is_empty() {
                            return None;
                        }
                        snap.branch.strip_prefix(&pre).map(|tail| (i, tail))
                    })
                    .unwrap_or((0, ""));
                d.choose("type", "类型", &TYPES, active.0);
                d.field("name", "名称或版本", active.1);
                d.field("base", "起点（可选）", "");
                if repo.is_git() {
                    d.note("完成长期维护的 support 分支时，在起点栏指定要合并到的分支。");
                    if !snap.remotes.is_empty() {
                        let remotes =
                            snap.remotes.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>();
                        d.choose(
                            "remote",
                            "系统 Git 远程仓库",
                            &remotes,
                            remotes.iter().position(|n| *n == snap.remote()).unwrap_or(0),
                        );
                    }
                }
                d.tick("keep", "完成后保留工作分支", false);
                d.tick("nottag", "完成 release / hotfix 时不打标签", false);
                if !d.run(label, "执行") {
                    return Ok(());
                }
                let flow = if repo.is_git() {
                    Job::new("git-flow", Vec::<String>::new())
                } else {
                    Job::hg(["flow"])
                };
                let typ = d.choice("type")?;
                let mut j = flow;
                let op = d.idx("action");
                if op != 0 && repo.is_git() && d.idx("engine") == 0 {
                    let remote =
                        if snap.remotes.is_empty() { String::new() } else { d.choice("remote")? };
                    let mut jobs = Flow {
                        family: &typ,
                        name: &d.val("name"),
                        start: &d.val("base"),
                        remote: &remote,
                        keep: d.on("keep"),
                        skip_tag: d.on("nottag"),
                        sign: self.s.sign,
                    }
                    .jobs(snap, op)?;
                    if op == 5 {
                        return self.show_job("工作流分支", jobs.remove(0));
                    }
                    if op == 2 || op == 3 {
                        let title =
                            if op == 2 { "完成工作流？" } else { "发布工作分支？" };
                        let prompt = jobs.iter().map(Job::display).collect::<Vec<_>>().join("\n");
                        if !confirm(
                            title,
                            &format!(
                                "将按顺序执行下列命令。发生冲突时会停在当前步骤，已完成的步骤将保留。\n\n{prompt}"
                            ),
                            "继续",
                        ) {
                            return Ok(());
                        }
                    }
                    return self.guarded_changes("Git Flow", jobs);
                }
                if op == 0 {
                    if repo.is_git() {
                        return self.flow_init();
                    }
                    j = j.arg("init");
                } else {
                    j = j
                        .arg(&typ)
                        .arg(["init", "start", "finish", "publish", "track", "list", "pull"][op]);
                    if op == 2 {
                        if d.on("keep") {
                            j = j.arg("-k")
                        }
                        if d.on("nottag") && matches!(typ.as_str(), "hotfix" | "release") {
                            j = j.arg("-n")
                        }
                        if !confirm(
                            "完成工作流？",
                            "这将合并分支，并按设置创建标签或删除工作分支。",
                            "完成",
                        ) {
                            return Ok(());
                        }
                    }
                    if op == 6 {
                        j = j.arg(operand(snap.remote())?)
                    }
                    if op != 5 {
                        j = j.arg(flow_name(&d.required("name")?)?)
                    }
                    if op == 1 && !d.val("base").is_empty() {
                        j = j.arg(flow_name(&d.val("base"))?)
                    }
                }
                show = op == 5;
                super::branches::message_editor(j)?
            }
            "submodule" => {
                let initial = snap
                    .refs
                    .iter()
                    .find(|it| it.kind == RefKind::Module)
                    .map(|b| b.name.as_str())
                    .unwrap_or("");
                d.choose(
                    "action",
                    "操作",
                    &[
                        "添加",
                        "初始化并更新",
                        "从远程更新",
                        "同步地址",
                        "查看状态",
                        "打开子模块",
                        "取消初始化",
                        "移除子模块",
                        "修改地址",
                    ],
                    0,
                );
                d.field("url", "仓库 URL", "");
                d.field("path", "相对路径", initial);
                d.field("branch", "跟踪分支（可选）", "");
                d.tick("recursive", "递归处理子模块", true);
                if !d.run("子模块", "继续") {
                    return Ok(());
                }
                let path = d.val("path");
                let url = d.val("url");
                let op = d.idx("action");
                if !path.is_empty() {
                    relative(&path)?;
                }
                let mut j = Job::git(["--literal-pathspecs", "submodule"]);
                match op {
                    0 => {
                        super::browser::validate_remote(&url)?;
                        j = j.arg("add");
                        if !d.val("branch").is_empty() {
                            j = j.arg("-b").arg(branch_name(&d.val("branch"))?)
                        }
                        j = j.arg("--").arg(&url);
                        if !path.is_empty() {
                            j = j.arg(path)
                        }
                        j
                    }
                    1..=4 => {
                        j = j.arg(["", "update", "update", "sync", "status"][op]);
                        if matches!(op, 1 | 2) {
                            j = j.arg("--init")
                        }
                        if op == 2 {
                            j = j.arg("--remote")
                        }
                        if d.on("recursive") {
                            j = j.arg("--recursive")
                        }
                        if !path.is_empty() {
                            j = j.arg("--").arg(path)
                        }
                        show = op == 4;
                        j
                    }
                    5 => {
                        let target = repo.root.join(relative(&path)?);
                        if !target.join(".git").exists() {
                            return Err("请先初始化这个子模块。".into());
                        }
                        return self.open(&target);
                    }
                    6 | 7 => {
                        relative(&path)?;
                        if !snap.refs.iter().any(|rf| rf.kind == RefKind::Module && rf.name == path) {
                            return Err("请选择已注册的子模块".into());
                        }
                        if !confirm("移除子模块工作副本？", &path, "继续") {
                            return Ok(());
                        }
                        if op == 6 {
                            j.args(["deinit", "--", &path])
                        } else {
                            Job::git(["--literal-pathspecs", "rm", "--", &path])
                        }
                    }
                    _ => {
                        super::browser::validate_remote(&url)?;
                        j.args(["set-url", "--", relative(&path)?, &url])
                    }
                }
            }
            "subtree" => {
                let initial = snap
                    .refs
                    .iter()
                    .find(|it| it.kind == RefKind::Subtree)
                    .map(|b| b.name.as_str())
                    .unwrap_or("");
                d.choose(
                    "action",
                    "操作",
                    &[
                        "添加",
                        "链接已有子树",
                        "拉取",
                        "推送",
                        "拆分到新分支",
                        "合并本地提交",
                        "取消链接",
                    ],
                    0,
                );
                d.field("prefix", "子目录", initial);
                d.field("remote", "远程名称或 URL", snap.remote());
                d.field("rev", "分支或提交", "main");
                d.tick("squash", "将导入的历史压缩为一次提交", true);
                if !d.run(label, "继续") {
                    return Ok(());
                }
                let prefix = d.required("prefix")?;
                relative(&prefix)?;
                let remote = d.required("remote")?;
                super::browser::validate_remote(&remote)?;
                let rev = d.required("rev")?;
                operand(&rev)?;
                let opt = format!("--prefix={prefix}");
                let key = format!(
                    "gitaa.subtree.{}.path",
                    prefix.as_bytes().iter().map(|b| format!("{b:02x}")).collect::<String>()
                );
                let link = Job::git(["config", "--local", &key, &prefix]);
                let mode = d.idx("action");
                match mode {
                    0 | 2 | 3 => {
                        let mut j = Job::git([
                            "subtree",
                            if mode == 0 {
                                "add"
                            } else if mode == 2 {
                                "pull"
                            } else {
                                "push"
                            },
                            &opt,
                        ]);
                        if d.on("squash") && mode != 3 {
                            j = j.arg("--squash")
                        }
                        if mode == 0 {
                            extra.push(link)
                        }
                        j.args([remote, rev])
                    }
                    1 => {
                        if !repo.root.join(&prefix).is_dir() {
                            return Err("子目录不存在".into());
                        }
                        link
                    }
                    4 => Job::git(["subtree", "split", &opt, "-b", branch_name(&rev)?]),
                    5 => Job::git(["subtree", "merge", &opt, &rev]),
                    _ => Job::git(["config", "--local", "--unset", &key]),
                }
            }
            "worktree" => {
                d.choose(
                    "action",
                    "操作",
                    &[
                        "查看工作树",
                        "添加已有分支",
                        "新建分支并添加",
                        "移除",
                        "锁定",
                        "解锁",
                        "清理无效记录",
                    ],
                    0,
                );
                d.field("dir", "路径", "");
                d.field("branch", "分支名称", "");
                if !d.run(label, "继续") {
                    return Ok(());
                }
                let op = d.idx("action");
                let j = Job::git(["worktree"]);
                if op == 0 {
                    show = true;
                    j.args(["list", "--verbose"])
                } else if op == 6 {
                    if !confirm("清理无效记录？", "将移除不存在的工作树记录。", "清理")
                    {
                        return Ok(());
                    }
                    j.args(["prune", "--verbose"])
                } else {
                    let dir = gitaa::config::expand(&d.required("dir")?);
                    if !dir.is_absolute() {
                        return Err("请输入完整路径".into());
                    }
                    match op {
                        1 => j.arg("add").arg(dir).arg(branch_name(&d.val("branch"))?),
                        2 => j.args(["add", "-b", branch_name(&d.val("branch"))?]).arg(dir),
                        3 => {
                            if !confirm("删除工作树？", &dir.display().to_string(), "删除") {
                                return Ok(());
                            }
                            j.arg("remove").arg(dir)
                        }
                        4 => j.arg("lock").arg(dir),
                        _ => j.arg("unlock").arg(dir),
                    }
                }
            }
            "bisect" => {
                let git = repo.is_git();
                let active = snap.operation == "bisect";
                if !snap.operation.is_empty() && !active {
                    return Err(format!("请先完成或终止 {}。", snap.operation));
                }
                let choices = [
                    "开始二分查找",
                    "标为正常",
                    "标为有问题",
                    "跳过",
                    "查看日志",
                    if git { "结束并返回" } else { "清除查找状态，保留当前修订" },
                ];
                if active {
                    d.note(&format!("当前测试修订   {}", snap.head.get(..12).unwrap_or(&snap.head)));
                    d.choose("action", "操作", &choices[1..], 3);
                } else {
                    d.note("查找过程中会切换工作副本。每次测试后，请将当前修订标记为正常或有问题。");
                    d.choose("action", "操作", &choices[..1], 0);
                    d.field("good", "正常提交", "");
                    d.field("bad", "有问题的提交", if git { "HEAD" } else { "." });
                }
                if !d.run(label, "执行") {
                    return Ok(());
                }
                if active {
                    let op = d.idx("action") + 1;
                    if op < 4 {
                        return self.bisect_step(op);
                    }
                    show = op == 4;
                    match (git, show) {
                        (true, _) => Job::git(["bisect", if show { "log" } else { "reset" }]),
                        (false, true) => Job::hg([
                            "log",
                            "-r",
                            "bisect(good) or bisect(bad) or bisect(skip) or bisect(current)",
                            "-T",
                            r"{rev}:{node|short} {bisect} {desc|firstline}\n",
                        ]),
                        (false, false) => Job::hg(["bisect", "--reset"]),
                    }
                } else {
                    let good = d.required("good")?;
                    let bad = d.required("bad")?;
                    operand(&good)?;
                    operand(&bad)?;
                    if git {
                        Job::git(["bisect", "start", &bad, &good])
                    } else {
                        extra.push(Job::hg(["bisect", "--bad", &bad]));
                        Job::hg(["bisect", "--good", "--noupdate", &good])
                    }
                }
            }
            _ => unreachable!(),
        };
        if show {
            return self.show_job(label, j);
        }
        let mut steps = vec![j];
        steps.extend(extra);
        self.write(label, steps)
    }
    pub(super) fn bisect_step(&mut self, op: usize) -> Result<()> {
        use super::tasks::{Payload, Slot};
        let check = ["good", "bad", "skip"][op - 1];
        let job = if self.repo()?.is_git() {
            Job::git(["bisect", check])
        } else {
            Job::hg(["bisect", &format!("--{check}")])
        };
        let before = (*self.s.snapshot).clone();
        let repo = self.repo()?;
        self.tasks.submit(Slot::Write, "二分查找", self.runner(), move |r| {
            before.verify_destructive_change(&gitaa::vcs::repo::snapshot(r, &repo)?)?;
            let message = r.execute(job)?.message();
            if message.contains("is the first bad commit")
                || message.contains("The first bad revision")
                || message.contains("The first good revision")
            {
                Ok(Payload::Action(message))
            } else {
                Ok(Payload::Written(message))
            }
        })
    }
    fn hg_tools(&mut self) -> Result<()> {
        if self.repo()?.is_git() {
            return Err("请先打开一个 Mercurial 仓库。".into());
        }
        let mut d = Dialog::new(self.pal);
        d.choose(
            "action",
            "操作",
            &[
                "传入更改",
                "传出更改",
                "新建或移动书签",
                "列出搁置",
                "恢复搁置",
                "创建分支",
                "关闭当前分支",
                "移植提交",
                "反做提交",
                "添加和移除",
                "验证仓库",
                "列出分支",
                "管理路径",
                "忘记文件",
                "显示阶段",
                "签署提交",
            ],
            0,
        );
        d.field("name", "名称或说明", "");
        d.field("rev", "修订", &self.revision(""));
        if !d.run("Mercurial", "执行") {
            return Ok(());
        }
        let rev = d.val("rev");
        let name = d.val("name");
        let op = d.idx("action");
        let job = match op {
            0 | 1 => Job::hg([if op == 0 { "incoming" } else { "outgoing" }]).allow(1),
            2 => Job::hg(["bookmark", "-r", operand(&rev)?, "--", operand(&name)?]),
            3 => Job::hg(["shelve", "--list"]),
            4 => Job::hg(["unshelve", "--name", operand(&name)?]),
            5 => return self.branch_action("branch", ""),
            6 => {
                if !confirm("关闭分支？", "这将创建一条关闭当前分支的提交。", "提交")
                {
                    return Ok(());
                }
                Job::hg([
                    "commit",
                    "--close-branch",
                    "-m",
                    if name.is_empty() { "Close branch" } else { &name },
                ])
            }
            7 => Job::hg(["graft", "-r", operand(&rev)?]),
            8 => Job::hg([
                "backout",
                "-r",
                operand(&rev)?,
                "-m",
                if name.is_empty() { "Backout changeset" } else { &name },
            ]),
            9 => Job::hg(["addremove"]),
            10 => Job::hg(["verify"]),
            11 => Job::hg(["branches", "--closed"]),
            12 => return self.sync_action("remotes"),
            13 => return self.file_action("untrack"),
            14 => Job::hg(["phase", "-r", operand(&rev)?]),
            _ => {
                let target = operand(&rev)?;
                let mut sign = Dialog::new(self.pal);
                sign.note(&format!("使用 GnuPG 为修订 {target} 签名。"));
                sign.choose(
                    "scope",
                    "签名保存位置",
                    &["更新并提交 .hgsigs", "仅保存在本机", "更新 .hgsigs，稍后提交"],
                    0,
                );
                sign.field("msg", "提交说明（可选）", &name);
                if !sign.run("签署 Mercurial 修订", "签名") {
                    return Ok(());
                }
                let mut job = gitaa::vcs::hg::gpg(&self.cfg).arg("sign");
                job = match sign.idx("scope") {
                    1 => job.arg("--local"),
                    2 => job.arg("--no-commit"),
                    _ if !sign.val("msg").is_empty() => job.arg("-m").arg(sign.val("msg")),
                    _ => job,
                };
                job.arg(target)
            }
        };
        if matches!(op, 0 | 1 | 3 | 10 | 11 | 14) {
            self.show_job("Mercurial", job)
        } else {
            self.write("Mercurial", vec![job])
        }
    }
}

fn flow_name(name: &str) -> Result<&str> {
    let name = branch_name(name)?;
    if name.chars().any(|c| !c.is_alphanumeric() && !"-._/+".contains(c)) {
        return Err("工作流名称请使用字母、数字、点、斜线、加号、连字符或下划线。".into());
    }
    Ok(name)
}
impl App {
    fn flow_init(&mut self) -> Result<()> {
        let snap = &self.s.snapshot;
        use super::art::{child, line};
        let mut p = self.pal;
        if !p.dark {
            p.bar = 0xf0f0f0;
        }
        let mut d = Dialog::wide(p, 379.);
        let root = d.container();
        d.compact_actions();
        let branches = snap
            .refs
            .iter()
            .filter(|r| r.kind == RefKind::Local)
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>();
        let production = ["main", "master", "production"]
            .into_iter()
            .find(|b| branches.contains(b))
            .unwrap_or(&snap.branch);
        let values = [
            ("branch.master", "生产分支", production),
            ("branch.develop", "开发分支", "develop"),
            ("prefix.feature", "功能分支前缀", "feature/"),
            ("prefix.release", "发布分支前缀", "release/"),
            ("prefix.hotfix", "修复分支前缀", "hotfix/"),
            ("prefix.versiontag", "版本标签前缀", ""),
            ("prefix.support", "支持分支前缀", "support/"),
            ("prefix.bugfix", "缺陷分支前缀", "bugfix/"),
        ];
        let title = child(&root, rect(8., 8., 363., 18.), if p.dark { p.line } else { 0xd4d4d4 }, 0);
        let heading = text(&title, title.bounds(), "初始化仓库的 Git Flow", 11.5, p.fg, true);
        set!(heading,setAlignment:1isize);
        let group = |y: f64, h: f64, label: &str| {
            let b = child(&root, rect(9., y, 361., h), p.bar, 0);
            line(&b, 0., 8., 6., 1., p.line, 0);
            let off = 13. + label.chars().count() as f64 * 11.5;
            line(&b, off, 8., b.w() - off, 1., p.line, 0);
            line(&b, 0., 8., 1., h - 8., p.line, 0);
            line(&b, b.w() - 1., 8., 1., h - 8., p.line, 0);
            line(&b, 0., h - 1., b.w(), 1., p.line, 0);
            text(&b, rect(7., 0., off, 18.), label, 11.5, p.fg, false);
            b
        };
        let top = group(31., 72., "创建或使用以下分支");
        let regular = group(110., 112., "使用以下前缀");
        let extra = group(110., 112., "其他工作流前缀");
        set!(extra,setHidden:true);
        let mut defaults = Vec::new();
        for (i, &(key, label, default)) in values.iter().enumerate() {
            let (group, row) = if i < 2 {
                (&top, i)
            } else if i < 6 {
                (&regular, i - 2)
            } else {
                (&extra, i - 6)
            };
            let y = 21. + row as f64 * 21.;
            let name = text(group, rect(5., y + 1., 107., 18.), label, 11.5, p.fg, false);
            set!(name,setAlignment:2isize);
            let field = new_view!(NSTextField, rect(117., y, 234., 18.));
            field.set_value(snap.flow.get(key).map(String::as_str).unwrap_or(default));
            set!(field,setFont:&*font(11.,false));
            set!(field,setUsesSingleLineMode:true);
            set!(field,setAccessibilityLabel:&*ns(label));
            group.add(&field);
            if i == 2 {
                d.focus(&field)
            }
            d.at(key.into(), field.clone());
            defaults.push((field, default.to_owned()));
        }
        let restore = button(&root, rect(8., 224., 89., 25.), "使用默认值", "dialog.defaults");
        d.at("defaults".into(), restore);
        let toggle = button(&root, rect(100., 224., 92., 25.), "更多前缀…", "dialog.flowMore");
        d.at("more".into(), toggle.clone());
        d.on_change(move |id| match id {
            "defaults" => {
                for (field, value) in &defaults {
                    field.set_value(value)
                }
            }
            "flowMore" => {
                let more: bool = send!(extra, isHidden);
                set!(extra,setHidden:!more);
                set!(regular,setHidden:more);
                let title = if more { "常用前缀" } else { "更多前缀…" };
                set!(toggle,setTitle:&*ns(title));
                set!(toggle,setAccessibilityLabel:&*ns(title));
            }
            _ => {}
        });
        d.cursor(208.);
        if !d.run("初始化 Git Flow", "确定") {
            return Ok(());
        }
        let main = d.required("branch.master")?;
        let development = d.required("branch.develop")?;
        flow_name(&main)?;
        flow_name(&development)?;
        if main == development {
            return Err("生产分支和开发分支必须不同。".into());
        }
        let mut jobs = vec![];
        if snap.head.is_empty() {
            if snap.count(true) > 0 {
                return Err("请先提交已暂存的更改，再初始化工作流。".into());
            }
            if !confirm(
                "建立初始提交？",
                "仓库暂无提交。Git Flow 需要在生产分支上创建一个空提交。",
                "创建空提交",
            ) {
                return Ok(());
            }
            jobs.push(Job::git(["symbolic-ref", "HEAD", &format!("refs/heads/{main}")]));
            jobs.push(Job::git(["commit", "--allow-empty", "--only", "-m", "Initial commit"]));
        } else if !branches.contains(&main.as_str()) {
            jobs.push(Job::git(["branch", "--no-track", &main, "HEAD"]));
        }
        if !branches.contains(&development.as_str()) {
            jobs.push(Job::git(["switch", "--no-track", "-c", &development, &main]));
        }
        for (key, _, _) in values {
            let value = d.val(key);
            if key.starts_with("prefix.") {
                flow_name(&format!("{value}1"))?;
            }
            if snap.flow.get(key) != Some(&value) {
                jobs.push(Job::git(["config", "--local", &format!("gitflow.{key}"), &value]));
            }
        }
        self.write("配置 Git Flow", jobs)
    }
}
