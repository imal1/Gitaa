use super::{
    app::*,
    art::{child, line, panel},
    commands::one,
    dialog::Dialog,
    native::*,
};
use gitaa::{
    Result,
    runner::Job,
    vcs::{
        commands::{branch_name, git_branch, operand, stash},
        repo::{RefKind, Source},
    },
};
use std::path::Path;
fn editor_command(mode: &str) -> Result<String> {
    let app = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok(format!("'{}' {mode}", app.to_string_lossy().replace('\'', "'\\''")))
}
pub fn message_editor(job: Job) -> Result<Job> {
    Ok(job.env("GIT_EDITOR", editor_command("--edit-message")?))
}
impl App {
    pub fn revision(&self, arg: &str) -> String {
        if !arg.is_empty() {
            arg.into()
        } else if self.s.inspecting() {
            self.s
                .selected_commit()
                .map(|c| c.oid)
                .unwrap_or_else(|| if self.git() { "HEAD".into() } else { ".".into() })
        } else if self.git() {
            "HEAD".into()
        } else {
            ".".into()
        }
    }
    pub fn branch_action(&mut self, cmd: &str, arg: &str) -> Result<()> {
        let repo = self.repo()?;
        let git = repo.is_git();
        if repo.bare && !matches!(cmd, "branch" | "tag") {
            return Err("裸仓库没有工作区，请先创建工作树。".into());
        }
        let target = self.revision(arg);
        if git && cmd == "merge" {
            return self.merge_picker(arg, &target);
        }
        let snap = &self.s.snapshot;
        let mut d = Dialog::new(self.pal);
        let branches = snap
            .refs
            .iter()
            .filter(|r| matches!(r.kind, RefKind::Local | RefKind::Remote) && r.name != snap.branch)
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>();
        let current = &snap.branch;
        let mut after = None;
        let action = match cmd {
            "branch" => {
                if git {
                    return self.manage_branches(arg, &target);
                } else {
                    let Some(name) = one("创建 Mercurial 分支", "分支名称", "", self.pal)
                    else {
                        return Ok(());
                    };
                    Job::hg(["branch", operand(&name)?])
                }
            }
            "checkout" => {
                if git {
                    return self.checkout_git(arg, &target);
                }
                d.note(&format!("当前分支   {current}"));
                let mut choices = vec!["自定义分支或提交"];
                choices.extend(branches.iter().copied());
                d.choose("ref", "检出目标", &choices, usize::from(arg.is_empty() && choices.len() > 1));
                d.field("commit", "自定义修订", &target);
                d.tick("clean", "强制检出，丢弃工作区更改", false);
                if !d.run("检出 / 更新", "检出") {
                    return Ok(());
                }
                let dest = if d.idx("ref") == 0 { d.required("commit")? } else { d.choice("ref")? };
                operand(&dest)?;
                let mut j = Job::hg(["update"]);
                if d.on("clean") {
                    if !confirm(
                        "强制检出？",
                        &format!("将更新到 {dest}，本仓库中未提交的更改可能永久丢失。"),
                        "强制检出",
                    ) {
                        return Ok(());
                    }
                    j = j.arg("--clean").arg("--rev").arg(dest);
                    return self.guarded_change("强制检出", j);
                }
                j.arg("--rev").arg(dest)
            }
            "tag" => {
                d.field("name", "标签名称", "");
                d.field("at", "目标提交", &target);
                if git {
                    d.field("message", "注释（可选）", "");
                    d.tick("sign", "创建签名标签", self.cfg.sign);
                    d.tick("replace", "替换已有标签", false);
                    if !snap.remotes.is_empty() {
                        let mut remotes = vec!["仅创建本地标签"];
                        remotes.extend(snap.remotes.iter().map(|(name, _)| name.as_str()));
                        d.choose("publish", "创建后推送到", &remotes, 0);
                    }
                } else {
                    d.tick("local", "仅本地标签", false);
                }
                if !d.run("创建标签", "创建标签") {
                    return Ok(());
                }
                let name = d.required("name")?;
                let at = d.required("at")?;
                operand(&at)?;
                if git {
                    branch_name(&name)?;
                    let mut j = Job::git(["tag"]);
                    if d.on("sign") {
                        j = j.arg("-s")
                    }
                    if !d.val("message").is_empty() || d.on("sign") {
                        j = j.arg("-m").arg(if d.val("message").is_empty() {
                            name.clone()
                        } else {
                            d.val("message")
                        });
                    }
                    if d.on("replace") {
                        if !confirm("替换已有标签？", &name, "替换") {
                            return Ok(());
                        }
                        j = j.arg("--force")
                    }
                    if d.idx("publish") > 0 {
                        let remote = d.choice("publish")?;
                        let full = format!("refs/tags/{name}");
                        after = Some(Job::git([
                            "push",
                            "--",
                            operand(&remote)?,
                            &format!("{full}:{full}"),
                        ]));
                    }
                    j.args(["--", &name, &at])
                } else {
                    let mut j = Job::hg(["tag", "-r", &at]);
                    if d.on("local") {
                        j = j.arg("--local")
                    }
                    j.arg("--").arg(&name)
                }
            }
            "merge" | "rebase" | "interactive" => {
                let merge = cmd == "merge";
                let interactive = cmd == "interactive";
                let mut list = vec!["自定义提交或分支"];
                list.extend(branches.iter().copied());
                let title = match cmd {
                    "merge" => "合并",
                    "interactive" => "交互式变基",
                    _ => "变基",
                };
                d.note(&format!("当前分支   {current}"));
                d.choose(
                    "target",
                    if merge {
                        "合并来源"
                    } else if !git && interactive {
                        "从此修订开始编辑"
                    } else {
                        "变基到"
                    },
                    &list,
                    usize::from(arg.is_empty() && !interactive && list.len() > 1),
                );
                d.field("custom", "自定义修订", &target);
                if git {
                    d.tick("auto", "自动贮藏并恢复工作区", false);
                    d.tick("merges", "保留分支合并结构", false);
                    d.field("onto", "新基底（可选）", "");
                    if interactive {
                        d.tick("root", "从根提交开始（忽略目标修订）", false);
                        d.tick("autosquash", "自动排列 fixup! 和 squash! 提交", false);
                    }
                }
                if !merge {
                    d.note("变基会重写提交历史，已共享的分支需要特别注意。");
                }
                if !d.run(title, title) {
                    return Ok(());
                }
                let dest = if d.on("root") {
                    "HEAD".into()
                } else if d.idx("target") == 0 {
                    d.required("custom")?
                } else {
                    d.choice("target")?
                };
                operand(&dest)?;
                if !git {
                    if merge {
                        Job::hg(["merge", "-r", &dest])
                    } else if !interactive {
                        Job::hg(["--config", "extensions.rebase=", "rebase", "--dest", &dest])
                    } else {
                        Job::hg(["--config", "extensions.histedit=", "histedit", "-r", &dest])
                            .env("HGEDITOR", editor_command("--edit-message")?)
                    }
                } else {
                    let mut j = Job::git(["rebase"]);
                    if d.on("merges") {
                        j = j.arg("--rebase-merges")
                    }
                    if d.on("auto") {
                        j = j.arg("--autostash")
                    }
                    let onto = d.val("onto");
                    if !onto.is_empty() {
                        j = j.args(["--onto", operand(&onto)?]);
                    }
                    if interactive {
                        if d.on("autosquash") {
                            j = j.arg("--autosquash");
                        }
                        j = message_editor(
                            j.arg("-i")
                                .env("GIT_SEQUENCE_EDITOR", editor_command("--edit-rebase")?)
                                .env("GITAA_COMMENT", &snap.comment),
                        )?;
                    }
                    if d.on("root") { j.arg("--root") } else { j.arg(dest) }
                }
            }
            "stash" => {
                d.field("msg", if git { "贮藏说明" } else { "搁置名称" }, "");
                if git {
                    d.choose(
                        "kind",
                        "贮藏内容",
                        &["所有已跟踪更改", "仅已暂存更改", "仅所选文件", "保留暂存区"],
                        if arg == "selected" { 2 } else { 0 },
                    );
                    d.tick(
                        "new",
                        "包含未跟踪文件",
                        arg == "selected"
                            && self.chosen_files("pending", false).iter().any(|f| f.untracked()),
                    );
                }
                if !d.run(if git { "贮藏更改" } else { "搁置更改" }, "确定") {
                    return Ok(());
                }
                if git {
                    let key = if self.s.source == Source::Index { "staged" } else { "pending" };
                    stash(&d.val("msg"), d.idx("kind"), d.on("new"), &self.chosen_files(key, false))?
                } else {
                    let mut j = Job::hg(["shelve"]);
                    if !d.val("msg").is_empty() {
                        j = j.arg("--name").arg(d.val("msg"))
                    }
                    j
                }
            }
            "cherry" | "revert" | "reset" => {
                let label = match cmd {
                    "cherry" => "拣选提交",
                    "revert" => "反向提交",
                    _ => "重置当前分支",
                };
                d.field("target", "目标提交", &target);
                if cmd == "reset" && git {
                    d.choose(
                        "kind",
                        "重置模式",
                        &["Soft · 保留暂存", "Mixed · 保留工作区", "Hard · 丢弃更改"],
                        1,
                    )
                } else if git {
                    d.tick("no", "只应用更改，暂不提交", false);
                    d.field("parent", "合并主线编号（可选）", "");
                    if cmd == "cherry" {
                        d.tick("trace", "记录原始提交 ID", true)
                    }
                }
                if !git && cmd == "revert" {
                    d.field("reason", "反做说明（可选）", "");
                }
                if !d.run(label, "确定") {
                    return Ok(());
                }
                let dest = d.required("target")?;
                operand(&dest)?;
                if git && cmd == "reset" {
                    let mode = ["--soft", "--mixed", "--hard"][d.idx("kind")];
                    if !confirm(
                        "重置分支？",
                        &format!(
                            "将 {current} 重置到 {dest}，模式 {mode}。{}",
                            if mode == "--hard" {
                                "未提交的已跟踪内容将丢失。"
                            } else {
                                ""
                            }
                        ),
                        "重置",
                    ) {
                        return Ok(());
                    }
                    Job::git(["reset", mode, &dest, "--"])
                } else if git {
                    let mut j = if cmd == "cherry" {
                        Job::git(["cherry-pick"])
                    } else {
                        Job::git(["revert", "--no-edit"])
                    };
                    if d.on("no") {
                        j = j.arg("--no-commit")
                    }
                    if d.on("trace") {
                        j = j.arg("-x")
                    }
                    if !d.val("parent").is_empty() {
                        j = j.arg("--mainline").arg(d.val("parent"))
                    }
                    j.arg(dest)
                } else if cmd == "reset" {
                    if !confirm("恢复到指定修订？", "将丢弃本地更改。", "恢复") {
                        return Ok(());
                    }
                    Job::hg(["update", "--clean", "-r", &dest])
                } else if cmd == "cherry" {
                    Job::hg(["graft", "-r", &dest])
                } else {
                    let message = d.val("reason");
                    Job::hg(["backout", "-r", &dest, "-m"]).arg(if message.is_empty() {
                        format!("Backout changeset {dest}")
                    } else {
                        message
                    })
                }
            }
            "continue" | "abort" | "skip" => {
                let op = &snap.operation;
                if op.is_empty() {
                    return Err("当前没有中断的仓库操作。".into());
                }
                if op == "bisect" {
                    if cmd == "continue" {
                        return self.advanced("bisect");
                    }
                    if cmd == "skip" {
                        return self.bisect_step(3);
                    }
                }
                if cmd == "abort"
                    && !confirm("终止仓库操作？", &format!("{op} 的中间结果将被放弃。"), "终止")
                {
                    return Ok(());
                }
                let mut j = if git {
                    if op == "bisect" {
                        Job::git(["bisect", "reset"])
                    } else {
                        message_editor(Job::git([op, &format!("--{cmd}")]))?
                    }
                } else {
                    match (op.as_str(), cmd) {
                        ("merge", "abort") => Job::hg(["merge", "--abort"]),
                        ("bisect", "abort") => Job::hg(["bisect", "--reset"]),
                        ("merge", "continue") => return self.route("prepareCommit"),
                        ("histedit", _) => {
                            Job::hg(["--config", "extensions.histedit=", op, &format!("--{cmd}")])
                        }
                        _ => Job::hg(["--config", "extensions.rebase=", op, &format!("--{cmd}")]),
                    }
                };
                if !git {
                    j = j.env("HGEDITOR", editor_command("--edit-message")?);
                }
                j
            }
            _ => return Err("未知分支操作".into()),
        };
        let title = action.display();
        if cmd == "abort" || cmd == "reset" && (!git || d.idx("kind") == 2) {
            return self.guarded_change(&title, action);
        }
        if !git && (cmd == "interactive" || cmd == "continue" && snap.operation == "histedit") {
            use super::tasks::{Payload, Slot};
            // Mercurial returns 1 for an intentional edit stop as well as a conflict.
            return self.tasks.submit(Slot::Write, title, self.runner(), move |r| {
                let res = r.execute(action.allow(1))?;
                if res.status == 0 {
                    Ok(Payload::Written(res.message()))
                } else if r.dir.join(".hg/histedit-state").exists() {
                    Ok(Payload::Paused(res.message()))
                } else {
                    Err(res.message())
                }
            });
        }
        self.write(&title, std::iter::once(action).chain(after).collect())
    }
}

