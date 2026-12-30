//! The clipboard command owns consent. Only its foreground controls receive input.
use super::*;

#[derive(Default)]
pub(super) struct Dialog {
    destructive: bool,
    backdrop: Option<cpui::Bitmap>,
}

impl Launcher {
    fn finish_bin(&mut self, tx: &mut Tx, accepted: bool) {
        if !self.clips.bin_open() {
            return;
        }
        tx.focus("search", false);
        self.clips.reveal_selection(tx);
        if !accepted {
            self.clips.cancel_confirmation();
            return;
        }
        self.clips.dialog = Dialog::default();
        if crate::visual() {
            if let Some(mock) = self.clips.bin.confirmed(Some(|| true)) {
                self.clips.bin = mock();
            }
            return;
        }
        self.empty_bin_after_confirmation(possu_platform::shell::recycle_bin_job());
    }

    pub(in crate::desktop) fn bin_key(&mut self, event: &KeyEvent, tx: &mut Tx) {
        if event.key == Key::Escape {
            self.finish_bin(tx, false);
            return;
        }
        if event.logo || event.mods.ctrl || event.mods.alt {
            return;
        }
        let focus = self.clips.dialog.destructive;
        match &event.key {
            Key::Tab => self.clips.dialog.destructive = !focus,
            Key::Left => self.clips.dialog.destructive = false,
            Key::Right => self.clips.dialog.destructive = true,
            Key::Enter if !tx.key_repeat() => self.finish_bin(tx, focus),
            Key::Text(c) if c == " " => self.finish_bin(tx, focus),
            _ => {}
        }
    }

    #[cfg(feature = "visual-test")]
    pub(in crate::desktop) fn bin_fixture_status(&self) -> &'static str {
        match self.clips.bin {
            BinStatus::Confirming if self.clips.dialog.destructive => "confirm",
            BinStatus::Confirming => "cancel",
            other => other.label(),
        }
    }

    pub(in crate::desktop) fn bin_dialog(&mut self, dark: bool, motion: &mut motion::Motion) -> El {
        let size = self.page_size();
        if self.clips.dialog.backdrop.is_none() {
            let page = ui::view(self, dark, motion);
            self.clips.dialog.backdrop = blurred(page, size, dark);
        }
        let mut root = col()
            .key("bin-dialog")
            .w_full()
            .h_full()
            .clip_rounded(8.)
            .fill(Theme::new(dark).panel);
        if let Some(bg) = &self.clips.dialog.backdrop {
            root = root.child(el().size(size.0, size.1).pixels(bg));
        }
        let scrim = if dark {
            rgb(0x020617).alpha(0.56)
        } else {
            rgb(0x0f172a).alpha(0.28)
        };
        root.child(
            col()
                .absolute()
                .left(0.)
                .top(0.)
                .w_full()
                .h_full()
                .fill(scrim)
                .key("bin-dismiss")
                .on_press(|s, tx| s.finish_bin(tx, false)),
        )
        .child(
            col()
                .absolute()
                .left(0.)
                .top(0.)
                .w_full()
                .h_full()
                .center()
                .child(card(dark, self.clips.dialog.destructive)),
        )
    }
}

// CPUI's software renderer has no backdrop filter. Render the inert page once,
// keeping the blurred bitmap only while consent is pending.
fn blurred(page: El, (w, h): (f32, f32), dark: bool) -> Option<cpui::Bitmap> {
    struct Page(El);
    impl cpui::App for Page {
        fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
            self.0
                .still()
                .draw_inner(ui, None, &mut Tx::default(), false);
        }
    }
    let mut buf = cpui::Offscreen::with_fonts(w, h, 1., &host::fonts()).ok()?;
    let mut ctx = cpui::Context::new(ui::native_theme(dark));
    ctx.frame(&mut buf, &mut Page(page));
    let snap = buf.snapshot();
    let pixels = snap
        .pixels
        .iter()
        .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255])
        .collect();
    let src = image::RgbaImage::from_raw(snap.width, snap.height, pixels)?;
    let image = image::imageops::fast_blur(&src, 4.);
    cpui::Bitmap::from_rgba(snap.width, snap.height, image.into_raw())
}

fn card(dark: bool, destructive: bool) -> El {
    let c = |light, night| rgb(if dark { night } else { light });
    let panel = c(0xffffff, 0x1e293b);
    let ink = c(0x0f172a, 0xf8fafc);
    let sub = c(0x64748b, 0x94a3b8);
    let danger = rgb(0xdc2626);
    let title = row()
        .h(39.)
        .center_y()
        .gap(12.)
        .child(
            el().size(36., 36.)
                .center()
                .radius(10.)
                .fill(if dark {
                    danger.alpha(0.18)
                } else {
                    rgb(0xfef2f2)
                })
                .child(icon(&DELETE_FOREVER, 20.).color(c(0xdc2626, 0xf87171))),
        )
        .child(
            col()
                .gap(2.)
                .child(label("清空回收站", 15., 600., ink))
                .child(label("确认永久清理本地所有驱动器", 12., 400., sub)),
        );
    let warning = row()
        .w_full()
        .h(40.)
        .px(12.)
        .center_y()
        .radius(8.)
        .fill(if dark {
            rgb(0xe11d48).alpha(0.12)
        } else {
            rgb(0xfff1f2)
        })
        .border(1., rgb(0xfecdd3).alpha(if dark { 0.24 } else { 1. }))
        .child(label(
            "此操作将永久清空所有驱动器的回收站内容，且无法撤销。",
            12.,
            400.,
            c(0x9f1239, 0xfda4af),
        ));
    let cancel = row()
        .key("bin-cancel")
        .h(34.)
        .px(14.)
        .gap(6.)
        .center()
        .radius(8.)
        .fill(c(0xf8fafc, 0x334155))
        .border(1., c(0xe2e8f0, 0x475569))
        .hover(c(0xf1f5f9, 0x475569))
        .child(label("取消", 13., 500., ink))
        .child(
            row()
                .center()
                .h(20.)
                .px(6.)
                .radius(4.)
                .fill(panel)
                .border(1., c(0xcbd5e1, 0x475569))
                .child(label("Esc", 11., 500., sub)),
        )
        .on_press(|s, tx| s.finish_bin(tx, false));
    let confirm = row()
        .key("bin-confirm")
        .h(34.)
        .px(14.)
        .center()
        .radius(8.)
        .fill(danger)
        .hover(rgb(0xb91c1c))
        .child(label("确认清空", 13., 500., rgb(0xffffff)))
        .on_press(|s, tx| s.finish_bin(tx, true));
    let ring = |button, focus| {
        el().center()
            .padding(4.)
            .radius(12.)
            .border(
                2.,
                if focus {
                    c(0xff7eb6, 0xe11d74)
                } else {
                    panel.alpha(0.)
                },
            )
            .child(button)
    };
    let actions = row()
        .w_full()
        .h(42.)
        .offset(4., 0.)
        .center_y()
        .child(spacer())
        .child(ring(cancel, !destructive))
        .child(ring(confirm, destructive));
    col()
        .key("bin-card")
        .w(380.)
        .padding(20.)
        .radius(14.)
        .shadow(40., 20., rgb(0x0f172a).alpha(0.18))
        .fill(panel)
        .border(1., c(0xe2e8f0, 0x334155))
        .child(title)
        .child(el().h(16.))
        .child(warning)
        .child(el().h(12.))
        .child(actions)
        .on_press(|_, _| {})
}
