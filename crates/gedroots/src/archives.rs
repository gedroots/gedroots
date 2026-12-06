//! Archives window: the archive viewers in a browser of GEDRoots' own, beside the tree.
//!
//! One window for the whole app (Window › Archives), where the tree's web links and the Research
//! page's links open. The page is drawn by the system's web engine (WKWebView on macOS, WebView2
//! on Windows, WebKitGTK on Linux with the `webkit` feature), as a child of the window, below a bar
//! drawn by GPUI: nothing of GPUI may float over the page, since the page is drawn on top.
//!
//! What it does for genealogy:
//! - the reuse conditions that archive viewers ask to accept are accepted for the user (Antonin,
//!   2026-12-04), silently; captchas and sign-ins stay the user's;
//! - **Enter Record…** takes the record's image from the viewer, at full size when the viewer serves
//!   IIIF, and opens Record Entry in the tree's window with it; the page's address becomes the
//!   record's web link when the record is saved.
//!
//! Without an embedded engine (Linux without the `webkit` feature, or a Wayland session, where a
//! web view cannot sit inside a window that GTK did not create), the links open in the system's
//! browser.

use crate::t;
use crate::theme;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Disableable, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use serde::Deserialize;

/// Does this build embed a web engine?
pub const EMBEDDED: bool =
    cfg!(any(target_os = "macos", target_os = "windows", all(target_os = "linux", feature = "webkit")));

/// Height of the bar above the page.
const BAR: f32 = 44.;
/// Height of the address field and of Enter Record….
const FIELD: f32 = 28.;

/// Opens `url` in the Archives window, or in the system's browser when this build or session has
/// no embedded engine. The links of the tree go through here.
pub fn open_url(url: &str, cx: &mut App) {
    open(Some(url.to_string()), cx);
}

/// Window › Archives: brings the window to the front (on its last page), or opens it on `url`.
pub fn open(url: Option<String>, cx: &mut App) {
    if let Some((handle, view)) = cx.try_global::<Open>().and_then(|o| o.0.clone()) {
        let shown = cx.update_window(handle, |_, window, cx| {
            if let Some(url) = &url {
                let _ = view.update(cx, |a, cx| a.load(url, window, cx));
            }
            window.activate_window();
        });
        if shown.is_ok() && view.upgrade().is_some() {
            return;
        }
    }
    if !EMBEDDED {
        return fallback(url, cx);
    }
    let mac = cfg!(target_os = "macos");
    let bounds = Bounds::centered(None, size(px(1200.), px(860.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(640.), px(420.))),
        titlebar: Some(TitlebarOptions {
            title: Some(t!("archives.title").into_owned().into()),
            appears_transparent: mac,
            traffic_light_position: mac.then(|| point(px(14.), px(15.))),
        }),
        ..Default::default()
    };
    let start = url.clone();
    let opened = gpui_kit::open_window(options, cx, move |window, cx| cx.new(|cx| Archives::new(start, window, cx)));
    let Ok((handle, view)) = opened else { return fallback(url, cx) };
    // No web view could be made (a Wayland session…): the system's browser instead.
    if view.read(cx).page.is_none() {
        let _ = cx.update_window(handle, |_, window, _| window.remove_window());
        return fallback(url, cx);
    }
    cx.set_global(Open(Some((handle, view.downgrade()))));
}

fn fallback(url: Option<String>, cx: &mut App) {
    if let Some(url) = url {
        cx.open_url(&url);
    }
}

/// The open Archives window, if any.
#[derive(Default)]
struct Open(Option<(AnyWindowHandle, WeakEntity<Archives>)>);

impl Global for Open {}

/// What the page tells the app (only the embedded engine sends them).
#[cfg_attr(
    not(any(target_os = "macos", target_os = "windows", all(target_os = "linux", feature = "webkit"))),
    allow(dead_code)
)]
enum PageEvent {
    /// A page finished loading, at this address.
    Loaded(String),
    Title(String),
    /// A page asked for a new window: it opens here instead.
    NewWindow(String),
    /// A message of the scripts below ([`Message`]).
    Message(String),
}

