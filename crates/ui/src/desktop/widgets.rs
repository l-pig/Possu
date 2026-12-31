//! Shared search and settings controls. CPUI owns layout, input, hit testing and painting.
use super::*;
use cpui::{Bitmap, Style, Ui};

pub(super) fn fixed_title_bar<'u, 'a>(ui: &'u mut Ui<'a>, style: Style) -> cpui::Container<'u, 'a> {
    // CPUI dispatches title-bar maximize on primary release, even for a
    // non-resizable window. Keep the same hit target but skip that dispatch.
    let released = ui.input().released;
    ui.container(style).when(!released, |bar| bar.drag_window())
}

pub struct Icon {
    pub name: &'static str,
    pub path: IconPath,
}
pub struct IconStroke {
    pub data: &'static str,
    pub width: f32,
    pub offset: (f32, f32),
}
pub enum IconPath {
    Material(fn() -> &'static str),
    Outline18(&'static [IconStroke]),
}
pub(super) fn draw_icon(ui: &mut Ui<'_>, g: &Icon, w: f32, h: f32, color: Color) {
    paint_icon(ui, g, w, h, color, 0.);
}
pub(super) fn draw_picker_icon(ui: &mut Ui<'_>, g: &Icon, w: f32, h: f32, color: Color) {
    // Material Outlined 400 has 60-unit stems on its 960-unit grid.
    // The picker calls for 1.5 logical pixels, including at 1x.
    paint_icon(ui, g, w, h, color, (1.5 - 60. * w / 960.).max(0.));
}
fn paint_icon(ui: &mut Ui<'_>, g: &Icon, w: f32, h: f32, color: Color, extra: f32) {
    use zeno::{Command, PathData};
    let path = |data: &str, view: f32, offset: (f32, f32)| {
        let mut path = cpui::Path::new();
        let x = |v: f32| (v + offset.0) * w / view;
        let y = |v: f32| (v + offset.1) * h / view;
        for command in data.commands() {
            match command {
                Command::MoveTo(a) => path.move_to(x(a.x), y(a.y)),
                Command::LineTo(a) => path.line_to(x(a.x), y(a.y)),
                Command::QuadTo(a, b) => path.quad_to(x(a.x), y(a.y), x(b.x), y(b.y)),
                Command::CurveTo(a, b, c) => {
                    path.cubic_to(x(a.x), y(a.y), x(b.x), y(b.y), x(c.x), y(c.y))
                }
                Command::Close => path.close(),
            };
        }
        path
    };
    ui.canvas(w, h)
        .pointer_events_none()
        .paint(|p| match g.path {
            IconPath::Material(svg) => {
                let Some((_, data)) = svg().split_once(" d=\"") else {
                    return;
                };
                let data = data.split('"').next().unwrap_or_default();
                let glyph = path(data, 960., (0., 960.));
                p.fill_path(&glyph, cpui::FillRule::NonZero, color);
                if extra > 0. {
                    let stroke = cpui::StrokeStyle::new(extra).join(cpui::LineJoin::Round);
                    p.stroke_path(&glyph, stroke, color);
                }
            }
            IconPath::Outline18(parts) => {
                for part in parts {
                    let stroke = cpui::StrokeStyle::new(part.width * w / 18.)
                        .cap(cpui::LineCap::Round)
                        .join(cpui::LineJoin::Round);
                    p.stroke_path(&path(part.data, 18., part.offset), stroke, color);
                }
            }
        });
}
pub struct TextEdit {
    pub text: String,
    pub focused: bool,
}
impl TextEdit {
    pub fn new(v: &str) -> Self {
        Self {
            text: v.into(),
            focused: false,
        }
    }
    pub fn clear(&mut self) {
        self.text.clear()
    }
}
#[derive(Clone, Copy)]
pub struct TextStyle(f32, f32);
impl TextStyle {
    pub fn new(size: f32, weight: f32) -> Self {
        Self(size, weight)
    }
}
type Action = Box<dyn FnOnce(&mut Launcher, &mut Tx)>;
type Edit = fn(&mut Launcher) -> &mut TextEdit;
#[derive(Default)]
pub struct El {
    style: Style,
    transform: Option<(f32, f32, f32)>,
    row: bool,
    grow: bool,
    scroll: bool,
    drag: bool,
    key: String,
    label: String,
    children: Vec<El>,
    hover: Option<Color>,
    lift: bool,
    pressed: Option<Color>,
    click: Option<Action>,
    caption: Option<String>,
    font: Option<TextStyle>,
    color: Option<Color>,
    wrap: bool,
    highlight: Option<(usize, usize, Color)>,
    image: Option<Bitmap>,
    glyph: Option<&'static Icon>,
    size: Option<(f32, f32)>,
    edit: Option<Edit>,
    placeholder: String,
    change: Option<Action>,
    submit: Option<Action>,
}
pub fn col() -> El {
    El {
        style: Style::column(),
        ..Default::default()
    }
}
pub fn row() -> El {
    El {
        style: Style::row(),
        row: true,
        ..Default::default()
    }
}
pub fn el() -> El {
    col()
}
pub fn spacer() -> El {
    col().grow(1.)
}
pub fn text(v: String) -> El {
    El {
        caption: Some(v),
        ..col()
    }
}
pub fn text_input(_: &TextEdit, font: TextStyle) -> El {
    col().font(font)
}
pub fn icon(g: &'static Icon, size: f32) -> El {
    El {
        glyph: Some(g),
        ..el().size(size, size)
    }
}
macro_rules! style {
 ($name:ident,$method:ident,$($arg:ident:$ty:ty),*)=>{pub fn $name(mut self,$($arg:$ty),*)->Self{self.style=self.style.$method($($arg),*);self}};
}
impl El {
    style!(absolute, absolute,);
    style!(shadow,shadow,blur:f32,y:f32,color:Color);
    style!(left,left,x:f32);
    style!(top,top,y:f32);
    // The outgoing frame is paint-only. Never replay callbacks against a new result set.
    pub fn still(&self) -> Self {
        Self {
            style: self.style,
            transform: self.transform,
            row: self.row,
            grow: self.grow,
            scroll: self.scroll,
            key: self.key.clone(),
            children: self.children.iter().map(Self::still).collect(),
            caption: self.caption.clone(),
            font: self.font,
            color: self.color,
            wrap: self.wrap,
            highlight: self.highlight,
            image: self.image.clone(),
            glyph: self.glyph,
            size: self.size,
            ..Default::default()
        }
    }
    style!(w,w,w:f32);
    style!(max_w,max_w,w:f32);
    style!(offset,offset,x:f32,y:f32);
    style!(opacity,opacity,a:f32);
    pub fn transform(mut self, scale: f32, x: f32, y: f32) -> Self {
        self.transform = Some((scale, x, y));
        self
    }
    style!(h,h,h:f32);
    style!(w_full, w_fill,);
    style!(h_full, h_fill,);
    style!(gap,gap,n:f32);
    style!(fill,bg,c:Color);
    style!(padding,p,n:f32);
    style!(px,px,n:f32);
    style!(radius,rounded,r:f32);
    style!(border,border,w:f32,c:Color);
    pub fn size(mut self, w: f32, h: f32) -> Self {
        self.size = Some((w, h));
        self.w(w).h(h)
    }
    pub fn center_y(mut self) -> Self {
        self.style = if self.row {
            self.style.items_center()
        } else {
            self.style.justify_center()
        };
        self
    }
    pub fn center(mut self) -> Self {
        self.style = self.style.items_center().justify_center();
        self
    }
    pub fn clip_rounded(mut self, r: f32) -> Self {
        self.style = self.style.rounded(r).overflow_hidden();
        self
    }
    pub fn grow(mut self, _: f32) -> Self {
        self.grow = true;
        self
    }
    pub fn scroll(mut self) -> Self {
        self.scroll = true;
        self
    }
    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = key.into();
        self
    }
    pub fn label(mut self, v: impl Into<String>) -> Self {
        self.label = v.into();
        self
    }
    pub fn child(mut self, v: El) -> Self {
        self.children.push(v);
        self
    }
    pub fn hover_lift(mut self, enabled: bool) -> Self {
        self.lift = enabled;
        self
    }
    pub fn hover(mut self, c: Color) -> Self {
        self.hover = Some(c);
        self
    }
    pub fn press(mut self, c: Color) -> Self {
        self.pressed = Some(c);
        self
    }
    pub fn color(mut self, c: Color) -> Self {
        self.color = Some(c);
        self
    }
    pub fn font(mut self, f: TextStyle) -> Self {
        self.font = Some(f);
        self
    }
    pub fn wrap_anywhere(mut self) -> Self {
        self.wrap = true;
        self
    }
    pub fn highlight(mut self, a: usize, b: usize, c: Color) -> Self {
        self.highlight = Some((a, b, c));
        self
    }
    pub fn window_drag(mut self) -> Self {
        self.drag = true;
        self
    }
    pub fn pixels(mut self, b: &Bitmap) -> Self {
        self.image = Some(b.clone());
        self
    }
    pub fn on_press(mut self, f: impl FnOnce(&mut Launcher, &mut Tx) + 'static) -> Self {
        self.click = Some(Box::new(f));
        self
    }
    pub fn on_edit(mut self, e: Edit) -> Self {
        self.edit = Some(e);
        self
    }
    pub fn placeholder(mut self, v: &str, _: Color) -> Self {
        self.placeholder = v.into();
        self
    }
    pub fn on_input_change(mut self, f: impl FnOnce(&mut Launcher, &mut Tx) + 'static) -> Self {
        self.change = Some(Box::new(f));
        self
    }
    pub fn on_submit(mut self, f: impl FnOnce(&mut Launcher, &mut Tx) + 'static) -> Self {
        self.submit = Some(Box::new(f));
        self
    }
    pub fn draw(self, ui: &mut Ui<'_>, s: &mut Launcher, tx: &mut Tx, parent_row: bool) {
        self.draw_inner(ui, Some(s), tx, parent_row)
    }
    pub(super) fn draw_inner(
        self,
        ui: &mut Ui<'_>,
        s: Option<&mut Launcher>,
        tx: &mut Tx,
        parent_row: bool,
    ) {
        if self.key.is_empty() {
            self.paint(ui, s, tx, parent_row)
        } else {
            ui.key(self.key.clone(), |ui| self.paint(ui, s, tx, parent_row))
        }
    }
    fn paint(
        mut self,
        ui: &mut Ui<'_>,
        mut s: Option<&mut Launcher>,
        tx: &mut Tx,
        parent_row: bool,
    ) {
        let color = self.color.unwrap_or(Color::hex(0));
        let TextStyle(size, weight) = self.font.unwrap_or(TextStyle(14., 400.));
        if self.grow {
            self.style = if parent_row {
                self.style.w_fill()
            } else {
                self.style.h_fill()
            };
        }
        if let (Some(edit), Some(s)) = (self.edit, s.as_deref_mut()) {
            let input = edit(s);
            let focus = input.focused || tx.focus.as_deref() == Some(&self.key);
            input.focused = false;
            let response = ui
                .column()
                .style(self.style)
                .text_size(size)
                .text_color(color)
                .children(|ui| {
                    let field = ui.text_input(&mut input.text);
                    if tx.block_text {
                        field.read_only()
                    } else {
                        field
                    }
                    .w_fill()
                    .unframed()
                    .placeholder(&self.placeholder)
                    .response()
                });
            #[cfg(feature = "visual-test")]
            if crate::visual() {
                let r = response.rect();
                tx.targets
                    .insert(self.key.clone(), (r.x + r.w / 2., r.y + r.h / 2.));
            }
            if focus {
                tx.focus = None;
                ui.focus(&response);
            }
            if self.key == "search" {
                tx.editing_query = response.focused();
                tx.caret = ui.text_selection(&response).map(|s| s.caret);
                tx.query_selected = response.focused()
                    && ui
                        .text_selection(&response)
                        .is_some_and(|sel| !sel.range().is_empty());
            }
            if response.changed()
                && let Some(f) = self.change
            {
                f(s, tx);
                ui.request_repaint();
            }
            if response.submitted()
                && let Some(f) = self.submit
            {
                f(s, tx);
                ui.request_repaint();
            }
            return;
        }
        if let Some((w, h)) = self.size {
            if let Some(g) = self.glyph {
                draw_icon(ui, g, w, h, color);
                return;
            }
            if let Some(image) = self.image {
                ui.image(&image).size(w, h);
                return;
            }
        }
        let into = !self.key.is_empty() && tx.scroll.as_deref() == Some(&self.key);
        if self.lift {
            let over = tx.lifted.as_deref() == Some(self.key.as_str());
            let lift = ui.animate_with(
                "hover-lift",
                over as u8 as f32,
                cpui::Motion::new(0.28).cubic_bezier(0.22, 1., 0.36, 1.),
            );
            self.style = self
                .style
                .offset(0., -lift)
                .ring(1., Color::hex(brand::BRAND).alpha(0.35 * lift));
        }
        let mut container = if self.scroll {
            ui.scroll().style(self.style)
        } else if self.drag {
            fixed_title_bar(ui, self.style)
        } else {
            ui.container(self.style)
        };
        if let Some((scale, x, y)) = self.transform {
            container = container.scale(scale).translate(x, y);
        }
        if let Some(c) = self.hover {
            container = container.hover(|s| s.bg(c));
        }
        if let Some(c) = self.pressed {
            container = container.active(|s| s.bg(c));
        }
        let build = |ui: &mut Ui<'_>| {
            if let Some(v) = self.caption {
                let weight = if weight >= 600. {
                    cpui::FontWeight::SEMIBOLD
                } else if weight >= 500. {
                    cpui::FontWeight::MEDIUM
                } else {
                    cpui::FontWeight::NORMAL
                };
                if let Some((a, b, c)) = self.highlight {
                    ui.rich_text::<()>(|r| {
                        r.text(&v[..a]).font_weight(weight).text_color(color);
                        r.text(&v[a..b]).font_weight(weight).text_color(c);
                        r.text(&v[b..]).font_weight(weight).text_color(color);
                    })
                    .text_size(size)
                    .truncate();
                } else {
                    let txt = ui
                        .text(v)
                        .text_size(size)
                        .text_color(color)
                        .font_weight(weight);
                    if !self.wrap {
                        txt.truncate();
                    }
                }
            }
            for child in self.children {
                child.draw_inner(ui, s.as_deref_mut(), tx, self.row);
            }
        };
        if self.lift || self.drag || self.click.is_some() || into || !self.label.is_empty() {
            let (_, response) = container.children_with_response(build);
            if self.lift && response.hovered() {
                if tx.lifted.as_deref() != Some(self.key.as_str()) {
                    tx.lifted = Some(self.key.clone());
                    ui.request_repaint();
                }
            } else if tx.lifted.as_deref() == Some(self.key.as_str()) {
                tx.lifted = None;
                ui.request_repaint();
            }
            #[cfg(feature = "visual-test")]
            if crate::visual() {
                let r = response.rect();
                tx.targets
                    .insert(self.key.clone(), (r.x + r.w / 2., r.y + r.h / 2.));
            }
            if into {
                ui.scroll_into_view(&response);
                tx.scroll = None;
            }
            if !self.label.is_empty() {
                ui.tooltip(&response, &self.label);
            }
            if (response.clicked() || response.double_clicked())
                && let Some(f) = self.click
                && let Some(s) = s
            {
                tx.double_click = response.double_clicked();
                f(s, tx);
                tx.double_click = false;
                ui.request_repaint();
            }
        } else {
            container.children(build);
        }
    }
}

