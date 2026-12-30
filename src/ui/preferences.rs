use super::{
    app::App,
    dialog::Dialog,
    menu,
    native::*,
    tasks::{Payload, Slot},
};
use gitaa::{
    Result,
    config::{Config, CustomAction, IconPlacement, MenuBarScope, expand},
    runner::{Job, search_path},
};
use std::{
    ffi::OsString,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

const ICON_PLACEMENTS: [IconPlacement; 3] =
    [IconPlacement::Both, IconPlacement::MenuBar, IconPlacement::Dock];

const TOOLS: [(&str, &str, &str, &str); 9] = [
    ("git", "Git", "--version", "https://git-scm.com/downloads/mac"),
    ("hg", "Mercurial", "--version", "https://www.mercurial-scm.org/downloads"),
    ("git-lfs", "Git LFS", "version", "https://git-lfs.com/"),
    ("getopt", "GNU getopt", "--version", "https://formulae.brew.sh/formula/gnu-getopt"),
    ("git-flow", "Git Flow", "version", "https://formulae.brew.sh/formula/git-flow"),
    ("gpg", "GnuPG", "--version", "https://gnupg.org/download/"),
    ("ssh", "SSH", "-V", "https://www.openssh.com/"),
    ("git-subtree", "Git Subtree", "-h", "https://git-scm.com/downloads/mac"),
    ("gh", "GitHub CLI", "--version", "https://cli.github.com/"),
];

const DIFF_PRESETS: [(&str, &str); 6] = [
    ("opendiff", "FileMerge（opendiff，默认）"),
    ("vscode", "Visual Studio Code（code）"),
    ("bc", "Beyond Compare（bcomp）"),
    ("meld", "Meld（meld）"),
    ("kdiff3", "KDiff3（kdiff3）"),
    ("p4merge", "P4Merge（p4merge）"),
];

pub(super) fn diff_label(value: &str) -> String {
    let name = gitaa::vcs::commands::diff_program(true, value);
    DIFF_PRESETS
        .iter()
        .find(|(key, _)| *key == name)
        .map(|(_, label)| label.split('（').next().unwrap_or(label).to_string())
        .unwrap_or_else(|| {
            Path::new(name).file_name().unwrap_or_default().to_string_lossy().into_owned()
        })
}

fn diff_controls(d: &mut Dialog, cfg: &Config) -> impl Fn(&str) + 'static + use<> {
    let mut items: Vec<_> = DIFF_PRESETS.iter().map(|(_, label)| *label).collect();
    let custom = items.len();
    items.push("自定义工具名或可执行文件…");
    let value = gitaa::vcs::commands::diff_program(true, &cfg.diff_tool);
    let selected = DIFF_PRESETS.iter().position(|(key, _)| *key == value).unwrap_or(custom);
    d.choose("diffChoice", "外部差异工具", &items, selected);
    d.field("diff", "自定义工具", if selected == custom { value } else { "" });
    let field = d.control("diff");
    let menu = d.control("diffChoice");
    menu.action("dialog.diffChoice");
    let frame: Rect = send!(field, frame);
    let x = frame.origin.x;
    let y = frame.origin.y;
    let width = frame.size.width;
    field.set_frame(rect(x, y, width - 82., 26.));
    set!(field,setPlaceholderString:&*ns("Git 工具名或可执行文件的完整路径"));
    let pick =
        button(&d.container(), rect(x + width - 78., y, 79., 26.), "选择…", "dialog.pickDiffTool");
    d.note("可执行文件依次接收旧、新文件路径。Git 工具名使用已有的 difftool 配置。");
    d.field("merge", "Git 合并工具名称", &cfg.merge_tool);
    set!(d.control("merge"),setPlaceholderString:&*ns("FileMerge（opendiff）"));
    let toggle = move |event: &str| {
        let editing = menu.picked() == custom;
        field.enable(editing);
        pick.enable(editing);
        if editing
            && event == "pickDiffTool"
            && let Some(path) = choose_path("选择差异工具", false, false, "")
        {
            field.set_value(&path.to_string_lossy());
        }
    };
    toggle("");
    toggle
}

fn selected_diff_tool(d: &Dialog, previous: &str) -> Result<String> {
    if let Some((key, _)) = DIFF_PRESETS.get(d.idx("diffChoice")) {
        return Ok(if *key == "opendiff" && previous != "opendiff" {
            String::new()
        } else {
            key.to_string()
        });
    }
    let value = d.val("diff");
    if value == previous && !value.is_empty() {
        return Ok(value);
    }
    if value.contains('/') {
        let path = expand(&value);
        if !path.is_absolute() || !binary(&path) {
            return Err("外部差异工具路径无效，请选择可执行文件。".into());
        }
        return Ok(path.display().to_string());
    }
    if value.is_empty()
        || value.starts_with('-')
        || !value.chars().all(|c| c.is_alphanumeric() || "-._+".contains(c))
    {
        return Err("请填写 Git 差异工具名称或可执行文件的完整路径，请勿输入命令或参数。".into());
    }
    Ok(value)
}

pub(super) fn check_diff_program(cfg: &Config, git: bool) -> Result<()> {
    let file = gitaa::vcs::commands::diff_program(git, &cfg.diff_tool);
    // Git can resolve a configured name without a same-named executable.
    if (!git || Path::new(file).is_absolute()) && executable(cfg, file).is_none() {
        return Err(format!("找不到外部差异工具「{file}」。请在「设置 → 差异与合并」重新选择。"));
    }
    Ok(())
}

fn binary(p: &Path) -> bool {
    p.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}
fn executable(config: &Config, name: &str) -> Option<PathBuf> {
    let p = config.tool(name);
    if p.is_absolute() {
        return binary(&p).then_some(p);
    }
    std::env::split_paths(&search_path(config)).map(|d| d.join(&p)).find(|p| binary(p))
}
// GnuPG's machine-readable listing uses uppercase S for a usable signing
// capability of the primary key or one of its subkeys. Keep only the primary
// fingerprint. There is no need to export any key material to the application.
fn signing_keys(listing: &str) -> Vec<(String, String)> {
    let mut keys = vec![];
    let mut signing = false;
    let mut primary = false;
    for row in listing.lines() {
        let fields: Vec<_> = row.split(':').collect();
        let col = |i| fields.get(i).copied().unwrap_or("");
        match col(0) {
            "sec" => {
                signing = col(11).contains('S')
                    && !col(11).contains('D')
                    && !matches!(col(1), "r" | "e" | "d" | "i");
                primary = false;
            }
            "fpr" if signing => {
                signing = false;
                if gitaa::vcs::repo::valid_oid(col(9)) {
                    keys.push((col(9).to_string(), String::new()));
                    primary = true;
                }
            }
            "uid" if primary && !matches!(col(1), "r" | "e" | "i") => {
                if let Some((_, name)) = keys.last_mut() {
                    *name = col(9).replace("\\x3a", ":").replace("\\x3A", ":");
                }
                primary = false;
            }
            "pub" | "ssb" | "sub" => {
                primary = false;
                signing = false;
            }
            _ => {}
        }
    }
    keys
}

