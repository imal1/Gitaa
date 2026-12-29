use super::{
    app::{App, Page},
    art::panel,
    credentials,
    dialog::{self, Dialog},
    native::*,
    tasks::{Payload, Slot},
};
use gitaa::{
    Result,
    ai::{self, Provider, Settings, Staged},
    config::Account,
    runner::Runner,
    vcs::repo::{self, Repository, Snapshot},
};
use std::{cell::Cell, rc::Rc};

// Use an independent Keychain identity, never a Git hosting account or credential helper.
fn credential(cfg: &Settings) -> Result<Account> {
    Ok(Account {
        provider: format!("AI Gen / {}", cfg.provider.label()),
        user: "API Key".into(),
        server: cfg.base()?.as_str().trim_end_matches('/').into(),
        ..Default::default()
    })
}

impl App {
    pub fn run_settings_with_ai(&mut self, d: &mut Dialog) -> Result<bool> {
        button(&d.container(), rect(467., 15., 128., 24.), "AI 生成…", "dialog.aiSettings")
            .tip("配置所有 Git 仓库使用的模型和提交模板");
        // Suspend the parent panel while editing the model. Its unsaved fields survive.
        loop {
            let open = Rc::new(Cell::new(false));
            let requested = open.clone();
            d.on_change(move |event| {
                if event == "aiSettings" {
                    requested.set(true);
                    dialog::respond("modal.cancel");
                }
            });
            let save = d.run("Gitaa 设置", "保存");
            if !open.get() {
                return Ok(save);
            }
            self.ai_settings()?;
        }
    }

    pub(super) fn build_ai_form(
        &self,
        d: &mut Dialog,
        prefix: &str,
    ) -> impl Fn(&str) + 'static + use<> {
        let key = |name: &str| format!("{prefix}{name}");
        let old = &self.cfg.ai;
        d.heading("模型接入 · 对所有 Git 仓库生效");
        d.choose(
            &key("provider"),
            "模型接口",
            &Provider::ALL.map(Provider::label),
            Provider::ALL.iter().position(|&p| p == old.provider).unwrap_or_default(),
        );
        d.field(&key("base"), "API 基础地址", &old.base_url);
        d.field(&key("model"), "模型名称", &old.model);
        d.secret(&key("key"), "API Key");
        let provider_key = key("provider");
        let mode_key = key("mode");
        let provider = d.control(&provider_key);
        let base = d.control(&key("base"));
        let secret = d.control(&key("key"));
        provider.action(&format!("dialog.{provider_key}"));
        set!(base,setPlaceholderString:&*ns(old.provider.default_base()));
        set!(secret,setPlaceholderString:&*ns(if old.has_key {
            "已存入钥匙串，留空保留当前服务的密钥"
        } else { "保存在 macOS 钥匙串，本机服务可留空" }));
        if old.has_key {
            d.tick(&key("forget"), "移除已保存的 API Key", false);
        }
        d.note("地址留空使用默认地址。更换接口或地址并保存后，原服务的密钥会从钥匙串移除。");
        d.note("远程服务需使用 HTTPS 并填写 API Key。本机回环地址支持 HTTP，可免密访问。");
        d.heading("提交信息模板");
        d.choose(&mode_key, "编辑方式", &["固定字段", "自然语言"], usize::from(old.natural));
        let mode = d.control(&mode_key);
        mode.action(&format!("dialog.{mode_key}"));
        let row: Rect = send!(mode, frame);
        let root = d.container();
        let width = root.w() - 28.;
        let area = rect(14., row.origin.y + 34., width, 76.);
        let template = input(&root, area, &old.template, ai::DEFAULT_FORMAT, "", false);
        let prompt = input(&root, area, &old.prompt, ai::DEFAULT_PROMPT, "", false);
        for (name, title, edit) in
            [("template", "固定字段模板", &template), ("prompt", "自然语言模板", &prompt)]
        {
            set!(edit,setUsesSingleLineMode:false);
            set!(edit,setLineBreakMode:0usize);
            set!(edit,setAccessibilityLabel:&*ns(title));
            let cell: Obj = send!(edit, cell);
            set!(cell,setScrollable:false);
            set!(cell,setWraps:true);
            d.at(key(name), edit.clone());
        }
        set!(template,setFont:&*mono(12.));
        let help_y = area.origin.y + area.size.height + 8.;
        d.cursor(help_y);
        d.note("留空时按占位提示生成。按 Option + Return 换行，暂存差异自动附上。");
        let hint = |y| text(&root, rect(14., y, width, 22.), "", 12., self.pal.muted, false);
        let (line1, line2) = (hint(help_y + 26.), hint(help_y + 52.));
        let show_mode = move || {
            let natural = mode.picked() == 1;
            set!(template,setHidden:natural);
            set!(prompt,setHidden:!natural);
            if natural {
                line1.set_value("用自己的话描述语言、格式和篇幅。模型会按这些要求直接生成提交说明。");
                line2.set_value("例如「用中文写一句标题，另起一段列出两点主要改动」。");
            } else {
                line1.set_value(
                    "{type}  提交类型，如 feat、fix      {scope}  影响范围，如 ui，留空自动去掉括号",
                );
                line2.set_value(
                    "{summary}  中文单行摘要             {body}   可选正文，添加该字段后才生成",
                );
            }
        };
        show_mode();
        d.cursor(help_y + 78.);
        d.note("仅在点击「继续生成」后，才会向所选服务发送暂存文本差异。");
        move |event: &str| {
            if event == provider_key {
                let new = Provider::ALL[provider.picked()];
                set!(base,setPlaceholderString:&*ns(new.default_base()));
                secret.set_value("");
                set!(secret,setPlaceholderString:&*ns("更换接口后请重新输入密钥，本机服务可留空"));
            } else if event == mode_key {
                show_mode();
            }
        }
    }

    pub(super) fn save_ai_form(&mut self, d: &Dialog, prefix: &str) -> Result<()> {
        let key = |name: &str| format!("{prefix}{name}");
        let old = &self.cfg.ai;
        let mut next = Settings {
            provider: Provider::ALL[d.idx(&key("provider"))],
            base_url: d.val(&key("base")),
            model: d.val(&key("model")),
            natural: d.idx(&key("mode")) == 1,
            prompt: d.val(&key("prompt")),
            template: d.val(&key("template")),
            has_key: false,
        };
        let secret = d.val(&key("key"));
        let old_account = credential(old).ok();
        let new_account = credential(&next)?;
        let changed = old_account.as_ref() != Some(&new_account);
        let remove = d.on(&key("forget"));
        if remove && !secret.is_empty() {
            return Err("请取消勾选「移除已保存的 API Key」后再填写新密钥。".into());
        }
        next.has_key = !secret.is_empty() || old.has_key && !changed && !remove;
        if !next.model.is_empty() && !remove {
            next.validate()?;
        }
        if !self.config_valid {
            return Err("设置文件无法读取，请先修复设置文件。".into());
        }
        if !secret.is_empty() {
            credentials::update(&new_account, Some(&secret))?;
        }
        if old.has_key
            && (changed || remove)
            && let Some(account) = old_account
        {
            credentials::update(&account, None)?;
        }
        self.tasks.retire(Slot::Ai);
        self.cfg.ai = next;
        self.needs_redraw = true;
        self.cfg.save()
    }

    pub fn ai_settings(&mut self) -> Result<()> {
        let mut d = Dialog::wide(self.pal, 600.);
        let on_change = self.build_ai_form(&mut d, "");
        d.on_change(on_change);
        if !d.run("AI 生成", "保存") {
            return Ok(());
        }
        self.save_ai_form(&d, "")
    }
}