/// Messages of the scripts injected in the pages.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Message {
    /// The record's image (base64), or why there is none.
    Capture {
        ok: bool,
        #[serde(default)]
        via: String,
        #[serde(default)]
        mime: String,
        #[serde(default)]
        data: String,
        #[serde(default)]
        error: String,
        /// An image the page shows but its scripts may not read (another site without CORS):
        /// the app downloads it.
        #[serde(default)]
        url: String,
    },
}

pub struct Archives {
    page: Option<engine::Page>,
    address: Entity<InputState>,
    title: String,
    url: String,
    /// The address field shows the address being typed; otherwise, the archive and the register.
    editing: bool,
    /// Enter Record… is getting the image.
    capturing: bool,
    message: Option<(SharedString, bool)>,
    _subs: Vec<Subscription>,
    _tasks: Vec<Task<()>>,
}

impl Archives {
    fn new(url: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let address = cx.new(|cx| InputState::new(window, cx).placeholder(t!("archives.address")));
        let (tx, rx) = async_channel::unbounded::<PageEvent>();
        let start = url.clone().unwrap_or_else(|| "about:blank".into());
        let page = match engine::Page::new(&start, window, tx) {
            Ok(p) => Some(p),
            Err(e) => {
                eprintln!("archives: no web view ({e})");
                None
            }
        };
        let mut tasks = Vec::new();
        tasks.push(cx.spawn_in(window, async move |this, cx| {
            while let Ok(ev) = rx.recv().await {
                if this.update_in(cx, |a, window, cx| a.on_page(ev, window, cx)).is_err() {
                    break;
                }
            }
        }));
        if let Some(t) = engine::pump(cx) {
            tasks.push(t);
        }
        let subs = vec![
            cx.subscribe_in(&address, window, |this, input, ev: &InputEvent, window, cx| match ev {
                InputEvent::PressEnter { .. } => {
                    let typed = input.read(cx).value().to_string();
                    if let Some(url) = typed_url(&typed) {
                        this.load(&url, window, cx);
                    }
                    this.stop_editing(window, cx);
                }
                InputEvent::Blur => this.stop_editing(window, cx),
                _ => {}
            }),
            cx.observe_window_appearance(window, |_, window, cx| theme::sync(window, cx)),
        ];
        Self {
            page,
            address,
            title: String::new(),
            url: url.unwrap_or_default(),
            editing: false,
            capturing: false,
            message: None,
            _subs: subs,
            _tasks: tasks,
        }
    }

    fn load(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = &self.page {
            p.load(url);
        }
        self.url = url.to_string();
        self.address.update(cx, |s, cx| s.set_value(url.to_string(), window, cx));
        self.message = None;
        cx.notify();
    }