fn row(items: &[&str], value: &str) -> usize {
    items.iter().position(|s| *s == value).unwrap_or_default()
}
impl App {
    fn settings_dialog(&mut self, cmd: &str, arg: &str) -> Result<Option<(Dialog, String)>> {
        use std::{cell::RefCell, rc::Rc};
        let cfg = &self.cfg;
        let p = self.pal;
        let w = 678.;
        let mut d = Dialog::wide(p, w);
        let host = d.container();
        let labels = ["通用", "文件与历史", "差异与合并", "外部工具", "Git 与服务"];
        let initial = match (cmd, arg) {
            ("tools", _) => 3,
            (_, "diff") => 2,
            _ => 0,
        };
        let tabs = new_view!(NSSegmentedControl, rect(14., 12., w - 28., 28.));
        set!(tabs,setSegmentCount:labels.len() as isize);
        set!(tabs,setTrackingMode:0usize);
        set!(tabs,setSegmentDistribution:1isize);
        for (i, label) in labels.iter().enumerate() {
            set!(tabs,setLabel:&*ns(label),forSegment:i as isize);
        }
        set!(tabs,setSelectedSegment:initial as isize);
        set!(tabs,setAccessibilityLabel:&*ns("设置类别"));
        tabs.action("dialog.section");
        host.add(&tabs);
        d.at("section".into(), tabs.clone());
        d.focus(&tabs);

        let top = 52.;
        let panes = labels.map(|_| super::art::panel(rect(0., top, w, 500.), p.bar));
        let general = d.pane(panes[0].clone(), 0., |d| {
            d.heading("外观与仓库");
            d.choose(
                "theme",
                "外观",
                &["跟随系统", "浅色", "深色"],
                row(&["system", "light", "dark"], &cfg.theme),
            );
            d.choose(
                "material",
                "液态玻璃",
                &["标准", "透亮", "降低透明度"],
                row(&["standard", "clear", "solid"], &cfg.material),
            );
            d.choose(
                "bookmarkSort",
                "书签排列",
                &["按名称排序", "最近使用", "自定义顺序"],
                cfg.bookmark_sort.min(2),
            );
            d.tick("sidebar", "显示仓库侧边栏", !cfg.splits.contains_key("hide-sidebar"));
            d.tick("open", "完成克隆后打开仓库", cfg.open_after_clone);
            d.heading("菜单栏与程序坞");
            d.choose(
                "iconPlacement",
                "图标显示位置",
                &["菜单栏和程序坞", "仅在菜单栏显示", "仅在程序坞显示"],
                ICON_PLACEMENTS.iter().position(|&v| v == cfg.icon_placement).unwrap_or_default(),
            );
            d.choose(
                "menuBarScope",
                "菜单栏状态范围",
                &["全部已打开的仓库", "当前仓库"],
                usize::from(cfg.menu_bar_scope == MenuBarScope::Current),
            );
            d.tick("menuBarSummary", "在菜单栏图标旁显示简要状态", cfg.menu_bar_summary);
            d.note("显示菜单栏图标时，关闭窗口后 Gitaa 仍会运行。点按图标可重新打开窗口或退出。");
            d.heading("软件更新");
            d.tick("checkUpdates", "启动时自动检查 GitHub 新版本", cfg.check_updates);
            d.tick("ghUpdates", "私有发布源需要登录时，使用本机 GitHub CLI（gh）", cfg.use_gh_updates);
            if !cfg.skipped_version.is_empty() {
                d.tick("resetSkip", &format!("恢复提醒已跳过的版本 {}", cfg.skipped_version), false);
            }
            d.heading("隐私与信任");
            d.tick("gravatar", "从 Gravatar 获取头像（会发送作者邮箱的 SHA-256 摘要）", cfg.gravatar);
            d.tick("trust", "首次打开时确认是否信任仓库的配置和钩子", cfg.confirm_trust);
            d.tick("resetTrust", "清除已保存的信任记录", false);
        });
        let files = d.pane(panes[1].clone(), 0., |d| {
            d.heading("工作区");
            d.choose(
                "double",
                "双击更改的文件",
                &["暂存或取消暂存", "在编辑器中打开"],
                usize::from(cfg.file_double_click == "open"),
            );
            d.choose(
                "staging",
                "暂存视图",
                &["上下分栏", "单列表，勾选文件", "根据文件数调整分栏高度"],
                cfg.staging_mode.min(2),
            );
            d.tick("tree", "以树状结构显示更改的文件", cfg.tree);
            d.heading("提交历史与侧边栏");
            d.tick("remote", "历史中包含远程分支", cfg.remote_branches);
            d.tick("date", "优先按日期排序", cfg.sort_date);
            d.tick("showTags", "在提交图中显示标签名称", cfg.show_tag_labels);
            d.tick("tagOrder", "按版本号降序排列标签", cfg.tags_descending);
            d.tick("collapsed", "初始时折叠分支列表", cfg.collapse_branches);
            button(
                &d.container(),
                rect(w - 167., 157., 152., 26.),
                "历史记录列宽…",
                "dialog.columnSettings",
            );
            d.heading("当前仓库");
            d.choose("fileFilter", "工作区文件筛选", &super::files::STATUS_FILTERS, self.s.file_filter);
            d.choose("fileSort", "历史文件排序", &super::files::FILE_SORTS, self.s.sort);
            d.control("fileFilter").enable(self.repo.as_ref().is_some_and(|r| !r.bare));
            d.control("fileSort").enable(self.repo.is_some());
            d.note("筛选和排序与文件列表同步，按仓库分别记忆。历史记录列宽单独保存。");
        });
        let mut diff_change = None;
        let diff = d.pane(panes[2].clone(), 0., |d| {
            d.heading("内置差异视图");
            d.choose("diffMode", "差异显示", &["统一差异", "左右对照"], usize::from(cfg.side_by_side));
            d.field("lines", "上下文行数", &cfg.context.to_string());
            d.field("font", "差异字体大小", &cfg.font_size.to_string());
            d.tick("spaces", "比较时忽略空白更改", cfg.ignore_spaces);
            d.tick("whitespace", "标记空格和制表符", cfg.visible_spaces);
            d.tick("wrap", "长行自动换行", cfg.wrap_diff);
            d.heading("外部比较与冲突解决");
            diff_change = Some(diff_controls(d, cfg));
        });
        let diff_change = diff_change.unwrap();
        let tools = d.pane(panes[3].clone(), 0., |d| {
            d.heading("可执行文件路径");
            d.note("留空使用系统或 Homebrew 工具。可从访达拖入完整路径。");
            for (name, title, _, _) in TOOLS {
                d.field(name, title, cfg.paths.get(name).map_or("", String::as_str));
            }
            d.heading("外部应用");
            d.field("terminal", "终端应用名称", &cfg.terminal);
            d.field("edit", "默认编辑器", &cfg.editor);
            set!(d.control("edit"),setPlaceholderString:&*ns("系统默认编辑器"));
            d.tick("test", "保存后运行工具诊断", cmd == "tools");
            button(
                &d.container(),
                rect(w - 197., 460., 182., 27.),
                "配置外部差异工具…",
                "dialog.goDiff",
            );
        });
        let services = d.pane(panes[4].clone(), 0., |d| {
            d.heading("抓取与提交");
            d.field("fetch", "自动抓取间隔（分）", &cfg.auto_fetch_minutes.to_string());
            d.note("设为 0 可关闭自动抓取。只会在当前仓库空闲时抓取。");
            d.tick("sign", "默认对提交签名", cfg.sign);
            d.tick("allTags", "默认抓取所有标签", cfg.fetch_tags);
            d.tick("tags", "默认请求强制更新标签（操作前再次确认）", cfg.force_fetch_tags);
            d.heading("账户与服务");
            d.note("这些设置在各自窗口单独保存。返回时保留当前窗口中的修改。");
            let buttons = |y, items: [(&str, &str); 3]| {
                let bw = (w - 36.) / 3.;
                for (i, (title, key)) in items.iter().enumerate() {
                    let b = button(
                        &panes[4],
                        rect(14. + i as f64 * (bw + 4.), y, bw, 28.),
                        title,
                        &format!("dialog.{key}"),
                    );
                    if matches!(*key, "repoSettings" | "signingKey") {
                        b.enable(self.enabled(key));
                    }
                }
            };
            buttons(
                228.,
                [("托管账户…", "accounts"), ("网络设置…", "networkSettings"), ("SSH 密钥…", "ssh")],
            );
            buttons(
                264.,
                [
                    ("AI 生成…", "aiSettings"),
                    ("自定义操作…", "custom"),
                    ("工具安装指南…", "installGuide"),
                ],
            );
            d.cursor(308.);
            d.heading("保存当前设置后打开");
            d.note("Git 全局设置影响本机所有仓库。仓库设置和签名密钥仅作用于当前仓库。");
            buttons(
                365.,
                [
                    ("Git 全局设置…", "globalGit"),
                    ("仓库设置…", "repoSettings"),
                    ("签名密钥…", "signingKey"),
                ],
            );
            d.cursor(401.);
            if let Some(repo) = &self.repo {
                d.note(&format!("当前仓库    {}", repo.root.display()));
            } else {
                d.note("打开仓库后即可配置仓库选项。");
            }
        });
        let height = general.max(files).max(diff).max(tools).max(services) + 7.;
        for (i, pane) in panes.iter().enumerate() {
            pane.set_frame(rect(0., top, w, height));
            set!(pane,setHidden:i!=initial);
            host.add(pane);
        }
        d.cursor(top + height);
        if self.repo.is_some() {
            button(
                &host,
                rect(14., top + height + 10., 185., 28.),
                "保存并打开仓库设置…",
                "dialog.repoSettings",
            )
            .enable(self.enabled("repoSettings"));
        }
        let placement = d.control("iconPlacement");
        let scope = d.control("menuBarScope");
        let summary = d.control("menuBarSummary");
        placement.action("dialog.iconPlacement");
        scope.tip("概览按已打开的仓库标签统计。点按菜单中的仓库可切换标签。");
        summary
            .tip("概览显示有改动的仓库数。单个仓库显示分支和改动文件数。↑ 领先提交数，↓ 落后提交数。");
        scope.enable(cfg.icon_placement != IconPlacement::Dock);
        summary.enable(cfg.icon_placement != IconPlacement::Dock);
        let handle = Rc::new(move |event: &str| {
            if event == "iconPlacement" {
                let enabled = ICON_PLACEMENTS[placement.picked()] != IconPlacement::Dock;
                scope.enable(enabled);
                summary.enable(enabled);
                return;
            }
            if event == "goDiff" {
                set!(tabs,setSelectedSegment:2isize);
            }
            if matches!(event, "section" | "goDiff") {
                let selected = tabs.picked();
                for (i, pane) in panes.iter().enumerate() {
                    set!(pane,setHidden:i!=selected);
                }
            } else {
                diff_change(event);
            }
        });
        let title = if cmd == "tools" { "Gitaa 设置 · 外部工具" } else { "Gitaa 设置" };
        loop {
            let requested = Rc::new(RefCell::new(String::new()));
            let action = requested.clone();
            let handle = handle.clone();
            d.on_change(move |event| match event {
                "aiSettings" | "networkSettings" | "accounts" | "ssh" | "custom" | "columnSettings"
                | "installGuide" | "globalGit" | "repoSettings" | "signingKey" => {
                    *action.borrow_mut() = event.into();
                    super::dialog::respond("modal.cancel");
                }
                _ => handle(event),
            });
            let save = d.run(title, "保存");
            let command = requested.take();
            match command.as_str() {
                "" if !save => return Ok(None),
                "" | "globalGit" | "repoSettings" | "signingKey" => return Ok(Some((d, command))),
                "aiSettings" => self.ai_settings()?,
                _ => self.route(&command)?,
            }
        }
    }