pub fn edit_git_file(path: &Path, sequence: bool) -> Result<()> {
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
    let app = NSApplication::sharedApplication(mtm());
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
    if path.is_symlink() || !path.is_file() {
        return Err("编辑文件无效".into());
    }
    let content = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let theme = gitaa::config::Config::load().unwrap_or_default().theme;
    let system: Obj = send!(app, effectiveAppearance);
    let appearance: Str = send!(system, name);
    let dark = theme == "dark" || theme == "system" && appearance.to_string().contains("Dark");
    let color_mode = if dark { "NSAppearanceNameDarkAqua" } else { "NSAppearanceNameAqua" };
    let current: Obj =
        unsafe { objc2::msg_send![objc2::class!(NSAppearance),appearanceNamed:&*ns(color_mode)] };
    set!(app,setAppearance:&*current);
    let p = super::art::Palette::new(dark);
    let mut d = Dialog::wide(p, 770.);
    // HGEDITOR also handles commit messages in this process. Only parse the histedit plan.
    let hg_plan = path
        .file_name()
        .and_then(|v| v.to_str())
        .is_some_and(|name| name.starts_with("hg-histedit-") && name.ends_with(".histedit.hg.txt"));
    let result = if sequence || hg_plan {
        let actions = if hg_plan {
            ["pick", "mess", "edit", "fold", "roll", "drop"]
        } else {
            ["pick", "reword", "edit", "squash", "fixup", "drop"]
        };
        let marker = std::env::var("GITAA_COMMENT")
            .ok()
            .filter(|s| !hg_plan && !s.is_empty() && s != "auto")
            .unwrap_or_else(|| "#".into());
        let lines = content
            .lines()
            .map(str::trim)
            .filter(|s| !s.starts_with(&marker) && !s.is_empty())
            .collect::<Vec<_>>();
        if lines.as_slice() == ["noop"] {
            return Ok(());
        }
        let rows = lines
            .iter()
            .map(|line| {
                let (command, entry) = line.split_once(' ')?;
                let verb = if hg_plan {
                    actions.iter().position(|&act| act == command)?
                } else {
                    match command {
                        "pick" | "p" => 0,
                        "reword" | "r" => 1,
                        "edit" | "e" => 2,
                        "squash" | "s" => 3,
                        "fixup" | "f" => 4,
                        "drop" | "d" => 5,
                        _ => return None,
                    }
                };
                let id = entry.split_ascii_whitespace().next()?;
                id.bytes().all(|b| b.is_ascii_hexdigit()).then_some((verb, entry))
            })
            .collect::<Option<Vec<_>>>();
        if rows.is_none() || lines.len() > 256 {
            d.long_text(
                "todo",
                if hg_plan { "Mercurial 历史编辑计划" } else { "Git 变基计划" },
                &content,
                395.,
                true,
            );
            if !d.run("交互式变基", "执行") {
                return Err("已取消".into());
            }
            d.body("todo")
        } else {
            let rows = rows.unwrap_or_default();
            d.note("修改顺序数字可以重新排序。第一条提交不能合并到上一个提交。");
            let host = d.rows(350., 30. * rows.len() as f64);
            for (i, (verb, row)) in rows.iter().enumerate() {
                let y = i as f64 * 30.;
                d.at(
                    format!("order{i}"),
                    input(&host, rect(4., y + 2., 58., 26.), &(i + 1).to_string(), "顺序", "", false),
                );
                d.at(
                    format!("action{i}"),
                    popup(
                        &host,
                        rect(65., y + 1., 175., 27.),
                        &["保留", "修改说明", "暂停编辑", "合并并编辑说明", "合并并丢弃说明", "丢弃"],
                        *verb,
                        "",
                    ),
                );
                text(&host, rect(245., y + 5., 473., 22.), row, 12., p.fg, false).tip(row);
            }
            if !d.run("交互式变基", "开始变基") {
                return Err("已取消".into());
            }
            let mut todo = vec![];
            for (i, (_, row)) in rows.iter().enumerate() {
                let order =
                    d.val(&format!("order{i}")).parse::<usize>().map_err(|_| "顺序需要是数字")?;
                let act = actions[d.idx(&format!("action{i}"))];
                todo.push((order, act, *row));
            }
            todo.sort_by_key(|entry| entry.0);
            if todo.windows(2).any(|rows| rows[0].0 == rows[1].0) {
                return Err("顺序不能重复，请重新编辑。".into());
            }
            if todo
                .iter()
                .find(|(_, act, _)| *act != "drop")
                .is_some_and(|(_, act, _)| matches!(*act, "squash" | "fixup" | "fold" | "roll"))
            {
                return Err("第一条保留的提交不能与上一个提交合并。".into());
            }
            let dropped = todo
                .iter()
                .filter(|(_, act, _)| *act == "drop")
                .map(|(_, _, row)| *row)
                .collect::<Vec<_>>();
            if !dropped.is_empty()
                && !confirm(
                    "从变基中丢弃提交？",
                    &format!(
                        "下列 {} 个提交将被移出当前分支。\n{}",
                        dropped.len(),
                        dropped.into_iter().take(8).collect::<Vec<_>>().join("\n")
                    ),
                    "丢弃提交",
                )
            {
                return Err("已取消".into());
            }
            todo.into_iter().map(|(_, act, row)| format!("{act} {row}\n")).collect::<String>()
        }
    } else {
        d.long_text("content", "编辑提交说明", &content, 335., true);
        if !d.run("提交说明", "保存") {
            return Err("已取消".into());
        }
        d.body("content")
    };
    std::fs::write(path, result).map_err(|e| e.to_string())
}