    /// A click on the address: the whole address, selected, to copy or replace.
    fn edit_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing = true;
        self.address.update(cx, |s, cx| s.focus(window, cx));
        // Once the field is drawn.
        let address = self.address.clone();
        window.on_next_frame(move |window, cx| address.update(cx, |s, cx| s.select_all(window, cx)));
        cx.notify();
    }

    fn stop_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing {
            self.editing = false;
            let url = self.url.clone();
            self.address.update(cx, |s, cx| s.set_value(url, window, cx));
            cx.notify();
        }
    }

    fn on_page(&mut self, ev: PageEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            PageEvent::Loaded(url) => {
                self.url = url.clone();
                if !self.address.read(cx).focus_handle(cx).is_focused(window) {
                    self.address.update(cx, |s, cx| s.set_value(url, window, cx));
                }
                cx.notify();
            }
            PageEvent::Title(title) => {
                self.title = title;
                cx.notify();
            }
            PageEvent::NewWindow(url) => self.load(&url, window, cx),
            PageEvent::Message(json) => match serde_json::from_str::<Message>(&json) {
                Ok(Message::Capture { ok, url, .. }) if ok && !url.is_empty() => {
                    let task = cx.background_executor().spawn(async move { download_image(&url) });
                    cx.spawn(async move |this, cx| {
                        let got = task.await;
                        let _ = this.update(cx, |this, cx| {
                            this.capturing = false;
                            match got {
                                Ok((bytes, format)) => this.enter_record(&bytes, format, "file", cx),
                                Err(e) => this.message = Some((t!("archives.capture_failed", error = e).into(), true)),
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                }
                Ok(Message::Capture { ok, via, mime, data, error, .. }) => {
                    self.capturing = false;
                    match ok.then(|| image_of(&mime, &data)).flatten() {
                        Some((bytes, format)) => self.enter_record(&bytes, format, &via, cx),
                        None if error.is_empty() => self.message = Some((t!("archives.no_image").into(), true)),
                        None => self.message = Some((t!("archives.capture_failed", error = error).into(), true)),
                    }
                }
                Err(_) => {}
            },
        }
        cx.notify();
    }

    /// Hands the image to Record Entry in the window of the tree last in front.
    fn enter_record(&mut self, bytes: &[u8], format: ImageFormat, via: &str, cx: &mut Context<Self>) {
        let path = match crate::pasted::store(bytes, format) {
            Ok(p) => p,
            Err(e) => {
                self.message = Some((t!("archives.capture_failed", error = e).into(), true));
                return;
            }
        };
        let Some((window, ws)) = crate::windows::front_workspace(cx) else {
            self.message = Some((t!("archives.no_tree").into(), true));
            return;
        };
        let url = self.url.clone();
        let _ = cx.update_window(window, |_, window, cx| {
            let _ = ws.update(cx, |ws, cx| ws.enter_record_from_page(vec![path], url, window, cx));
        });
        crate::windows::bring_to_front(window, cx);
        self.message =
            Some((if via == "screen" { t!("archives.taken_screen") } else { t!("archives.taken") }.into(), false));
    }

    fn capture(&mut self, cx: &mut Context<Self>) {
        let Some(p) = &self.page else { return };
        if let Some(url) = p.url() {
            self.url = url;
        }
        self.capturing = true;
        self.message = None;
        p.run(engine::CAPTURE_JS);
        cx.notify();
    }

    fn render_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mac = cfg!(target_os = "macos");
        let can = self.page.is_some();
        h_flex()
            .h(px(BAR))
            .flex_none()
            .w_full()
            // macOS: the traffic lights sit in the bar.
            .pl(px(if mac { 84. } else { 10. }))
            .pr(px(10.))
            .gap_1()
            .items_center()
            .bg(theme::panel())
            .border_b_1()
            .border_color(theme::border())
            .child(
                Button::new("archives-back")
                    .ghost()
                    .small()
                    .icon(IconName::ChevronLeft)
                    .tooltip(t!("archives.back"))
                    .disabled(!can)
                    .on_click(cx.listener(|this, _, _, _| {
                        if let Some(p) = &this.page {
                            p.run("history.back()");
                        }
                    })),
            )
            .child(
                Button::new("archives-forward")
                    .ghost()
                    .small()
                    .icon(IconName::ChevronRight)
                    .tooltip(t!("archives.forward"))
                    .disabled(!can)
                    .on_click(cx.listener(|this, _, _, _| {
                        if let Some(p) = &this.page {
                            p.run("history.forward()");
                        }
                    })),
            )
            .child(div().flex_1().min_w_0().px_1().child(if self.editing || self.url.is_empty() {
                Input::new(&self.address).small().h(px(FIELD)).px(px(10.)).rounded(theme::RADIUS_SM).into_any_element()
            } else {
                self.render_place(cx).into_any_element()
            }))
            .child(
                Button::new("archives-enter")
                    .small()
                    .h(px(FIELD))
                    .px_3()
                    .rounded(theme::RADIUS_SM)
                    .label(t!("archives.enter_record"))
                    .loading(self.capturing)
                    .disabled(!can || self.capturing)
                    .on_click(cx.listener(|this, _, _, cx| this.capture(cx))),
            )
    }
}

impl Archives {
    /// The address at rest, as a genealogist reads it: the archive, then the register (from the
    /// page's title), the rest of the title quieter. A click shows the address itself.
    fn render_place(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let place = Place::of(&self.url, &self.title);
        h_flex()
            .id("archives-place")
            .h(px(FIELD))
            .px(px(10.))
            .gap_2()
            .overflow_hidden()
            .whitespace_nowrap()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(theme::field_border())
            // As the field drawn when typing.
            .bg(theme::bg())
            .cursor_text()
            .tooltip({
                let url = self.url.clone();
                move |window, cx| gpui_kit::component::tooltip::Tooltip::new(url.clone()).build(window, cx)
            })
            // On release, so that the click does not place the caret in the field it opens.
            .on_click(cx.listener(|this, _, window, cx| this.edit_address(window, cx)))
            .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(place.source))
            .when_some(place.register, |d, register| {
                d.child(div().flex_none().text_color(theme::border_strong()).child("›"))
                    .child(div().flex_shrink(1.).min_w_0().overflow_hidden().text_ellipsis().child(register))
            })
            .when_some(place.detail, |d, detail| {
                d.child(
                    div()
                        .flex_shrink(1.)
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .text_color(theme::muted())
                        .child(detail),
                )
            })
    }
}

/// The address field at rest.
#[derive(Debug, PartialEq)]
struct Place {
    /// The archive: named in the page's title, or by the Atlas from the site's address, or the
    /// site's domain.
    source: String,
    /// The first part of the title (the register, in archive viewers).
    register: Option<String>,
    /// The rest of the title (the call number…).
    detail: Option<String>,
}

impl Place {
    fn of(url: &str, title: &str) -> Place {
        let host = host(url);
        let mut title = title.to_string();
        for sep in [" | ", " – ", " — "] {
            title = title.replace(sep, " - ");
        }
        let parts: Vec<&str> = title
            .split(" - ")
            .map(|p| p.trim().trim_end_matches('…').trim())
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>();
        // Words that name an archive service, in the languages of the Atlas.
        let archive = |p: &str| {
            let l = p.to_lowercase();
            ["archiv", "arkiv", "arquiv", "archief", "arhiv", "archiw"].iter().any(|w| l.contains(w))
        };
        let named = parts.iter().position(|p| archive(p) && parts.len() > 1);
        let source = match named {
            Some(i) => parts[i].to_string(),
            None => atlas_region(&host).unwrap_or_else(|| host.clone()),
        };
        let rest: Vec<&str> = parts
            .iter()
            .enumerate()
            .filter(|(i, p)| Some(*i) != named && !p.to_lowercase().contains(&host) && **p != source)
            .map(|(_, p)| *p)
            .collect();
        let register = rest.first().map(|s| s.to_string());
        let detail = (rest.len() > 1).then(|| rest[1..].join(" · "));
        Place { source, register, detail }
    }
}

/// `https://www.archives.marne.fr/ark:/…` → `archives.marne.fr`.
fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    let host = host.split(':').next().unwrap_or("");
    host.strip_prefix("www.").unwrap_or(host).to_lowercase()
}