const STALE: &str = "仓库、暂存内容或草稿已变化，请重新生成提交说明。";

pub struct Generation {
    repo: Repository,
    head: String,
    branch: String,
    operation: String,
    staged: Vec<u8>,
    draft: String,
    amend: bool,
    replacement_approved: bool,
}

impl Generation {
    fn matches(&self, current: &Snapshot) -> bool {
        self.head == current.head
            && self.branch == current.branch
            && self.operation == current.operation
            && self.staged == current.staged_records
    }

    fn verify(&self, r: &Runner) -> Result<()> {
        if !self.matches(&repo::snapshot(r, &self.repo)?) {
            return Err(STALE.into());
        }
        Ok(())
    }

    fn current(&self, app: &App) -> bool {
        app.page == Page::Status
            && app.repo.as_ref() == Some(&self.repo)
            && self.matches(&app.s.snapshot)
            && self.amend == app.s.amend
            && self.draft == app.s.draft
    }
}

impl App {
    pub fn ai_generate(&mut self) -> Result<()> {
        let repo = self.repo()?;
        if self.tasks.has(Slot::Ai, &repo.root) {
            self.tasks.retire(Slot::Ai);
            self.notify("已取消 AI 生成");
            return Ok(());
        }
        if !repo.is_git() || repo.bare || self.page != Page::Status || self.s.snapshot.count(true) == 0
        {
            return Err("请先暂存更改。".into());
        }
        if self.tasks.busy(&repo.root) {
            return Err("请等待当前仓库操作完成。".into());
        }
        let settings = &self.cfg.ai;
        if settings.model.is_empty() || !settings.has_key && !ai::local(&settings.base()?) {
            info("尚未配置模型", "请先在 Gitaa → 设置 → AI 生成中配置模型。");
            return Ok(());
        }
        settings.validate()?;
        let snap = &self.s.snapshot;
        let request = Box::new(Generation {
            repo,
            head: snap.head.clone(),
            branch: snap.branch.clone(),
            operation: snap.operation.clone(),
            staged: snap.staged_records.clone(),
            draft: self.s.draft.clone(),
            amend: self.s.amend,
            replacement_approved: false,
        });
        self.needs_redraw = true;
        self.tasks.submit(Slot::Ai, "读取暂存差异", self.runner(), move |r| {
            let staged = Staged::read(r)?;
            request.verify(r)?;
            Ok(Payload::AiPrepared(request, staged))
        })
    }