    pub fn preferences(&mut self, cmd: &str, arg: &str) -> Result<()> {
        let follow_up;
        match cmd {
            "signingKey" => {
                if !self.enabled(cmd) {
                    return Err("请打开一个可写的 Git 工作副本。".into());
                }
                if executable(&self.cfg, "gpg").is_none() {
                    return Err("未找到 GnuPG，请在 Gitaa → 外部工具中指定 gpg。".into());
                }
                return self.tasks.submit(
                    Slot::Other,
                    "读取 OpenPGP 签名密钥",
                    self.runner(),
                    |r| {
                        let list = r.text(
                            Job::new(
                                "gpg",
                                [
                                    "--batch",
                                    "--no-auto-check-trustdb",
                                    "--with-colons",
                                    "--fixed-list-mode",
                                    "--with-fingerprint",
                                    "--list-secret-keys",
                                ],
                            )
                            .with_limit(4 * 1024 * 1024),
                        )?;
                        Ok(Payload::SigningKeys(signing_keys(&list)))
                    },
                );
            }
            "globalGit" => {
                return self.tasks.submit(Slot::Other, "读取 Git 全局设置", self.runner(), |r| {
                    r.text(global_query()).map(Payload::GlobalGit)
                });
            }
            "settings" | "tools" => {
                let Some((d, command)) = self.settings_dialog(cmd, arg)? else {
                    return Ok(());
                };
                follow_up = command;
                if !self.config_valid {
                    return Err("请先修复设置文件，再修改设置。".into());
                }
                let mut cfg = self.cfg.clone();
                cfg.auto_fetch_minutes =
                    d.val("fetch").parse::<u32>().map_err(|_| "自动抓取间隔应为非负整数")?;
                cfg.context = d
                    .val("lines")
                    .parse::<u16>()
                    .ok()
                    .filter(|n| *n <= 10000)
                    .ok_or("请输入 0 到 10000 的上下文行数")?;
                cfg.font_size = d
                    .val("font")
                    .parse::<f64>()
                    .ok()
                    .filter(|n| (9.0..=36.0).contains(n))
                    .ok_or("请输入 9 到 36 的字号")?;
                cfg.file_double_click = ["stage", "open"][d.idx("double")].into();
                cfg.theme = ["system", "light", "dark"][d.idx("theme")].into();
                cfg.material = ["standard", "clear", "solid"][d.idx("material")].into();
                cfg.icon_placement = ICON_PLACEMENTS[d.idx("iconPlacement")];
                cfg.menu_bar_scope = [MenuBarScope::Open, MenuBarScope::Current][d.idx("menuBarScope")];
                cfg.menu_bar_summary = d.on("menuBarSummary");
                cfg.open_after_clone = d.on("open");
                cfg.check_updates = d.on("checkUpdates");
                cfg.use_gh_updates = d.on("ghUpdates");
                cfg.gravatar = d.on("gravatar");
                cfg.bookmark_sort = d.idx("bookmarkSort");
                if d.on("sidebar") {
                    cfg.splits.remove("hide-sidebar");
                } else {
                    cfg.splits.insert("hide-sidebar".into(), 1.);
                }
                if d.on("resetSkip") {
                    cfg.skipped_version.clear();
                }
                cfg.confirm_trust = d.on("trust");
                if d.on("resetTrust") {
                    for b in &mut cfg.bookmarks {
                        b.trusted = false;
                        b.trusted_identity = None;
                    }
                }
                cfg.visible_spaces = d.on("whitespace");
                cfg.side_by_side = d.idx("diffMode") == 1;
                cfg.wrap_diff = d.on("wrap");
                cfg.ignore_spaces = d.on("spaces");
                cfg.remote_branches = d.on("remote");
                cfg.sort_date = d.on("date");
                cfg.fetch_tags = d.on("allTags");
                cfg.tags_descending = d.on("tagOrder");
                cfg.collapse_branches = d.on("collapsed");
                cfg.tree = d.on("tree");
                cfg.staging_mode = d.idx("staging");
                cfg.show_tag_labels = d.on("showTags");
                cfg.sign = d.on("sign");
                cfg.force_fetch_tags = d.on("tags");
                cfg.diff_tool = selected_diff_tool(&d, &cfg.diff_tool)?;
                cfg.merge_tool = d.val("merge");
                cfg.terminal = d.required("terminal")?;
                cfg.editor = d.val("edit");
                for (name, label, _, _) in TOOLS {
                    let path = d.val(name);
                    if path == cfg.paths.get(name).map_or("", String::as_str) {
                        continue;
                    }
                    if path.is_empty() {
                        cfg.paths.remove(name);
                    } else {
                        let p = expand(&path);
                        if !p.is_absolute() || !binary(&p) {
                            return Err(format!("{label} 路径无效，必须指向可执行文件。"));
                        }
                        cfg.paths.insert(name.into(), p.to_string_lossy().into_owned());
                    }
                }
                cfg.save()?;
                if cfg.gravatar != self.cfg.gravatar {
                    self.tasks.retire(Slot::Portrait);
                    self.portraits = Default::default();
                }
                if let Some(repo) = &self.repo {
                    self.s.sort = d.idx("fileSort");
                    if !repo.bare {
                        self.s.file_filter = d.idx("fileFilter");
                    }
                }
                for s in self.sessions.values_mut().chain(std::iter::once(&mut self.s)) {
                    s.query.all_remotes = cfg.remote_branches;
                    s.query.date_order = cfg.sort_date;
                    if self.cfg.collapse_branches != cfg.collapse_branches {
                        if cfg.collapse_branches {
                            s.collapsed.insert("分支".into());
                        } else {
                            s.collapsed.remove("分支");
                        }
                    }
                    if self.cfg.sign != cfg.sign {
                        s.sign = cfg.sign || s.snapshot.sign_commits;
                    }
                    s.rows = Default::default();
                }
                self.next_fetch = std::time::Instant::now();
                let placement_changed = self.cfg.icon_placement != cfg.icon_placement;
                if (self.cfg.confirm_trust != cfg.confirm_trust
                    || self.cfg.paths != cfg.paths
                    || d.on("resetTrust"))
                    && let Some(bar) = &mut self.menu_bar
                {
                    bar.overview = Default::default();
                }
                self.cfg = cfg;
                if placement_changed {
                    self.apply_icon_placement();
                }
                self.theme();
                if d.on("test") && follow_up.is_empty() {
                    self.diagnose()?
                }
            }
            "networkSettings" => {
                use gitaa::network::{Mode, Network};
                const MODES: [Mode; 4] = [Mode::Inherit, Mode::System, Mode::Direct, Mode::Manual];
                let current = &self.cfg.network;
                let mut d = Dialog::wide(self.pal, 675.);
                d.heading("HTTP 和 HTTPS");
                d.choose(
                    "mode",
                    "代理方式",
                    &["沿用命令行工具环境", "macOS 静态代理", "直接连接", "手动设置 HTTP 代理"],
                    MODES.iter().position(|m| *m == current.mode).unwrap_or_default(),
                );
                d.field("proxy", "手动代理地址", &current.proxy);
                d.note("例如 http://localhost:8080。不要填写账号和密码。HTTPS 连接使用 HTTP 隧道。");
                d.field("bypass", "手动代理例外", &current.bypass);
                d.note("用逗号分隔，例如 localhost,127.0.0.1,.example.org。静态代理使用系统例外列表。");
                d.heading("服务器证书");
                d.field("cert", "CA 证书包（PEM）", &current.ca_bundle);
                d.tick("chooseCert", "从访达选择证书包", false);
                d.note("留空时使用各工具的信任设置。请只使用可信来源提供的证书包。");
                d.note("设置仅作用于 Gitaa 新建的连接。不会写入全局配置或改变 SSH 连接。");
                if !d.run("网络设置", "保存") {
                    return Ok(());
                }
                let ca_bundle = if d.on("chooseCert") {
                    let Some(path) = choose_path("选择 CA 证书包", false, false, "") else {
                        return Ok(());
                    };
                    path.display().to_string()
                } else {
                    d.val("cert")
                };
                let mut network = Network {
                    mode: MODES[d.idx("mode")],
                    proxy: d.val("proxy"),
                    bypass: d.val("bypass"),
                    ca_bundle,
                };
                network.validate()?;
                if !self.config_valid {
                    return Err("请先修复设置文件，再修改网络设置。".into());
                }
                let mut cfg = self.cfg.clone();
                cfg.network = network;
                cfg.save()?;
                self.cfg = cfg;
                self.notify("已保存网络设置");
                if self.page == super::app::Page::Remote {
                    self.load_hosted()?;
                }
                return Ok(());
            }
            "installGuide" => {
                let mut d = Dialog::new(self.pal);
                d.note("安装后可通过 Gitaa 菜单的“外部工具”指定路径并执行诊断。");
                d.choose("tool", "工具", &TOOLS.iter().map(|t| t.1).collect::<Vec<_>>(), 0);
                if d.run("安装外部工具", "查看安装说明") {
                    open_url(TOOLS[d.idx("tool")].3)
                }
                return Ok(());
            }
            "diagnose" => return self.diagnose(),
            "repoInfo" => {
                let repo = self.repo()?;
                let s = &self.s.snapshot;
                let description = repository_info(&repo, s);
                self.display("仓库信息", &description);
                return Ok(());
            }
            "repoSettings" => return self.repository_settings(),
            "ssh" => return self.ssh_settings(),
            "custom" => return self.custom(),
            "run" => return self.run_action(super::commands::index(arg)?),
            _ => return Err("未知设置项".into()),
        }
        self.needs_redraw = true;
        if self.repo.is_some() {
            self.refresh()?
        }
        if !follow_up.is_empty() {
            self.route(&follow_up)?;
        }
        Ok(())
    }
    fn diagnose(&mut self) -> Result<()> {
        self.tasks.submit(Slot::Other, "外部工具诊断", self.runner(), |r| {
            let mut text = String::new();
            for (name, label, version, link) in TOOLS {
                if r.cancel.stopped() {
                    return Err("已取消".into());
                }
                let p = executable(&r.config, name).or_else(|| {
                    if name != "git-subtree" {
                        return None;
                    }
                    let path = PathBuf::from(r.text(Job::git(["--exec-path"])).ok()?).join(name);
                    binary(&path).then_some(path)
                });
                if let Some(p) = p {
                    let actual = p.to_string_lossy();
                    let size = p.metadata().map(|m| m.len()).unwrap_or(0);
                    let version = if name == "git-subtree" {
                        "可用".into()
                    } else {
                        r.execute(Job::new(&actual, [version]))
                            .map(|o| o.message().lines().next().unwrap_or("").to_owned())
                            .unwrap_or_else(|e| e)
                    };
                    text.push_str(&format!("{label}    {version}\n{actual}    {size} 字节\n\n"));
                } else {
                    text.push_str(&format!("{label}    未找到\n{link}\n\n"))
                }
            }
            text.push_str("安装说明可从“帮助”菜单打开。以上工具均位于应用包之外。");
            Ok(Payload::Text(text))
        })
    }
    pub fn choose_signer(&mut self, keys: Vec<(String, String)>) -> Result<()> {
        if keys.is_empty() {
            return Err(
                "GnuPG 未返回可用于签名的密钥。请检查本机密钥环或在仓库设置中手动指定密钥。".into()
            );
        }
        let s = &self.s.snapshot;
        let mut d = Dialog::wide(self.pal, 760.);
        d.note(&self.root().to_string_lossy());
        let current = s.signing_key.strip_prefix("0x").unwrap_or(&s.signing_key);
        let selected = keys.iter().position(|(f, _)| f.eq_ignore_ascii_case(current)).unwrap_or(0);
        let choices = keys.iter().map(|(f, uid)| format!("{f}    {uid}")).collect::<Vec<_>>();
        d.choose(
            "key",
            "指纹与身份",
            &choices.iter().map(String::as_str).collect::<Vec<_>>(),
            selected,
        );
        d.tick("sign", "默认对该仓库的提交签名", s.sign_commits);
        d.note("仅在本仓库设置 OpenPGP 格式、签名密钥指纹和提交签名选项。请先核对完整指纹。");
        if !d.run("选择 OpenPGP 签名密钥", "应用到仓库") {
            return Ok(());
        }
        let (fingerprint, _) = keys.get(d.idx("key")).ok_or("请选择签名密钥。")?;
        let mut jobs = vec![
            Job::git(["config", "--local", "--replace-all", "user.signingkey", fingerprint]),
            Job::git(["config", "--local", "--replace-all", "gpg.format", "openpgp"]),
        ];
        if s.sign_commits != d.on("sign") {
            jobs.push(Job::git([
                "config",
                "--local",
                "--replace-all",
                "commit.gpgsign",
                if d.on("sign") { "true" } else { "false" },
            ]));
        }
        self.write("设置 OpenPGP 签名密钥", jobs)
    }