/// The region whose archives the Atlas lists at this site: “Marne” for `archives.marne.fr`.
fn atlas_region(site: &str) -> Option<String> {
    gedcom::atlas::countries().iter().find_map(|c| {
        c.archives
            .iter()
            .find(|a| host(&a.url) == site)
            .map(|a| a.region.first().cloned().unwrap_or_else(|| c.name.clone()))
    })
}

impl Render for Archives {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let message = self.message.clone();
        // Below the bar (and the message, when there is one), the page.
        let top = BAR + if message.is_some() { 26. } else { 0. };
        if let Some(p) = &self.page {
            p.place(top, window.viewport_size());
        }
        v_flex()
            .size_full()
            .bg(theme::bg())
            .text_color(theme::text())
            .text_sm()
            .child(self.render_bar(cx))
            .when_some(message, |d, (text, error)| {
                d.child(
                    div()
                        .h(px(26.))
                        .flex_none()
                        .px_4()
                        .flex()
                        .items_center()
                        .text_xs()
                        .text_color(if error { theme::danger() } else { theme::muted() })
                        .child(text),
                )
            })
            .when(self.page.is_none(), |d| {
                d.child(
                    div()
                        .flex_1()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(theme::muted())
                        .child(t!("archives.unavailable")),
                )
            })
    }
}

/// What was typed in the address field, as an address: `archives.marne.fr` → `https://…`.
fn typed_url(typed: &str) -> Option<String> {
    let t = typed.trim();
    if t.is_empty() {
        return None;
    }
    if t.starts_with("http://") || t.starts_with("https://") {
        return Some(t.to_string());
    }
    (t.contains('.') && !t.contains(' ')).then(|| format!("https://{t}"))
}

/// The image sent by the capture script.
fn image_of(mime: &str, data: &str) -> Option<(Vec<u8>, ImageFormat)> {
    use base64::Engine;
    let format = format_of(mime)?;
    let bytes = base64::engine::general_purpose::STANDARD.decode(data).ok()?;
    (!bytes.is_empty()).then_some((bytes, format))
}