    pub fn confirm_ai(&mut self, request: Box<Generation>, staged: Staged) -> Result<()> {
        if !request.current(self) {
            self.notify(STALE);
            return Ok(());
        }
        let cfg = &self.cfg.ai;
        let service = cfg.service()?;
        let first =
            !self.cfg.ai_services.get(&request.repo.root).is_some_and(|list| list.contains(&service));
        let mut lines =
            vec![format!("{}  ·  {}", cfg.provider.label(), cfg.model), cfg.endpoint()?.to_string()];
        if first {
            lines.push("此仓库首次向该服务发送暂存差异，请检查是否包含敏感信息。".into());
        }
        if request.amend || !request.operation.is_empty() {
            let operation = match request.operation.as_str() {
                "" => "修改上次提交",
                "merge" => "合并（merge）",
                "rebase" => "变基（rebase）",
                other => other,
            };
            lines.push(format!("正在进行「{operation}」，仅根据当前暂存内容生成。"));
        }
        let bytes = staged.patch.len();
        if bytes > ai::LARGE_DIFF {
            lines.push("差异超过 64 KiB，完整发送可能增加费用或超出模型限制。".into());
        }
        if !staged.skipped.is_empty() {
            lines.push(format!("已排除 {} 个二进制文件，只发送文本差异。", staged.skipped.len()));
        }
        lines.push(format!("\n将发送 {} 个文件的暂存差异（{bytes} 字节）", staged.files.len()));
        lines.extend(staged.files);
        if !staged.skipped.is_empty() {
            lines.push("\n不发送的二进制文件".into());
            lines.extend(staged.skipped);
        }
        let panel = self.ai_report(&lines.join("\n"), "模型服务和发送范围");
        if alert(
            "AI 生成提交说明？",
            "请核对发送范围。生成后仍可编辑，不会自动提交。",
            &["继续生成", "取消"],
            false,
            Some(&panel),
        ) != 0
        {
            return Ok(());
        }
        self.tasks.submit(Slot::Ai, "AI 生成提交说明", self.runner(), move |r| {
            let key = if r.config.ai.has_key {
                credentials::token(&credential(&r.config.ai)?)?
            } else {
                String::new()
            };
            // The index can change externally while the approval dialog or Keychain is open.
            request.verify(r)?;
            let message = ai::generate(r, &key, &staged.patch)?;
            request.verify(r)?;
            Ok(Payload::AiGenerated(request, message))
        })
    }

    fn ai_report(&self, content: &str, label: &str) -> Obj {
        let p = self.pal;
        let view = panel(rect(0., 0., 515., 206.), p.paper);
        let (_, edit) = editor(&view, view.bounds(), content, false, false, p.fg, p.paper);
        set!(edit,setAccessibilityLabel:&*ns(label));
        view
    }

    pub fn apply_ai(&mut self, mut request: Box<Generation>, message: String) -> Result<()> {
        let service = self.cfg.ai.service()?;
        let used = self.cfg.ai_services.entry(request.repo.root.clone()).or_default();
        if !used.contains(&service) {
            used.push(service);
            self.save();
        }
        if !request.current(self) {
            self.notify(STALE);
            return Ok(());
        }
        if !request.draft.is_empty() && !request.replacement_approved {
            let preview = self.ai_report(&message, "AI 生成的提交说明");
            if alert(
                "替换提交说明？",
                "预览下方生成结果。取消会保留原有草稿。",
                &["替换", "取消"],
                true,
                Some(&preview),
            ) != 0
            {
                return Ok(());
            }
            // An external Git client can still edit the index during the modal preview.
            request.replacement_approved = true;
            return self.tasks.submit(Slot::Ai, "核对暂存内容", self.runner(), move |r| {
                request.verify(r)?;
                Ok(Payload::AiGenerated(request, message))
            });
        }
        self.s.draft = message;
        Ok(())
    }
}
