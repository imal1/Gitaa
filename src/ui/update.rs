use super::{
    app::App,
    art::*,
    native::*,
    tasks::{Payload, Slot},
};
use gitaa::{
    Result,
    update::{self, CURRENT_VERSION, ReleaseInfo},
};
use std::path::PathBuf;

impl App {
    pub fn check_for_updates(&mut self, manual: bool) -> Result<()> {
        let title = if manual { "检查更新" } else { "后台检查更新" };
        self.tasks.submit(Slot::Update, title, self.runner(), move |r| {
            let outcome = update::check_latest(r);
            Ok(Payload::Update(manual, outcome))
        })
    }

    pub fn handle_update_result(&mut self, manual: bool, outcome: Result<ReleaseInfo>) -> Result<()> {
        let release = match outcome {
            Ok(info) => info,
            Err(err) => {
                if manual {
                    let answer = alert(
                        "无法确认是否有更新",
                        &format!("当前版本为 Gitaa v{CURRENT_VERSION}。\n\n{err}"),
                        &["好", "打开发布页"],
                        false,
                        None,
                    );
                    if answer == 1 {
                        open_url(update::RELEASES_PAGE_URL);
                    }
                }
                return Ok(());
            }
        };
        if release.is_newer_than(CURRENT_VERSION) {
            if !manual && self.cfg.skipped_version == release.version {
                return Ok(());
            }
            let tag = release.tag.clone();
            self.available_update = Some(release.clone());
            self.needs_redraw = true;
            if manual {
                self.show_update_dialog(&release)?;
            } else {
                self.notify(format!("发现新版本 {tag} · 点击底部状态栏查看更新"));
            }
        } else {
            self.available_update = None;
            self.needs_redraw = true;
            if manual {
                info(
                    "已是最新版本",
                    &format!(
                        "当前 Gitaa v{CURRENT_VERSION} 已是最新版本（GitHub 最新正式版：{}）。",
                        release.tag
                    ),
                );
            }
        }
        Ok(())
    }

    pub fn show_update_dialog(&mut self, release: &ReleaseInfo) -> Result<()> {
        let p = self.pal;
        let date = release.published_at.get(..10).unwrap_or("");
        let asset_line = match (&release.asset_name, release.asset_size) {
            (Some(name), Some(bytes)) => {
                format!("安装包：{name}（{:.2} MB）", bytes as f64 / (1024. * 1024.))
            }
            (Some(name), None) => format!("安装包：{name}"),
            _ => "未附带预构建安装包，可前往 GitHub 发布页查看。".into(),
        };
        let detail = if date.is_empty() {
            format!("当前版本：v{CURRENT_VERSION}   →   最新版本：{}\n{asset_line}", release.tag)
        } else {
            format!(
                "当前版本：v{CURRENT_VERSION}   →   最新版本：{}（{date}）\n{asset_line}",
                release.tag
            )
        };
        let notes = if release.notes.is_empty() {
            "暂无更新说明。".into()
        } else {
            release.notes.clone()
        };
        let view = panel(rect(0., 0., 560., 260.), p.paper);
        let (_, edit) = editor(&view, view.bounds(), &notes, false, false, p.fg, p.paper);
        set!(edit, setAccessibilityLabel: &*ns("版本更新说明"));
        let has_asset = release.asset_url.is_some();
        let buttons: &[&str] = if has_asset {
            &["下载更新包…", "打开发布页", "忽略此版本", "稍后提醒"]
        } else {
            &["打开发布页", "忽略此版本", "稍后提醒"]
        };
        let choice =
            alert(&format!("发现新版本 {}", release.name), &detail, buttons, false, Some(&view));
        let action = if has_asset { choice } else { choice + 1 };
        match action {
            0 => {
                let default_name = release
                    .asset_name
                    .clone()
                    .unwrap_or_else(|| format!("Gitaa-{}-arm64.zip", release.tag));
                if let Some(dest) = choose_path("保存更新包", false, true, &default_name) {
                    let info = release.clone();
                    self.tasks.submit(Slot::Update, "下载更新包", self.runner(), move |r| {
                        let (path, size) = update::download_asset(r, &info, &dest)?;
                        Ok(Payload::UpdateDownloaded(path, size))
                    })?;
                }
            }
            1 => open_url(&release.html_url),
            2 => {
                self.cfg.skipped_version = release.version.clone();
                self.available_update = None;
                self.save();
                self.needs_redraw = true;
            }
            _ => {}
        }
        Ok(())
    }

    pub fn update_downloaded(&mut self, path: PathBuf, bytes: u64) {
        let mb = bytes as f64 / (1024. * 1024.);
        let msg = format!(
            "已下载并校验更新包（{mb:.2} MB）：\n{}\n\n解压后将 Gitaa.app 拖入「应用程序」替换即可完成更新。",
            path.display()
        );
        self.notify(format!(
            "更新包已保存到 {}",
            path.file_name().unwrap_or_default().to_string_lossy()
        ));
        if alert("更新包已就绪", &msg, &["在访达中显示", "好"], false, None) == 0 {
            let _ = super::browser::open_with(&path, "", true);
        }
    }
}