/// An image the page shows, downloaded by the app (blocking: off the interface thread).
fn download_image(url: &str) -> Result<(Vec<u8>, ImageFormat), String> {
    use std::io::Read;
    let agent = ureq::AgentBuilder::new().timeout(std::time::Duration::from_secs(60)).try_proxy_from_env(true).build();
    let resp = agent.get(url).call().map_err(|e| e.to_string())?;
    let mime = resp.content_type().to_string();
    let mut bytes = Vec::new();
    resp.into_reader().take(200 << 20).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    let format = format_of(&mime).ok_or_else(|| mime.clone())?;
    Ok((bytes, format))
}

fn format_of(mime: &str) -> Option<ImageFormat> {
    Some(match mime {
        "image/jpeg" | "image/jpg" => ImageFormat::Jpeg,
        "image/png" => ImageFormat::Png,
        "image/webp" => ImageFormat::Webp,
        "image/gif" => ImageFormat::Gif,
        "image/bmp" => ImageFormat::Bmp,
        "image/tiff" => ImageFormat::Tiff,
        _ => return None,
    })
}

/// The web engine, where there is one.
#[cfg(any(target_os = "macos", target_os = "windows", all(target_os = "linux", feature = "webkit")))]
mod engine {
    use super::PageEvent;
    use gpui_kit::*;
    use wry::dpi::{LogicalPosition, LogicalSize};
    use wry::raw_window_handle::{HandleError, HasWindowHandle, WindowHandle};
    use wry::{NewWindowResponse, PageLoadEvent, Rect, WebContext, WebView, WebViewBuilder};

    pub const INIT_JS: &str = include_str!("archives/init.js");
    pub const CAPTURE_JS: &str = include_str!("archives/capture.js");

    pub struct Page {
        view: WebView,
        _context: WebContext,
    }

    /// The window as wry wants it. On X11, GPUI gives an XCB handle and wry reads only the window
    /// number of an Xlib one: it is the same X window.
    struct Parent<'a>(&'a Window);

    impl HasWindowHandle for Parent<'_> {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            let raw = <Window as HasWindowHandle>::window_handle(self.0)?.as_raw();
            #[cfg(target_os = "linux")]
            if let wry::raw_window_handle::RawWindowHandle::Xcb(h) = raw {
                let xlib = wry::raw_window_handle::XlibWindowHandle::new(h.window.get().into());
                // SAFETY: the window outlives the web view, which the window's view owns.
                return Ok(unsafe { WindowHandle::borrow_raw(wry::raw_window_handle::RawWindowHandle::Xlib(xlib)) });
            }
            // SAFETY: as above.
            Ok(unsafe { WindowHandle::borrow_raw(raw) })
        }
    }

    impl Page {
        pub fn new(url: &str, window: &Window, tx: async_channel::Sender<PageEvent>) -> Result<Self, String> {
            #[cfg(target_os = "linux")]
            gtk::init().map_err(|e| e.to_string())?;
            // The archives' sign-ins and accepted conditions stay from one session to the next.
            let dir = dirs::data_dir().map(|d| d.join("GEDRoots").join("archives"));
            let mut context = WebContext::new(dir);
            let (t1, t2, t3, t4) = (tx.clone(), tx.clone(), tx.clone(), tx);
            let view = WebViewBuilder::new_with_web_context(&mut context)
                .with_url(url)
                .with_bounds(Rect {
                    position: LogicalPosition::new(0., super::BAR as f64).into(),
                    size: LogicalSize::new(800., 600.).into(),
                })
                .with_initialization_script(INIT_JS)
                .with_ipc_handler(move |req| {
                    let _ = t1.try_send(PageEvent::Message(req.into_body()));
                })
                .with_on_page_load_handler(move |ev, url| {
                    if matches!(ev, PageLoadEvent::Finished) {
                        let _ = t2.try_send(PageEvent::Loaded(url));
                    }
                })
                .with_document_title_changed_handler(move |title| {
                    let _ = t3.try_send(PageEvent::Title(title));
                })
                .with_new_window_req_handler(move |url, _| {
                    let _ = t4.try_send(PageEvent::NewWindow(url));
                    NewWindowResponse::Deny
                })
                .build_as_child(&Parent(window))
                .map_err(|e| e.to_string())?;
            Ok(Self { view, _context: context })
        }

        pub fn load(&self, url: &str) {
            let _ = self.view.load_url(url);
        }

        pub fn run(&self, js: &str) {
            let _ = self.view.evaluate_script(js);
        }

        /// The page's address now: some sites never finish loading (no load event).
        pub fn url(&self) -> Option<String> {
            self.view.url().ok().filter(|u| !u.is_empty())
        }

        /// Fills the window below `top`.
        pub fn place(&self, top: f32, size: Size<Pixels>) {
            let (w, h) = (f32::from(size.width) as f64, (f32::from(size.height) - top).max(0.) as f64);
            let _ = self.view.set_bounds(Rect {
                position: LogicalPosition::new(0., top as f64).into(),
                size: LogicalSize::new(w, h).into(),
            });
        }
    }

    /// Linux: WebKitGTK runs on GTK's loop, which GPUI does not turn: it is turned here while the
    /// window is open.
    pub fn pump(cx: &mut Context<super::Archives>) -> Option<Task<()>> {
        #[cfg(target_os = "linux")]
        return Some(cx.spawn(async move |_, cx| {
            loop {
                while gtk::events_pending() {
                    gtk::main_iteration_do(false);
                }
                cx.background_executor().timer(std::time::Duration::from_millis(8)).await;
            }
        }));
        #[cfg(not(target_os = "linux"))]
        {
            let _ = cx;
            None
        }
    }
}