    fn repository_settings(&mut self) -> Result<()> {
        let repo = self.repo()?;
        let root = repo.root.clone();
        let git = repo.is_git();
        let p = self.pal;
        let s = &self.s.snapshot;
        let (name, email) = s.identity.split_once(" <").unwrap_or((&s.identity, ""));
        let email = email.trim_end_matches('>');
        let assigned = self
            .cfg
            .bookmarks
            .iter()
            .find(|b| b.root == root)
            .map(|b| b.account.as_str())
            .unwrap_or("");
        let mut choices = vec!["自动匹配".to_string()];
        choices.extend(self.cfg.accounts.iter().map(|a| a.id()));
        let w = 640.;
        let mut d = Dialog::wide(p, w);
        d.note(&root.to_string_lossy());
        let mut categories = vec!["常规", "远程仓库", "托管账户", "仓库信息", "配置文件"];
        let mut accept_titles =
            vec!["保存", "管理远程仓库…", "配置托管账户…", "复制信息", "在编辑器中打开"];
        if git {
            categories.push("AI 生成");
            accept_titles.push("保存 AI 配置");
        }
        let host = d.container();
        let tabs = new_view!(NSSegmentedControl, rect(14., 40., w - 28., 28.));
        set!(tabs,setSegmentCount:categories.len() as isize);
        set!(tabs,setTrackingMode:0usize);
        set!(tabs,setSegmentDistribution:1isize);
        for (i, label) in categories.iter().enumerate() {
            set!(tabs,setLabel:&*ns(label),forSegment:i as isize);
        }
        set!(tabs,setSelectedSegment:0isize);
        set!(tabs,setAccessibilityLabel:&*ns("设置类别"));
        tabs.action("dialog.action");
        host.add(&tabs);
        d.at("action".into(), tabs.clone());

        let tab_top = 76.;
        let general = super::art::panel(rect(0., tab_top, w, 400.), p.bar);
        let general_h = d.pane(general.clone(), 0., |d| {
            d.heading("提交身份");
            d.field("user", "姓名", name);
            d.field("mail", "电子邮件", email);
            if git {
                d.heading("Git");
                let accounts = choices.iter().map(String::as_str).collect::<Vec<_>>();
                d.choose("account", "HTTPS 账户", &accounts, row(&accounts, assigned));
                d.field("template", "提交模板路径", &s.template_path);
                d.field("signkey", "签名密钥或公钥路径", &s.signing_key);
                let kinds = ["openpgp", "ssh", "x509"];
                d.choose("format", "签名格式", &kinds, row(&kinds, &s.signing_format));
                d.field("allowedSigners", "SSH 签名者文件", &s.allowed_signers);
                d.tick("signDefault", "默认对该仓库的提交签名", s.sign_commits);
                let modes = ["simple", "current", "upstream", "matching", "nothing"];
                d.choose("push", "默认推送方式", &modes, row(&modes, &s.push_default));
                let endings = ["false", "input", "true"];
                d.choose(
                    "autocrlf",
                    "自动转换换行符",
                    &["不自动转换", "只在提交时转换为 LF", "检出时 CRLF，提交时 LF"],
                    row(&endings, &s.autocrlf),
                );
                d.note(&format!(
                    "凭据助手    {}",
                    if s.credentials_helper.is_empty() { "未指定" } else { &s.credentials_helper }
                ));
            }
            d.note("只写入本仓库设置。全局配置不会更改。");
        });

        let ai_tab = git.then(|| {
            let pane = super::art::panel(rect(0., tab_top, w, 500.), p.bar);
            let mut ai_handler = None;
            let h = d.pane(pane.clone(), 0., |d| {
                ai_handler = Some(self.build_ai_form(d, "ai_"));
            });
            (pane, h, ai_handler.unwrap())
        });

        let pane_h = general_h.max(ai_tab.as_ref().map_or(0., |(_, h, _)| *h)).max(260.) + 8.;
        general.set_frame(rect(0., tab_top, w, pane_h));
        if let Some((pane, _, _)) = &ai_tab {
            pane.set_frame(rect(0., tab_top, w, pane_h));
        }

        let readonly_box = |pane: &Obj, y: f64, h: f64, content: &str, label: &str, code: bool| {
            let bg = super::art::child(pane, rect(14., y, w - 28., h), p.line, 0);
            let (_, edit) =
                editor(&bg, rect(1., 1., bg.w() - 2., h - 2.), content, false, code, p.fg, p.paper);
            set!(edit,setAccessibilityLabel:&*ns(label));
        };

        let remotes_pane = super::art::panel(rect(0., tab_top, w, pane_h), p.bar);
        let remotes_text = if s.remotes.is_empty() {
            "当前仓库尚未配置远程仓库。".to_string()
        } else {
            s.remotes
                .iter()
                .map(|(remote_name, url)| {
                    if let Some(push_urls) = s.push_urls.get(remote_name) {
                        format!("{remote_name}\t{url}\n\t推送：{}", push_urls.join("  ·  "))
                    } else {
                        format!("{remote_name}\t{url}")
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        d.pane(remotes_pane.clone(), 0., |d| {
            d.heading("当前远程仓库");
            readonly_box(
                &remotes_pane,
                34.,
                (pane_h - 76.).max(140.),
                &remotes_text,
                "远程仓库列表",
                true,
            );
            d.cursor(pane_h - 32.);
            d.note("点击下方「管理远程仓库…」可添加、修改地址、重命名或移除远程仓库。");
        });

        let accounts_pane = super::art::panel(rect(0., tab_top, w, pane_h), p.bar);
        let accounts_text = if self.cfg.accounts.is_empty() {
            "尚未配置托管账户。".to_string()
        } else {
            self.cfg
                .accounts
                .iter()
                .map(|a| format!("{}  ·  {}  ·  {}", a.provider, a.user, a.server))
                .collect::<Vec<_>>()
                .join("\n")
        };
        d.pane(accounts_pane.clone(), 0., |d| {
            d.heading("已配置的托管账户");
            if git {
                d.note(&format!(
                    "本仓库当前 HTTPS 账户：{}",
                    if assigned.is_empty() { "自动匹配" } else { assigned }
                ));
            }
            let box_y = if git { 62. } else { 34. };
            readonly_box(
                &accounts_pane,
                box_y,
                (pane_h - box_y - 42.).max(120.),
                &accounts_text,
                "托管账户列表",
                false,
            );
            d.cursor(pane_h - 32.);
            d.note("点击下方「配置托管账户…」可添加账户、更新访问令牌或验证连接。");
        });

        let info_text = repository_info(&repo, s);
        let info_pane = super::art::panel(rect(0., tab_top, w, pane_h), p.bar);
        d.pane(info_pane.clone(), 0., |d| {
            d.heading("仓库信息");
            readonly_box(&info_pane, 34., (pane_h - 76.).max(140.), &info_text, "仓库信息", true);
            d.cursor(pane_h - 32.);
            d.note("可直接选中内容复制，或点击下方「复制信息」复制到剪贴板。");
        });

        let config_pane = super::art::panel(rect(0., tab_top, w, pane_h), p.bar);
        let editor_name =
            if self.cfg.editor.is_empty() { "系统默认编辑器" } else { &self.cfg.editor };
        let config_summary = if git {
            format!(
                "配置文件\tGit 仓库配置（通过 git rev-parse --git-path config 定位）\n仓库路径\t{}\n外部编辑器\t{editor_name}",
                root.display()
            )
        } else {
            format!("配置文件\t{}\n外部编辑器\t{editor_name}", root.join(".hg/hgrc").display())
        };
        d.pane(config_pane.clone(), 0., |d| {
            d.heading("仓库配置文件");
            readonly_box(&config_pane, 34., 110., &config_summary, "配置文件说明", true);
            d.cursor(154.);
            d.note("将在外部编辑器中打开本仓库的配置文件，不会修改全局配置。");
        });

        let mut panes = vec![general, remotes_pane, accounts_pane, info_pane, config_pane];
        let mut ai_handler = None;
        if let Some((pane, _, handler)) = ai_tab {
            panes.push(pane);
            ai_handler = Some(handler);
        }
        for (i, pane) in panes.iter().enumerate() {
            set!(pane,setHidden:i!=0);
            host.add(pane);
        }

        let bottom_y = tab_top + pane_h;
        super::art::line(&host, 0., bottom_y, w, 1., p.line, 0);
        d.cursor(bottom_y);
        d.position_actions(
            rect(w - 242., bottom_y + 10., 130., 28.),
            rect(w - 105., bottom_y + 10., 91., 28.),
        );

        let initial_title = accept_titles[0];
        let tabs_ref = tabs.clone();
        let host_ref = host.clone();
        d.on_change(move |event| {
            if event == "action" {
                let selected = tabs_ref.picked().min(panes.len() - 1);
                for (i, pane) in panes.iter().enumerate() {
                    set!(pane,setHidden:i!=selected);
                }
                Dialog::accept_title(&host_ref, accept_titles[selected]);
            } else if let Some(handler) = &ai_handler {
                handler(event);
            }
        });

        if !d.run("仓库设置", initial_title) {
            return Ok(());
        }
        match d.idx("action") {
            1 => return self.sync_action("remotes"),
            2 => return self.services("accounts"),
            3 => {
                clip(&info_text);
                self.notify("已复制仓库信息");
                return Ok(());
            }
            5 if git => return self.save_ai_form(&d, "ai_"),
            4 => {
                if !git {
                    return super::browser::open_with(&root.join(".hg/hgrc"), &self.cfg.editor, false);
                }
                let editor = self.cfg.editor.clone();
                return self.tasks.submit(Slot::Other, "打开配置", self.runner(), move |r| {
                    let path = r.text(Job::git(["rev-parse", "--git-path", "config"]))?;
                    super::browser::open_with(&r.dir.join(path), &editor, false)?;
                    Ok(Payload::Written(String::new()))
                });
            }
            _ => (),
        }
        let user = d.val("user");
        let mail = d.val("mail");
        if user != name || mail != email {
            if user.is_empty()
                || mail.is_empty()
                || user.contains(['\n', '\r', '<', '>'])
                || mail.contains(['\n', '\r', '<', '>'])
            {
                return Err("请填写有效的姓名和电子邮件".into());
            }
            if !git {
                return self.hg_config("ui", "username", &format!("{user} <{mail}>"));
            }
        }
        if !git {
            return Ok(());
        }
        let mut commands = vec![];
        for (key, before, value) in [
            ("user.name", name, user),
            ("user.email", email, mail),
            ("commit.template", s.template_path.as_str(), d.val("template")),
            (
                "commit.gpgsign",
                if s.sign_commits { "true" } else { "false" },
                d.on("signDefault").to_string(),
            ),
            ("user.signingkey", s.signing_key.as_str(), d.val("signkey")),
            ("gpg.ssh.allowedSignersFile", s.allowed_signers.as_str(), d.val("allowedSigners")),
            (
                "gpg.format",
                if s.signing_format.is_empty() { "openpgp" } else { &s.signing_format },
                d.choice("format")?,
            ),
            (
                "push.default",
                if s.push_default.is_empty() { "simple" } else { &s.push_default },
                d.choice("push")?,
            ),
            (
                "core.autocrlf",
                if s.autocrlf.is_empty() { "false" } else { &s.autocrlf },
                ["false", "input", "true"][d.idx("autocrlf")].to_string(),
            ),
        ] {
            if before == value {
                continue;
            }
            let j = if value.is_empty() {
                Job::git(["config", "--local", "--unset-all", key]).allow(5)
            } else {
                Job::git(["config", "--local", "--replace-all", key, &value])
            };
            commands.push(j);
        }
        self.cfg.bookmark(&root).account =
            if d.idx("account") == 0 { String::new() } else { d.choice("account")? };
        self.save();
        self.write("更新仓库设置", commands)
    }
    fn ssh_settings(&mut self) -> Result<()> {
        let mut d = Dialog::new(self.pal);
        let folder = expand("~/.ssh");
        let default = folder.join("id_ed25519");
        d.choose(
            "action",
            "操作",
            &[
                "查看代理中的公钥",
                "添加私钥到代理",
                "从代理移除密钥",
                "复制公钥",
                "生成 Ed25519 密钥对…",
                "在访达中显示",
                "打开 SSH 配置文件",
            ],
            0,
        );
        d.field("path", "密钥路径", &default.to_string_lossy());
        d.tick("select", "下一步从访达选取已有密钥", false);
        d.note("生成和添加密钥时将使用终端交互输入口令。Gitaa 不会读取私钥。");
        if !d.run("SSH 密钥", "继续") {
            return Ok(());
        }
        let op = d.idx("action");
        let file = if d.on("select") && matches!(op, 1..=3) {
            let Some(p) = choose_path("选择密钥", false, false, "") else { return Ok(()) };
            p
        } else {
            expand(&d.required("path")?)
        };
        if !file.is_absolute() {
            return Err("请输入完整路径".into());
        }
        match op {
            0 => self.show_job("SSH 代理", Job::new("/usr/bin/ssh-add", ["-l"]).allow(1)),
            1 | 4 => {
                let cmd = if op == 1 {
                    if !file.is_file() {
                        return Err("找不到要添加的密钥".into());
                    }
                    "/usr/bin/ssh-add --apple-use-keychain"
                } else {
                    if file.exists() || public_key(&file).exists() {
                        return Err("密钥文件已经存在，请使用新路径。".into());
                    }
                    if !folder.exists() {
                        use std::os::unix::fs::DirBuilderExt;
                        std::fs::DirBuilder::new()
                            .mode(0o700)
                            .create(&folder)
                            .map_err(|e| e.to_string())?;
                    }
                    "/usr/bin/ssh-keygen -t ed25519 -a 64 -f"
                };
                let quoted = file.to_str().ok_or("密钥路径无效")?.replace('\'', "'\\''");
                let command = format!("{cmd} '{quoted}'");
                if !confirm(
                    "在终端中继续？",
                    &format!("将复制以下命令。请在打开的终端中粘贴并完成口令输入。\n{command}"),
                    "复制并打开",
                ) {
                    return Ok(());
                }
                clip(&command);
                super::browser::open_with(&folder, &self.cfg.terminal, false)
            }
            2 => {
                if !confirm("移除代理中的密钥？", "只会从 SSH 代理移除，不删除密钥文件。", "移除")
                {
                    return Ok(());
                }
                self.show_job("移除密钥", Job::new("/usr/bin/ssh-add", ["-d"]).arg(file))
            }
            3 => {
                let path = public_key(&file);
                if !std::fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() < 65536) {
                    return Err("未找到有效的 .pub 公钥文件".into());
                }
                let key = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
                if !["ssh-", "ecdsa-", "sk-"].into_iter().any(|p| key.starts_with(p))
                    || key.trim().lines().count() != 1
                {
                    return Err("请输入 OpenSSH 公钥文件路径".into());
                }
                clip(key.trim());
                self.notify("公钥已复制");
                Ok(())
            }
            5 => super::browser::open_with(&folder, "", false),
            _ => super::browser::open_with(&folder.join("config"), &self.cfg.editor, false),
        }
    }
    fn custom(&mut self) -> Result<()> {
        let items = &self.cfg.actions;
        let names = items.iter().map(|i| i.name.as_str()).collect::<Vec<_>>();
        let mut idx = None;
        if !items.is_empty() {
            let mut d = Dialog::new(self.pal);
            d.choose("action", "自定义操作", &names, 0);
            d.choose("cmd", "管理", &["编辑", "添加", "移除", "上移", "下移", "运行"], 0);
            if !d.run("管理自定义操作", "继续") {
                return Ok(());
            }
            let i = d.idx("action");
            match d.idx("cmd") {
                0 => idx = Some(i),
                1 => {}
                5 => return self.run_action(i),
                op => {
                    if op == 2 {
                        if !confirm("移除自定义操作？", &items[i].name, "移除") {
                            return Ok(());
                        }
                        self.cfg.actions.remove(i);
                    } else {
                        let target =
                            if op == 3 { i.saturating_sub(1) } else { (i + 1).min(items.len() - 1) };
                        self.cfg.actions.swap(i, target)
                    }
                    self.save();
                    menu::install(&self.cfg);
                    return Ok(());
                }
            }
        }
        let old = idx.map(|i| items[i].clone()).unwrap_or_default();
        let mut d = Dialog::wide(self.pal, 640.);
        d.field("name", "操作名", &old.name);
        d.field("bin", "可执行文件路径", &old.program);
        d.field("key", "快捷键（⌘⌥ + 字符）", old.shortcut.trim_start_matches('~'));
        d.long_text(
            "args",
            "每行一个参数，空格会保留。直接运行指定程序。",
            &old.args.join("\n"),
            150.,
            true,
        );
        d.note("可用变量  $REPO  $FILE  $SHA  $BRANCH  $REMOTE");
        d.note("$FILES 和 $STAGED_FILES 独占一行时展开成多个文件参数。请勿填写凭据。");
        if !d.run("自定义操作", "保存") {
            return Ok(());
        }
        let path = expand(&d.required("bin")?);
        if !path.is_absolute() || !binary(&path) {
            return Err("请使用可执行文件的完整路径".into());
        }
        let key = d.val("key").to_ascii_lowercase();
        if !key.is_empty() && (key.len() != 1 || !key.as_bytes()[0].is_ascii_alphanumeric()) {
            return Err("快捷键只接受一个字母或数字。".into());
        }
        if key == "s" {
            return Err("⌥⌘S 已用于切换侧边栏，请选择其他快捷键。".into());
        }
        let value = CustomAction {
            name: d.required("name")?,
            program: path.to_string_lossy().into_owned(),
            args: d.body("args").lines().map(str::to_owned).collect(),
            shortcut: if key.is_empty() { String::new() } else { format!("~{key}") },
        };
        if items.iter().enumerate().any(|(i, a)| {
            Some(i) != idx && (value.name == a.name || !key.is_empty() && value.shortcut == a.shortcut)
        }) {
            return Err("已有同名操作或快捷键。".into());
        }
        if let Some(i) = idx {
            self.cfg.actions[i] = value
        } else {
            self.cfg.actions.push(value)
        }
        self.save();
        menu::install(&self.cfg);
        Ok(())
    }
    fn run_action(&mut self, i: usize) -> Result<()> {
        let root = self.repo()?.root;
        let a = self.cfg.actions.get(i).ok_or("找不到自定义操作")?;
        let s = &self.s;
        let mut args = vec![];
        for word in &a.args {
            if word == "$FILES" {
                if s.selected_paths.is_empty() {
                    return Err("请先选择文件".into());
                }
                args.extend(s.selected_paths.iter().map(|p| p.as_os_str().to_owned()));
                continue;
            }
            if word == "$STAGED_FILES" {
                args.extend(
                    s.snapshot
                        .files
                        .iter()
                        .filter(|f| f.staged())
                        .map(|f| f.path.as_os_str().to_owned()),
                );
                continue;
            }
            let mut remaining = word.as_str();
            let mut arg = OsString::new();
            while let Some(pos) = remaining.find('$') {
                arg.push(&remaining[..pos]);
                remaining = &remaining[pos + 1..];
                let end = remaining
                    .find(|c: char| !c.is_ascii_uppercase() && c != '_')
                    .unwrap_or(remaining.len());
                let (key, tail) = remaining.split_at(end);
                remaining = tail;
                match key {
                    "REPO" => arg.push(&root),
                    "FILE" => arg.push(self.file()?.path),
                    "REMOTE" => arg.push(s.snapshot.remote()),
                    "BRANCH" => arg.push(&s.snapshot.branch),
                    "SHA" => arg.push(s.revision.first().unwrap_or(&s.snapshot.head)),
                    _ => {
                        arg.push("$");
                        arg.push(key);
                    }
                }
            }
            arg.push(remaining);
            args.push(arg)
        }
        let job = Job::new(&a.program, args);
        if !confirm(
            &format!("执行 {}？", a.name),
            &format!("工作目录 {}\n{}", root.display(), job.display()),
            "运行",
        ) {
            return Ok(());
        }
        let name = a.name.clone();
        self.tasks.submit(Slot::Write, name, self.runner(), move |r| {
            r.execute(job).map(|o| Payload::Action(o.message()))
        })
    }
}
fn public_key(path: &Path) -> PathBuf {
    if path.extension().is_some_and(|e| e == "pub") {
        return path.to_owned();
    }
    let mut p = path.as_os_str().to_owned();
    p.push(".pub");
    p.into()
}

fn global_query() -> Job {
    Job::git(["config","--global","--no-includes","-z","--get-regexp",r"^(user\.(name|email|signingkey)|init\.defaultbranch|commit\.template|core\.(autocrlf|excludesfile)|pull\.rebase|push\.default|safe\.barerepository)$"]).allow(1)
}
impl App {
    pub fn global_git(&mut self, original: String) -> Result<()> {
        let mut d = Dialog::wide(self.pal, 650.);
        d.note("这些选项影响当前用户的所有 Git 客户端。仅修改经确认的项目。");
        let mut values = std::collections::BTreeMap::new();
        let mut multiple = std::collections::HashSet::new();
        for entry in original.split_terminator('\0') {
            if let Some((key, val)) = entry.split_once('\n')
                && values.insert(key, val).is_some()
            {
                multiple.insert(key);
            }
        }
        let current = |key: &str| values.get(key).copied().unwrap_or("");
        let fields = [
            ("user.name", "姓名"),
            ("user.email", "电子邮件"),
            ("user.signingkey", "签名密钥"),
            ("init.defaultbranch", "新仓库初始分支"),
            ("commit.template", "提交模板"),
            ("core.excludesfile", "全局忽略文件"),
        ];
        d.heading("提交与仓库");
        for (key, label) in fields {
            d.field(key, label, current(key));
        }
        let menus: [(&str, &str, &[&str], &[&str]); 4] = [
            (
                "pull.rebase",
                "拉取方式",
                &["", "false", "true", "merges", "interactive"],
                &["未设置", "合并", "变基", "变基并保留合并", "交互式变基"],
            ),
            (
                "push.default",
                "默认推送方式",
                &["", "simple", "current", "upstream", "matching", "nothing"],
                &["未设置", "simple", "current", "upstream", "matching", "nothing"],
            ),
            (
                "core.autocrlf",
                "换行符处理",
                &["", "false", "input", "true"],
                &["未设置", "不自动转换", "提交时转换为 LF", "检出 CRLF，提交 LF"],
            ),
            (
                "safe.barerepository",
                "裸仓库发现",
                &["", "explicit", "all"],
                &["未设置", "仅允许明确指定的裸仓库（explicit）", "允许自动发现（all）"],
            ),
        ];
        d.heading("Git 行为");
        for (key, label, keys, names) in menus {
            let mut items = names.to_vec();
            let idx = keys.iter().position(|k| *k == current(key)).unwrap_or_else(|| {
                items.push("保留当前自定义值");
                keys.len()
            });
            d.choose(key, label, &items, idx);
        }
        d.note("清空或选择“未设置”可移除对应的全局项。仓库内部配置和 include 文件将保留。");
        d.note("建议将裸仓库发现设为 explicit。Gitaa 会明确指定你选择的裸仓库位置。");
        if !d.run("Git 全局设置", "检查并保存") {
            return Ok(());
        }
        let mut updates = fields.map(|(key, label)| (key, label, d.val(key))).to_vec();
        for (key, label, keys, _) in menus {
            if let Some(&value) = keys.get(d.idx(key)) {
                updates.push((key, label, value.to_string()));
            }
        }
        let mut jobs = vec![];
        let mut summary = String::new();
        for (key, label, value) in updates {
            if value == current(key) {
                continue;
            }
            if multiple.contains(key) {
                return Err(format!("{key} 存在多个全局值，请先使用 Git 检查这些值。"));
            }
            if value.contains(['\n', '\r', '\0'])
                || (matches!(key, "user.name" | "user.email") && value.contains(['<', '>']))
            {
                return Err(format!("{label} 格式不正确。"));
            }
            if key == "init.defaultbranch" && !value.is_empty() {
                gitaa::vcs::commands::branch_name(&value)?;
            }
            let display = if value.is_empty() { "移除全局值" } else { &value };
            summary.push_str(&format!("\n{label}    {display}"));
            if key == "safe.barerepository" && value != "explicit" {
                summary.push_str(
                    "\n此选择可能使 Git 在其他目录中自动识别裸仓库，请仅在可信目录中执行命令。",
                );
            }
            let j = if value.is_empty() {
                Job::git(["config", "--global", "--unset", key])
            } else {
                Job::git(["config", "--global", key, &value])
            };
            jobs.push(j);
        }
        if jobs.is_empty()
            || !confirm(
                "修改 Git 全局配置？",
                &format!("这些改动会影响当前用户的所有仓库。\n{summary}"),
                "保存",
            )
        {
            return Ok(());
        }
        self.tasks.submit(Slot::Write, "更新 Git 全局设置", self.runner(), move |r| {
            if r.text(global_query())? != original {
                return Err("Git 全局配置已被其他进程修改。请重新打开设置。".into());
            }
            super::tasks::sequence(r, jobs).map(Payload::Written)
        })
    }
}

pub(super) fn repository_info(
    repo: &gitaa::vcs::repo::Repository,
    s: &gitaa::vcs::repo::Snapshot,
) -> String {
    let mut description = format!(
        "路径\t{}\n类型\t{}\n分支\t{}\nHEAD\t{}\n上游\t{}\n领先\t{} · 落后 {}\n作者\t{}\n进行中\t{}\n变更\t{} 个文件\n",
        repo.root.display(),
        if repo.is_git() { "Git" } else { "Mercurial" },
        s.branch,
        s.head,
        s.upstream,
        s.ahead,
        s.behind,
        s.identity,
        s.operation,
        s.files.len()
    );
    for (name, url) in &s.remotes {
        description.push_str(&format!("\n{name}\t{url}"))
    }
    description
}