impl App {
    fn manage_branches(&mut self, arg: &str, target: &str) -> Result<()> {
        let p = self.pal;
        let s = &self.s.snapshot;
        let bare = self.repo()?.bare;
        let mut d = Dialog::wide(p, 600.);
        d.position_actions(rect(406., 180., 102., 24.), rect(513., 180., 70., 24.));
        let root = d.container();
        let bar = child(&root, rect(9., 9., 582., 20.), p.soft, 0);
        let heading = text(&bar, rect(0., 1., 582., 19.), "分支", 12., p.fg, true);
        set!(heading,setAlignment:1isize);
        let tabs = new_view!(NSSegmentedControl, rect(168., 31., 265., 43.));
        set!(tabs,setSegmentCount:2isize);
        for (i, label) in ["创建分支", "删除分支"].into_iter().enumerate() {
            set!(tabs,setLabel:&*ns(label),forSegment:i as isize);
            set!(tabs,setWidth:if i==0{112.0f64}else{137.0f64},forSegment:i as isize);
            let symbol = if i == 0 { "arrow.triangle.branch" } else { "minus.circle.fill" };
            let image: Option<Obj> = unsafe {
                objc2::msg_send![objc2::class!(NSImage),imageWithSystemSymbolName:&*ns(symbol),accessibilityDescription:&*ns(label)]
            };
            if let Some(image) = image {
                set!(tabs,setImage:&*image,forSegment:i as isize)
            }
        }
        set!(tabs,setSelectedSegment:0isize);
        tabs.action("dialog.branchMode");
        root.add(&tabs);
        d.at("branchMode".into(), tabs.clone());
        let border = child(&root, rect(9., 72., 582., 139.), p.line, 0);
        let create = child(&border, rect(1., 1., 580., 137.), p.paper, 0);
        let remove = child(&border, rect(1., 1., 580., 211.), p.paper, 0);
        set!(remove,setHidden:true);
        let label = |y: f64, v: &str| {
            let f = text(&create, rect(4., y, 87., 20.), v, 12., p.fg, false);
            set!(f,setAlignment:2isize);
        };
        label(8., "当前分支");
        text(&create, rect(94., 8., 476., 21.), &s.branch, 12., p.fg, true);
        label(30., "新分支名称");
        let name = input(&create, rect(94., 27., 478., 20.), "", "新分支名称", "", false);
        d.focus(&name);
        d.at("name".into(), name);
        let refs = s
            .refs
            .iter()
            .filter(|r| matches!(r.kind, RefKind::Local | RefKind::Remote))
            .collect::<Vec<_>>();
        let start_ref = refs.iter().find(|r| r.name == arg || r.qualified() == arg);
        let tracking = start_ref.is_some_and(|r| r.kind == RefKind::Remote);
        let initial = if arg.is_empty() {
            String::new()
        } else {
            start_ref.map_or_else(|| target.to_owned(), |r| r.qualified())
        };
        label(62., "起始位置");
        let radio = |y, title: &str, on, cmd: &str| {
            let control =
                button(&create, rect(94., y, if y < 65. { 250. } else { 114. }, 20.), title, cmd);
            set!(control,setButtonType:4usize);
            set!(control,setState:isize::from(on));
            control
        };
        let parent = radio(48., "工作副本的父提交", initial.is_empty(), "dialog.parent");
        let specified = radio(69., "指定提交", !initial.is_empty(), "dialog.specified");
        d.at("parent".into(), parent.clone());
        d.at("specified".into(), specified.clone());
        let other = new_view!(NSComboBox, rect(214., 66., 151., 22.));
        set!(other,setCompletes:true);
        set!(other,setFont:&*font(12.,false));
        set!(other,setAccessibilityLabel:&*ns("指定提交、分支或标签"));
        let mut remote = std::collections::HashSet::new();
        for r in
            s.refs.iter().filter(|r| matches!(r.kind, RefKind::Local | RefKind::Remote | RefKind::Tag))
        {
            set!(other,addItemWithObjectValue:&*ns(&r.qualified()));
            if r.kind == RefKind::Remote {
                remote.insert(r.qualified());
            }
        }
        other.action("dialog.source");
        other.set_value(&initial);
        other.enable(!initial.is_empty());
        create.add(&other);
        d.at("other".into(), other.clone());
        let choose = new_view!(NSPopUpButton, rect(370., 66., 47., 23.));
        set!(choose,setAutoenablesItems:false);
        set!(choose,addItemWithTitle:&*ns("…"));
        let mut commits = vec![];
        for row in self.s.rows.iter() {
            let c = &row.commit;
            let label = format!(
                "{}  {}  ·  {}",
                c.short(),
                c.description.chars().take(72).collect::<String>(),
                c.author
            );
            set!(choose,addItemWithTitle:&*ns(&label));
            commits.push(c.oid.clone());
        }
        set!(choose,setAccessibilityLabel:&*ns("从当前历史页选择提交"));
        choose.tip("从当前历史页选择提交，也可在左侧输入其他版本");
        choose.action("dialog.choose");
        choose.enable(!commits.is_empty());
        create.add(&choose);
        d.at("choose".into(), choose.clone());
        if !bare {
            d.at(
                "switch".into(),
                check(&create, rect(94., 90., 180., 21.), "创建后检出新分支", true, ""),
            );
        }
        let track = check(&create, rect(423., 66., 148., 23.), "设置该分支的上游", tracking, "");
        track.enable(!initial.is_empty());
        d.at("track".into(), track.clone());

        let outer = child(&remove, rect(7., 7., 566., 150.), p.line, 0);
        let sc = scroll(&outer, rect(1., 1., 564., 148.), p.paper, false);
        let list = panel(rect(0., 0., 547., (refs.len() as f64 * 17. + 24.).max(148.)), p.paper);
        set!(sc,setDocumentView:&*list);
        for (x, title) in [(23., "分支"), (356., "最后提交"), (461., "类型")] {
            text(&list, rect(x, 3., 86., 20.), title, 11.5, p.muted, true);
        }
        line(&list, 0., 21., list.w(), 1., p.line, 0);
        for (i, r) in refs.iter().enumerate() {
            let y = 24. + i as f64 * 17.;
            let current = r.kind == RefKind::Local && r.name == s.branch;
            let kind = if current {
                "当前分支"
            } else if r.kind == RefKind::Remote {
                "远程"
            } else {
                "本地"
            };
            if i % 2 == 1 {
                child(&list, rect(0., y, 547., 17.), p.bar, 0);
            }
            let name = check(&list, rect(3., y, 350., 17.), &r.name, false, "");
            name.enable(!current);
            name.tip(&format!("{} · {kind} · {}", r.name, r.oid));
            d.at(format!("delete{i}"), name);
            text(
                &list,
                rect(356., y + 1., 99., 16.),
                r.oid.get(..10).unwrap_or(&r.oid),
                11.5,
                p.muted,
                false,
            );
            text(&list, rect(461., y + 1., 84., 16.), kind, 11.5, p.muted, false);
        }
        d.at(
            "force".into(),
            check(&remove, rect(7., 158., 565., 21.), "强制删除尚未合并的本地分支", false, ""),
        );
        let control = tabs.clone();
        d.on_change(move |event| {
            if event == "branchMode" {
                let selected: isize = send!(control, selectedSegment);
                set!(create,setHidden:selected==1);
                set!(remove,setHidden:selected!=1);
                Dialog::accept_title(&root, if selected == 0 { "创建分支" } else { "删除分支…" });
                let deleting = selected == 1;
                let h = if deleting { 299. } else { 225. };
                let panel: Option<Obj> = send!(root, window);
                if let Some(panel) = panel {
                    set!(panel,setContentSize:size(600.,h))
                }
                root.set_frame(rect(0., 0., 600., h));
                border.set_frame(rect(9., 72., 582., h - 86.));
                let ok: Option<Obj> = send!(root,viewWithTag:907isize);
                let cancel: Option<Obj> = send!(root,viewWithTag:908isize);
                if let Some(ok) = ok {
                    ok.set_frame(if deleting {
                        rect(394., 254., 114., 24.)
                    } else {
                        rect(406., 180., 102., 24.)
                    });
                }
                if let Some(cancel) = cancel {
                    cancel.set_frame(rect(513., h - 45., 70., 24.));
                }
            } else if matches!(event, "source" | "choose" | "parent" | "specified") {
                let custom = event != "parent";
                set!(parent,setState:isize::from(!custom));
                set!(specified,setState:isize::from(custom));
                other.enable(custom);
                track.enable(custom);
                if event == "choose"
                    && let Some(oid) = choose.picked().checked_sub(1).and_then(|idx| commits.get(idx))
                {
                    other.set_value(oid);
                    set!(choose,selectItemAtIndex:0isize);
                }
                set!(track,setState:isize::from(custom&&remote.contains(&other.value())));
            }
        });
        d.cursor(176.);
        if !d.run("创建分支 / 删除分支", "创建分支") {
            return Ok(());
        }
        let page: isize = send!(tabs, selectedSegment);
        if page == 1 {
            let selection = refs
                .into_iter()
                .enumerate()
                .filter(|(i, _)| d.on(&format!("delete{i}")))
                .map(|(_, r)| r.clone())
                .collect();
            return self.remove_branches(selection, d.on("force"));
        }
        let start = if d.on("specified") {
            d.required("other")?
        } else if s.head.is_empty() {
            String::new()
        } else {
            "HEAD".into()
        };
        let job = git_branch(
            &d.required("name")?,
            &start,
            !bare && d.on("switch"),
            d.on("specified") && d.on("track"),
        )?;
        self.write("创建分支", vec![job])
    }
    fn remove_branches(&mut self, refs: Vec<gitaa::vcs::repo::Reference>, force: bool) -> Result<()> {
        use super::tasks::{Payload, Slot, sequence};
        if refs.is_empty() {
            return Err("请先选择要删除的分支".into());
        }
        let mut message = format!("将删除 {} 个分支。", refs.len());
        let mut local = vec![];
        let mut jobs = vec![];
        for rf in &refs {
            if rf.kind == RefKind::Local {
                if rf.name == self.s.snapshot.branch {
                    return Err("无法删除当前分支".into());
                }
                local.push(branch_name(&rf.name)?);
            } else {
                jobs.push(self.remote_delete_job(rf)?);
            }
            message.push_str(&format!(
                "\n{}   {}   {}",
                if rf.kind == RefKind::Local { "本地" } else { "远程" },
                rf.name,
                rf.oid.get(..10).unwrap_or("")
            ));
        }
        if !jobs.is_empty() {
            message.insert_str(0, "远程分支会从服务器删除，影响其他协作者。\n");
        }
        if !local.is_empty() {
            if force {
                message.insert_str(0, "强制删除可能使未合并的提交失去引用。\n");
            }
            jobs.push(Job::git(["branch", if force { "-D" } else { "-d" }, "--"]).args(local));
        }
        if !confirm("确认删除所选分支？", &message, "删除分支") {
            return Ok(());
        }
        self.tasks.submit(Slot::Write, "删除分支", self.runner(), move |r| {
            for rf in refs {
                let now = r.text(Job::git(["rev-parse", "--verify", &rf.qualified()]))?;
                if now != rf.oid {
                    return Err(format!("{} 已移动，请刷新后重试。", rf.name));
                }
            }
            sequence(r, jobs).map(Payload::Written)
        })
    }
    pub(super) fn remote_delete_job(&self, rf: &gitaa::vcs::repo::Reference) -> Result<Job> {
        let name = &rf.name;
        let remote = self
            .s
            .snapshot
            .remotes
            .iter()
            .map(|(n, _)| n.as_str())
            .filter(|n| name.starts_with(&format!("{n}/")))
            .max_by_key(|n| n.len())
            .ok_or("找不到远程仓库")?;
        let branch = branch_name(&name[remote.len() + 1..])?;
        if !gitaa::vcs::repo::valid_oid(&rf.oid) {
            return Err("请先抓取远程分支".into());
        }
        let full = format!("refs/heads/{branch}");
        Ok(Job::git([
            "push",
            "--porcelain",
            &format!("--force-with-lease={full}:{}", rf.oid),
            "--delete",
            "--",
            operand(remote)?,
            &full,
        ]))
    }
}