/// No web engine in this build: the pages open in the system's browser.
#[cfg(not(any(target_os = "macos", target_os = "windows", all(target_os = "linux", feature = "webkit"))))]
mod engine {
    use super::PageEvent;
    use gpui_kit::*;

    pub const CAPTURE_JS: &str = "";

    pub struct Page;

    impl Page {
        pub fn new(_: &str, _: &Window, _: async_channel::Sender<PageEvent>) -> Result<Self, String> {
            Err("no web engine in this build".into())
        }
        pub fn load(&self, _: &str) {}
        pub fn run(&self, _: &str) {}
        pub fn url(&self) -> Option<String> {
            None
        }
        pub fn place(&self, _: f32, _: Size<Pixels>) {}
    }

    pub fn pump(_: &mut Context<super::Archives>) -> Option<Task<()>> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{ImageFormat, Message, Place, image_of, typed_url};

    #[test]
    fn places() {
        let marne = "https://archives.marne.fr/ark:/86869/fqknc96hj4xb/35db567e";
        assert_eq!(
            Place::of(
                marne,
                "Fontaine-Denis-Nuisy. Naissances 1893-1912 - 2 E 286/16 - Archives départementales de la Marne"
            ),
            Place {
                source: "Archives départementales de la Marne".into(),
                register: Some("Fontaine-Denis-Nuisy. Naissances 1893-1912".into()),
                detail: Some("2 E 286/16".into()),
            }
        );
        // No archive in the title: the Atlas names the region, else the domain.
        assert_eq!(Place::of(marne, "Visionneuse").source, "Marne");
        let other = Place::of("https://www.geneanet.org/registres/view/1", "Registres de Fontaine-Denis-Nuisy");
        assert_eq!(other.source, "geneanet.org");
        assert_eq!(other.register.as_deref(), Some("Registres de Fontaine-Denis-Nuisy"));
        assert_eq!(Place::of("https://example.org/", "").register, None);
    }

    #[test]
    fn typed_addresses() {
        assert_eq!(typed_url("archives.marne.fr").as_deref(), Some("https://archives.marne.fr"));
        assert_eq!(typed_url(" https://a.fr/x ").as_deref(), Some("https://a.fr/x"));
        assert_eq!(typed_url("jean guyot"), None);
        assert_eq!(typed_url(""), None);
    }

    #[test]
    fn capture_messages() {
        let m: Message =
            serde_json::from_str(r#"{"kind":"capture","ok":true,"via":"iiif","mime":"image/jpeg","data":"/9j/"}"#)
                .unwrap();
        let Message::Capture { ok, via, mime, data, .. } = m;
        assert!(ok && via == "iiif");
        assert_eq!(image_of(&mime, &data).map(|(_, f)| f), Some(ImageFormat::Jpeg));
        assert!(image_of("text/html", &data).is_none());
    }
}