#[test]
fn title_bar_moves_without_maximizing() {
    #[derive(Default)]
    struct Window {
        bar_double: bool,
        item_double: bool,
    }
    impl cpui::App for Window {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let (_, bar) =
                fixed_title_bar(ui, Style::row().w_fill().h(40)).children_with_response(|_| {});
            self.bar_double |= bar.double_clicked();
            let (_, item) = ui.row().w_fill().h(40).children_with_response(|_| {});
            self.item_double |= item.double_clicked();
        }
    }
    let mut app = Window::default();
    let mut ctx = cpui::Context::new(cpui::Theme::light());
    let mut target = cpui::Offscreen::new(240., 120., 1.).unwrap();
    ctx.frame(&mut target, &mut app);
    let mut now = std::time::Instant::now();
    for y in [20., 60.] {
        ctx.input.pointer = Some((30., y));
        for down in [true, false, true, false] {
            now += std::time::Duration::from_millis(40);
            ctx.input.time = Some(now);
            ctx.input.down = down;
            ctx.input.pressed = down;
            ctx.input.released = !down;
            let out = ctx.frame(&mut target, &mut app);
            assert!(!out.title_bar_double_click && out.window_maximized.is_none());
        }
    }
    assert!(app.bar_double && app.item_double);
    ctx.input.pointer = Some((30., 20.));
    ctx.input.secondary = true;
    assert_eq!(
        ctx.frame(&mut target, &mut app).window_menu,
        Some((30., 20.))
    );
    ctx.input.pressed = true;
    ctx.input.down = true;
    ctx.frame(&mut target, &mut app);
    ctx.input.pointer = Some((55., 20.));
    assert!(ctx.frame(&mut target, &mut app).drag_window);
}
