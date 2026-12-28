//! Display a local photo first. Gravatar is opt-in and never receives the address.
use super::{
    app::App,
    art::avatar,
    native::*,
    preview::decode,
    tasks::{Payload, Slot},
};
use gitaa::{
    Result,
    config::data_dir,
    runner::{Job, Runner},
};
use std::{
    collections::HashMap, fs, io::Write, os::unix::fs::OpenOptionsExt, path::PathBuf, time::Duration,
};

#[derive(Default)]
pub struct Portraits {
    images: HashMap<String, Option<Obj>>,
    pending: String,
}
const MAX_IMAGE: u64 = 4 * 1024 * 1024;
fn id(email: &str) -> String {
    let hash = super::oauth::sha256(&email.trim().to_lowercase());
    let mut id = String::with_capacity(64);
    for v in hash {
        use std::fmt::Write;
        let _ = write!(&mut id, "{v:02x}");
    }
    id
}
fn local(key: &str) -> PathBuf {
    data_dir().join("Avatars").join(key)
}
fn fetch(r: &Runner, key: &str) -> Option<Vec<u8>> {
    let path = local(key);
    if path.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() <= MAX_IMAGE) {
        return fs::read(path).ok();
    }
    if !r.config.gravatar {
        return None;
    }
    // Avoid requests for authors only briefly highlighted during keyboard navigation.
    for _ in 0..12 {
        if r.cancel.stopped() {
            return None;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let url = format!("https://gravatar.com/avatar/{key}?s=96&d=404&r=g");
    let response = r
        .execute(
            Job::new(
                "/usr/bin/curl",
                [
                    "-q",
                    "--silent",
                    "--fail",
                    "--proto",
                    "=https",
                    "--connect-timeout",
                    "4",
                    "--max-time",
                    "8",
                    "--max-filesize",
                    "262144",
                    "--",
                    &url,
                ],
            )
            .with_limit(262144),
        )
        .ok()?;
    (!response.truncated).then_some(response.stdout)
}
impl Portraits {
    pub fn insert(&mut self, key: String, bytes: Option<Vec<u8>>) {
        self.pending.clear();
        if self.images.len() >= 64 {
            self.images.clear()
        }
        let image = decode(bytes.as_deref()).map(|pair| pair.0);
        self.images.insert(key, image);
    }
    #[cfg(test)]
    pub fn count(&self) -> usize {
        self.images.values().flatten().count()
    }
}
impl App {
    pub fn portrait(&mut self, r: Rect, name: &str, email: &str) -> Obj {
        if email.contains('@') {
            let key = id(email);
            if let Some(cached) = self.portraits.images.get(&key) {
                if let Some(photo) = cached {
                    let view = new_view!(NSImageView, r);
                    set!(view,setImageScaling:3usize);
                    set!(view,setImage:&**photo);
                    set!(view,setWantsLayer:true);
                    let layer: Option<Obj> = send!(view, layer);
                    if let Some(layer) = layer {
                        set!(layer, setCornerRadius: r.size.width.min(r.size.height) / 2.);
                        set!(layer, setMasksToBounds: true);
                    }
                    set!(view,setAccessibilityLabel:&*ns(name));
                    return view;
                }
            } else if !self.tasks.busy(&self.root())
                && (self.portraits.pending != key || !self.tasks.has(Slot::Portrait, &self.root()))
            {
                self.portraits.pending = key.clone();
                let _ = self.tasks.submit(Slot::Portrait, "载入头像", self.runner(), move |r| {
                    let photo = fetch(r, &key);
                    Ok(Payload::Portrait(key, photo))
                });
            }
        }
        avatar(r, name, email, self.pal)
    }
    pub fn edit_portrait(&mut self) -> Result<()> {
        let c = self.s.selected_commit().ok_or("请先选择提交")?;
        if !c.email.contains('@') {
            return Err("提交中没有作者邮箱。".into());
        }
        let key = id(&c.email);
        let target = local(&key);
        if target.exists() {
            match alert(
                "本机作者头像",
                &format!("{} <{}>\n只影响本机的显示。", c.author, c.email),
                &["更换图片…", "移除本机头像", "取消"],
                false,
                None,
            ) {
                0 => {}
                1 => {
                    fs::remove_file(target).map_err(|e| e.to_string())?;
                    self.portraits.images.remove(&key);
                    self.needs_redraw = true;
                    return Ok(());
                }
                _ => return Ok(()),
            }
        }
        let Some(path) = choose_path("选择本机作者头像", false, false, "") else {
            return Ok(());
        };
        if !path.metadata().is_ok_and(|m| m.is_file() && m.len() <= MAX_IMAGE) {
            return Err("请选择不超过 4 MiB 的图片文件。".into());
        }
        let bytes = fs::read(&path).map_err(|e| e.to_string())?;
        if decode(Some(&bytes)).is_none() {
            return Err("无法读取图片，请选择 PNG 或 JPEG 等格式。".into());
        }
        let parent = target.parent().ok_or("头像目录无效")?;
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        if parent.is_symlink() {
            return Err("头像文件夹不能是符号链接。".into());
        }
        let temp = target.with_extension(format!("{}.tmp", std::process::id()));
        let mut fd = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&temp)
            .map_err(|e| e.to_string())?;
        if let Err(error) = fd.write_all(&bytes).and_then(|_| fs::rename(&temp, &target)) {
            let _ = fs::remove_file(temp);
            return Err(error.to_string());
        }
        self.tasks.retire(Slot::Portrait);
        self.portraits.insert(key, Some(bytes));
        self.needs_redraw = true;
        Ok(())
    }
}