impl App {
    fn guarded_change(&mut self, title: &str, job: Job) -> Result<()> {
        self.guarded_changes(title, vec![job])
    }
    pub fn guarded_changes(&mut self, title: &str, jobs: Vec<Job>) -> Result<()> {
        use super::tasks::{Payload, Slot, sequence};
        let repo = self.repo()?;
        let before = (*self.s.snapshot).clone();
        self.needs_redraw = true;
        self.tasks.submit(Slot::Write, title, self.runner(), move |runner| {
            let now = gitaa::vcs::repo::snapshot(runner, &repo)?;
            before.verify_destructive_change(&now)?;
            sequence(runner, jobs).map(Payload::Written)
        })
    }
    pub fn checkout_git(&mut self, arg: &str, target: &str) -> Result<()> {
        let s = &self.s.snapshot;
        let p = self.pal;
        let refs = s
            .refs
            .iter()
            .filter(|r| {
                matches!(r.kind, RefKind::Remote | RefKind::Tag)
                    || r.kind == RefKind::Local && (arg.is_empty() || r.name != s.branch)
            })
            .collect::<Vec<_>>();
        let mut labels = vec!["指定提交、分支或标签".to_string()];
        let mut defaults = vec![None];
        for rf in &refs {
            let kind = match rf.kind {
                RefKind::Local => "本地分支",
                RefKind::Tag => "标签",
                _ => "远程分支",
            };
            labels.push(format!("{kind}    {}", rf.name));
            let name = if rf.kind == RefKind::Remote {
                let matched = s
                    .refs
                    .iter()
                    .find(|local| local.kind == RefKind::Local && local.upstream == rf.name);
                let tail = s.remote_ref(&rf.name).map_or(rf.name.as_str(), |(_, tail)| tail);
                Some(matched.map_or_else(
                    || {
                        if s.at(RefKind::Local, tail).is_some() {
                            format!("{tail}-remote")
                        } else {
                            tail.to_owned()
                        }
                    },
                    |r| r.name.clone(),
                ))
            } else {
                None
            };
            defaults.push(name);
        }
        let (d, create) = if arg.is_empty() {
            let Some(choice) = self.checkout_picker(target, &refs, defaults)? else { return Ok(()) };
            choice
        } else {
            let mut d = Dialog::wide(p, 512.);
            let root = d.container();
            d.compact_actions();
            let mut initial = 0;
            if let Some(i) = refs.iter().position(|r| r.qualified() == arg) {
                initial = i + 1
            }
            text(&root, rect(10., 10., 102., 22.), "当前分支", 12., p.fg, false);
            text(&root, rect(116., 10., 384., 22.), &s.branch, 12., p.fg, true);
            text(&root, rect(10., 38., 102., 22.), "检出目标", 12., p.fg, false);
            let pick = popup(
                &root,
                rect(113., 33., 391., 26.),
                &labels.iter().map(String::as_str).collect::<Vec<_>>(),
                initial,
                "dialog.checkout",
            );
            set!(pick,setAccessibilityLabel:&*ns("检出目标"));
            d.at("ref".into(), pick.clone());
            text(&root, rect(10., 69., 102., 22.), "指定修订", 12., p.fg, false);
            let revision =
                input(&root, rect(116., 63., 383., 25.), target, "提交 ID、分支或标签", "", false);
            revision.enable(initial == 0);
            d.at("commit".into(), revision.clone());
            let tracking = check(
                &root,
                rect(10., 96., 485., 23.),
                "使用本地分支跟踪远程分支（取消勾选将分离 HEAD）",
                defaults[initial].is_some(),
                "dialog.checkoutTrack",
            );
            tracking.enable(defaults[initial].is_some());
            d.at("tracking".into(), tracking.clone());
            text(&root, rect(10., 130., 102., 22.), "本地分支", 12., p.fg, false);
            let local = input(
                &root,
                rect(116., 124., 383., 25.),
                defaults[initial].as_deref().unwrap_or(""),
                "本地分支名称",
                "",
                false,
            );
            local.enable(tracking.on());
            d.at("local".into(), local.clone());
            line(&root, 10., 158., 492., 1., p.line, 0);
            d.cursor(164.);
            d.tick("clean", "强制检出，丢弃工作区和暂存区的更改", false);
            if s.refs.iter().any(|r| r.kind == RefKind::Module) {
                d.tick("modules", "同时检出所有已激活的子模块", false);
            }
            d.on_change(move |id| {
                if id == "checkout" {
                    let idx = pick.picked();
                    let name = defaults.get(idx).and_then(Option::as_deref);
                    let window: Option<Obj> = send!(pick, window);
                    let target: Option<Str> = send!(pick, titleOfSelectedItem);
                    if let (Some(window), Some(target)) = (window, target) {
                        set!(window,setTitle:&*ns(&format!("检出 · {target}")));
                    }
                    revision.enable(idx == 0);
                    tracking.enable(name.is_some());
                    set!(tracking,setState:isize::from(name.is_some()));
                    local.set_value(name.unwrap_or(""));
                }
                local.enable(tracking.on());
            });
            let title = match refs.get(initial.wrapping_sub(1)) {
                Some(r) if r.kind == RefKind::Remote => format!("检出远程分支「{}」", r.name),
                _ => "检出 / 更新".into(),
            };
            if !d.run(&title, "检出") {
                return Ok(());
            }
            (d, false)
        };
        let remote = refs.get(d.idx("ref").wrapping_sub(1)).copied().filter(|r| {
            !arg.is_empty() || d.val("commit") == r.name || d.val("commit") == r.qualified()
        });
        let recurse = if d.on("modules") { "--recurse-submodules" } else { "--no-recurse-submodules" };
        let mut cmd =
            Job::git([if remote.is_some() || create { "switch" } else { "checkout" }, recurse]);
        let force = d.on("clean");
        if force {
            cmd = cmd.arg("--force")
        }
        let dest = if create {
            let new = d.required("local")?;
            branch_name(&new)?;
            if s.at(RefKind::Local, &new).is_some() {
                return Err(format!("已存在同名分支 {new}，请修改新分支名称。"));
            }
            let start = match remote {
                Some(rf) => rf.qualified(),
                None => d.required("commit")?,
            };
            let track = if d.on("tracking") { "--track" } else { "--no-track" };
            cmd = cmd.args([track, "--create", &new, operand(&start)?]);
            format!("新分支 {new}（基于 {start}）")
        } else if let Some(rf) = remote {
            let label = rf.name.clone();
            if rf.kind == RefKind::Local {
                cmd = cmd.args(["--", &rf.name]);
            } else if rf.kind == RefKind::Remote && d.on("tracking") {
                let local = d.required("local")?;
                branch_name(&local)?;
                if let Some(existing) = s.at(RefKind::Local, &local) {
                    if existing.upstream != rf.name {
                        return Err(format!(
                            "已有同名分支 {local}。请选择新名称，或从侧栏修改跟踪设置。"
                        ));
                    }
                    cmd = cmd.args(["--", &local]);
                } else {
                    cmd = cmd.args(["--track", "--create", &local, &rf.qualified()]);
                }
            } else {
                cmd = cmd.args(["--detach", "--", &rf.qualified()]);
            }
            label
        } else {
            let dest = d.required("commit")?;
            cmd = cmd.arg(operand(&dest)?).arg("--");
            dest
        };
        if force {
            let scope = if d.on("modules") { "本仓库和已激活的子模块" } else { "本仓库" };
            let warning = format!(
                "检出 {dest}。{scope}中未提交的更改和妨碍写入的未跟踪文件可能永久丢失。\n工作区和暂存区涉及 {} 个文件。",
                s.files.len()
            );
            if !confirm("强制检出？", &warning, "强制检出") {
                return Ok(());
            }
            return self.guarded_change("强制检出", cmd);
        }
        self.write("检出", vec![cmd])
    }
}
