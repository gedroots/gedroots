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

pub mod agent;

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
/// Height of the tab bar, shown from two tabs on or with a lead's tab.
const TABS: f32 = 32.;
/// Height of the line above an agent's page: what it does, or what it asks of the user.
const STRIP: f32 = 30.;
/// Tabs that keep their page loaded: a page costs 100 to 200 MB; the others reload when shown.
const LIVE: usize = 4;

/// Opens `url` in the Archives window, or in the system's browser when this build or session has
/// no embedded engine. The links of the tree go through here.
pub fn open_url(url: &str, cx: &mut App) {
    open_with(Some(url.to_string()), None, cx);
}

/// A research lead, for the tab that searches it: the tab is named after it, and Enter Record…
/// in it opens the lead's record in its tree.
#[derive(Clone)]
pub struct LeadTab {
    pub key: String,
    /// “Birth of Henri Guyot”.
    pub title: String,
    /// For the colour of the lineage.
    pub sosa: Option<u64>,
    pub ws: WeakEntity<crate::workspace::Workspace>,
}

/// Opens a lead's archive link: in the lead's tab when it has one, otherwise in a new tab.
pub fn open_lead(url: &str, lead: LeadTab, cx: &mut App) {
    open_with(Some(url.to_string()), Some(lead), cx);
}

pub fn open(url: Option<String>, cx: &mut App) {
    open_with(url, None, cx);
}

/// Window › Archives: brings the window to the front (on its last page), or opens it on `url`.
fn open_with(url: Option<String>, lead: Option<LeadTab>, cx: &mut App) {
    if let Some((handle, view)) = cx.try_global::<Open>().and_then(|o| o.0.clone()) {
        let lead = lead.clone();
        let shown = cx.update_window(handle, |_, window, cx| {
            if let Some(url) = &url {
                let _ = view.update(cx, |a, cx| a.open_url(url, lead, window, cx));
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
    let opened =
        gpui_kit::open_window(options, cx, move |window, cx| cx.new(|cx| Archives::new(start, lead, window, cx)));
    let Ok((handle, view)) = opened else { return fallback(url, cx) };
    // No web view could be made (a Wayland session…): the system's browser instead.
    if view.read(cx).web.is_none() {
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
    /// A tab shortcut pressed while the page has the keyboard: `t`, `w`, `next` or `previous`.
    Key { key: String },
    /// The page as an agent reads it (`agent.js`).
    Read(agent::RawRead),
    /// An agent's click or typing, done or not.
    Acted {
        #[serde(default)]
        done: Option<String>,
        #[serde(default)]
        failed: Option<String>,
        /// What a script returned, as JSON.
        #[serde(default)]
        result: Option<String>,
    },
}

/// A tab: its page, or only its address while unloaded.
struct Tab {
    id: u64,
    page: Option<engine::Page>,
    url: String,
    title: String,
    /// Enter Record… is getting the image.
    capturing: bool,
    message: Option<(SharedString, bool)>,
    /// When it was last shown, to unload the oldest.
    shown: u64,
    /// The research lead it searches, when opened from one.
    lead: Option<LeadTab>,
    /// The agent that works in it, for an agent's tab.
    agent: Option<agent::AgentTab>,
    /// When an agent last acted in it, to find its last tab.
    used: u64,
}

impl Tab {
    fn empty(id: u64) -> Tab {
        Tab {
            id,
            page: None,
            url: String::new(),
            title: String::new(),
            capturing: false,
            message: None,
            shown: 0,
            lead: None,
            agent: None,
            used: 0,
        }
    }

    /// Its name in the tab bar: the register, else the page's title or site.
    fn label(&self) -> SharedString {
        if let Some(lead) = &self.lead {
            return lead.title.clone().into();
        }
        if self.url.is_empty() || self.url == "about:blank" {
            return t!("archives.new_tab").into();
        }
        let place = Place::of(self.url.as_str(), self.title.as_str());
        place.register.unwrap_or(place.source).into()
    }
}

pub struct Archives {
    /// The web engine's session, shared by the tabs; none when no web view can be made.
    web: Option<engine::Web>,
    tabs: Vec<Tab>,
    active: usize,
    next_id: u64,
    clock: u64,
    tx: async_channel::Sender<(u64, PageEvent)>,
    address: Entity<InputState>,
    /// The address field shows the address being typed; otherwise, the archive and the register.
    editing: bool,
    focus: FocusHandle,
    /// The tab under the pointer, which shows its ✕.
    hovered: Option<usize>,
    _subs: Vec<Subscription>,
    _tasks: Vec<Task<()>>,
}

impl Archives {
    fn new(url: Option<String>, lead: Option<LeadTab>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let address = cx.new(|cx| InputState::new(window, cx).placeholder(t!("archives.address")));
        let (tx, rx) = async_channel::unbounded::<(u64, PageEvent)>();
        let web = match engine::Web::new() {
            Ok(w) => Some(w),
            Err(e) => {
                eprintln!("archives: no web view ({e})");
                None
            }
        };
        let mut tasks = Vec::new();
        tasks.push(cx.spawn_in(window, async move |this, cx| {
            while let Ok((tab, ev)) = rx.recv().await {
                if this.update_in(cx, |a, window, cx| a.on_page(tab, ev, window, cx)).is_err() {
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
        let mut this = Self {
            web,
            tabs: Vec::new(),
            active: 0,
            next_id: 0,
            clock: 0,
            tx,
            address,
            editing: false,
            focus: cx.focus_handle(),
            hovered: None,
            _subs: subs,
            _tasks: tasks,
        };
        this.new_tab(url.as_deref(), window, cx);
        this.tabs[0].lead = lead;
        this
    }

    fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }

    fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }

    /// A link of the tree: in the tab in front when it shows nothing yet, otherwise in a new tab.
    /// A lead's link goes to the lead's tab when one is open.
    fn open_url(&mut self, url: &str, lead: Option<LeadTab>, window: &mut Window, cx: &mut Context<Self>) {
        let mine =
            lead.as_ref().and_then(|l| self.tabs.iter().position(|t| t.lead.as_ref().is_some_and(|o| o.key == l.key)));
        let blank = self.tabs.get(self.active).is_some_and(|t| t.url.is_empty() || t.url == "about:blank");
        if let Some(i) = mine {
            self.activate(i, window, cx);
            self.load(url, window, cx);
        } else if blank {
            self.load(url, window, cx);
        } else {
            self.new_tab(Some(url), window, cx);
        }
        if lead.is_some() {
            self.tab_mut().lead = lead;
        }
    }

    /// ⌘T: a new tab after the one in front, on `url` or with the address field to type one.
    fn new_tab(&mut self, url: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        self.next_id += 1;
        let mut tab = Tab::empty(self.next_id);
        tab.url = url.unwrap_or_default().to_string();
        let at = if self.tabs.is_empty() { 0 } else { self.active + 1 };
        self.tabs.insert(at, tab);
        self.activate(at, window, cx);
        if url.is_none() {
            self.edit_address(window, cx);
        }
    }

    /// ⌘W: closes the tab, and the window with its last tab.
    fn close_tab(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if i >= self.tabs.len() {
            return;
        }
        self.tabs.remove(i);
        self.hovered = None;
        if self.tabs.is_empty() {
            window.remove_window();
            return;
        }
        let next =
            if i < self.active || self.active >= self.tabs.len() { self.active.saturating_sub(1) } else { self.active };
        self.activate(next.min(self.tabs.len() - 1), window, cx);
    }

    /// ⌃Tab, ⌃⇧Tab.
    fn cycle(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let n = self.tabs.len() as isize;
        if n > 1 {
            self.activate((self.active as isize + by).rem_euclid(n) as usize, window, cx);
        }
    }

    /// Brings tab `i` in front: its page is made again if it was unloaded, the others are
    /// hidden, and the pages beyond [`LIVE`] that were shown least recently are unloaded.
    fn activate(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.active = i;
        self.clock += 1;
        let clock = self.clock;
        let tx = self.tx.clone();
        let Some(web) = self.web.as_mut() else { return };
        let tab = &mut self.tabs[i];
        tab.shown = clock;
        if tab.page.is_none() {
            let start = if tab.url.is_empty() { "about:blank".to_string() } else { tab.url.clone() };
            match engine::Page::new(&start, window, web, tab.id, tx) {
                Ok(p) => tab.page = Some(p),
                Err(e) => tab.message = Some((t!("archives.capture_failed", error = e).into(), true)),
            }
        }
        for (j, t) in self.tabs.iter().enumerate() {
            if let Some(p) = &t.page {
                p.set_visible(j == i);
            }
        }
        // A page an agent waits for, or hands over, stays.
        let held = |t: &Tab| t.agent.as_ref().is_some_and(|a| a.busy() || a.waiting.is_some());
        let mut live: Vec<(u64, usize)> = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, t)| t.page.is_some() && !held(t))
            .map(|(j, t)| (t.shown, j))
            .collect();
        live.sort();
        for &(_, j) in live.iter().take(live.len().saturating_sub(LIVE)) {
            if j != i {
                let t = &mut self.tabs[j];
                if let Some(url) = t.page.as_ref().and_then(|p| p.url()) {
                    t.url = url;
                }
                t.page = None;
            }
        }
        self.editing = false;
        let url = self.tabs[i].url.clone();
        self.address.update(cx, |s, cx| s.set_value(url, window, cx));
        cx.notify();
    }

    fn load(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        let tab = self.tab_mut();
        if let Some(p) = &tab.page {
            p.load(url);
        }
        tab.url = url.to_string();
        tab.message = None;
        self.address.update(cx, |s, cx| s.set_value(url.to_string(), window, cx));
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
            let url = self.tab().url.clone();
            self.address.update(cx, |s, cx| s.set_value(url, window, cx));
            cx.notify();
        }
    }

    fn on_page(&mut self, id: u64, ev: PageEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.tabs.iter().position(|t| t.id == id) else { return };
        let front = i == self.active;
        match ev {
            PageEvent::Loaded(url) => {
                self.tabs[i].url = url.clone();
                if front && !self.address.read(cx).focus_handle(cx).is_focused(window) {
                    self.address.update(cx, |s, cx| s.set_value(url, window, cx));
                }
            }
            PageEvent::Title(title) => self.tabs[i].title = title,
            // A link to a new window (`target="_blank"`): a new tab, as browsers do.
            PageEvent::NewWindow(url) => self.new_tab(Some(&url), window, cx),
            PageEvent::Message(json) => match serde_json::from_str::<Message>(&json) {
                Ok(Message::Key { key }) => match key.as_str() {
                    "t" => self.new_tab(None, window, cx),
                    "w" => self.close_tab(self.active, window, cx),
                    "next" => self.cycle(1, window, cx),
                    "previous" => self.cycle(-1, window, cx),
                    _ => {}
                },
                Ok(Message::Read(raw)) => self.agent_read(i, raw, cx),
                Ok(Message::Acted { done, failed, result }) => self.agent_acted(i, done, failed, result),
                Ok(m @ Message::Capture { .. }) if self.agent_capturing(i) => self.agent_capture_message(i, m, cx),
                Ok(Message::Capture { ok, url, .. }) if ok && !url.is_empty() => {
                    let task = cx.background_executor().spawn(async move { download_image(&url) });
                    cx.spawn(async move |this, cx| {
                        let got = task.await;
                        let _ = this.update(cx, |this, cx| {
                            let Some(i) = this.tabs.iter().position(|t| t.id == id) else { return };
                            this.tabs[i].capturing = false;
                            match got {
                                Ok((bytes, format)) => this.enter_record(i, &bytes, format, "file", cx),
                                Err(e) => {
                                    this.tabs[i].message = Some((t!("archives.capture_failed", error = e).into(), true))
                                }
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                }
                Ok(Message::Capture { ok, via, mime, data, error, .. }) => {
                    self.tabs[i].capturing = false;
                    match ok.then(|| image_of(&mime, &data)).flatten() {
                        Some((bytes, format)) => self.enter_record(i, &bytes, format, &via, cx),
                        None if error.is_empty() => self.tabs[i].message = Some((t!("archives.no_image").into(), true)),
                        None => {
                            self.tabs[i].message = Some((t!("archives.capture_failed", error = error).into(), true))
                        }
                    }
                }
                Err(_) => {}
            },
        }
        cx.notify();
    }

    /// Hands the image to Record Entry in the window of the tree last in front.
    fn enter_record(&mut self, i: usize, bytes: &[u8], format: ImageFormat, via: &str, cx: &mut Context<Self>) {
        let path = match crate::pasted::store(bytes, format) {
            Ok(p) => p,
            Err(e) => {
                self.tabs[i].message = Some((t!("archives.capture_failed", error = e).into(), true));
                return;
            }
        };
        // A lead's tab: its tree, and its record.
        let lead = self.tabs[i].lead.clone().filter(|l| l.ws.upgrade().is_some());
        let of_lead =
            lead.as_ref().and_then(|l| Some((crate::windows::window_of(l.ws.entity_id(), cx)?, l.ws.clone())));
        let Some((window, ws)) = of_lead.or_else(|| crate::windows::front_workspace(cx)) else {
            self.tabs[i].message = Some((t!("archives.no_tree").into(), true));
            return;
        };
        let url = self.tabs[i].url.clone();
        let _ = cx.update_window(window, |_, window, cx| {
            let _ = ws.update(cx, |ws, cx| match &lead {
                Some(l) => ws.enter_record_for_lead(vec![path], url, &l.key, window, cx),
                None => ws.enter_record_from_page(vec![path], url, window, cx),
            });
        });
        crate::windows::bring_to_front(window, cx);
        self.tabs[i].message =
            Some((if via == "screen" { t!("archives.taken_screen") } else { t!("archives.taken") }.into(), false));
    }

    fn capture(&mut self, cx: &mut Context<Self>) {
        let tab = self.tab_mut();
        let Some(p) = &tab.page else { return };
        if let Some(url) = p.url() {
            tab.url = url;
        }
        p.run(engine::CAPTURE_JS);
        tab.capturing = true;
        tab.message = None;
        cx.notify();
    }

    fn render_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mac = cfg!(target_os = "macos");
        let can = self.tab().page.is_some();
        let capturing = self.tab().capturing;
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
                        if let Some(p) = &this.tab().page {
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
                        if let Some(p) = &this.tab().page {
                            p.run("history.forward()");
                        }
                    })),
            )
            .child(div().flex_1().min_w_0().px_1().child(if self.editing || self.tab().url.is_empty() {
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
                    .loading(capturing)
                    .disabled(!can || capturing)
                    .on_click(cx.listener(|this, _, _, cx| this.capture(cx))),
            )
    }
}

impl Archives {
    /// The address at rest, as a genealogist reads it: the archive, then the register (from the
    /// page's title), the rest of the title quieter. A click shows the address itself.
    fn render_place(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let place = Place::of(&self.tab().url, &self.tab().title);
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
                let url = self.tab().url.clone();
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

impl Archives {
    /// The tabs, from two on, as in Safari: each one's register or site, ✕ on the one in front and
    /// on hover, + at the end.
    fn render_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .h(px(TABS))
            .flex_none()
            .w_full()
            .px_2()
            .bg(theme::surface())
            .border_b_1()
            .border_color(theme::border())
            .children(self.tabs.iter().enumerate().map(|(i, tab)| {
                let front = i == self.active;
                h_flex()
                    .id(("archives-tab", tab.id))
                    .h_full()
                    .flex_1()
                    .min_w_0()
                    .max_w(px(260.))
                    .pl_3()
                    .pr_1()
                    .gap_1()
                    .border_r_1()
                    .border_color(theme::border())
                    .text_xs()
                    .when(front, |d| d.bg(theme::bg()).font_weight(FontWeight::MEDIUM))
                    .when(!front, |d| d.text_color(theme::muted()).hover(|d| d.bg(theme::hover())))
                    .on_click(cx.listener(move |this, _, window, cx| this.activate(i, window, cx)))
                    .when_some(tab.lead.as_ref(), |d, lead| {
                        d.child(
                            div()
                                .flex_none()
                                .size(px(8.))
                                .rounded_full()
                                .bg(lead.sosa.map_or(theme::muted(), |s| theme::lineage(s as usize))),
                        )
                    })
                    // An agent's tab; it asks for the user while it waits for them.
                    .when_some(tab.agent.as_ref(), |d, a| {
                        d.child(
                            div()
                                .flex_none()
                                .text_color(if a.waiting.is_some() { theme::accent() } else { theme::muted() })
                                .child("✦"),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(tab.label()),
                    )
                    .on_hover(cx.listener(move |this, hover: &bool, _, cx| {
                        this.hovered = if *hover { Some(i) } else { this.hovered.filter(|&h| h != i) };
                        cx.notify();
                    }))
                    .when(front || self.hovered == Some(i), |d| {
                        d.child(
                            Button::new(("archives-close", tab.id))
                                .ghost()
                                .xsmall()
                                .icon(IconName::Close)
                                .tooltip(t!("archives.close_tab"))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.close_tab(i, window, cx);
                                })),
                        )
                    })
            }))
            .child(
                Button::new("archives-new-tab")
                    .ghost()
                    .xsmall()
                    .ml_1()
                    .icon(IconName::Plus)
                    .tooltip(t!("archives.new_tab"))
                    .on_click(cx.listener(|this, _, window, cx| this.new_tab(None, window, cx))),
            )
    }

    /// The line above an agent's page: what it does, with Take Over; or what it asks of the user,
    /// with Done.
    fn render_agent(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let i = self.active;
        let a = self.tab().agent.as_ref().expect("an agent's tab");
        let line = h_flex().h(px(STRIP)).flex_none().w_full().px_4().gap_2().items_center().text_xs();
        if let Some(w) = &a.waiting {
            return line
                .bg(theme::accent_soft())
                .border_b_1()
                .border_color(theme::accent())
                .child(div().flex_none().text_color(theme::accent()).child("✦"))
                .child(
                    div()
                        .flex_none()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(t!("archives.agent.needs_you", agent = a.name.as_str())),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(w.reason.clone()),
                )
                .child(
                    Button::new("archives-agent-done")
                        .primary()
                        .xsmall()
                        .label(t!("archives.agent.done"))
                        .on_click(cx.listener(move |this, _, _, cx| this.handed_back(i, cx))),
                );
        }
        let (text, button) = if a.paused {
            (t!("archives.agent.paused", agent = a.name.as_str()), t!("archives.agent.give_back"))
        } else {
            let doing = if a.doing.is_empty() { t!("archives.agent.working").into() } else { a.doing.clone() };
            (format!("{} · {doing}", a.name).into(), t!("archives.agent.take_over"))
        };
        line.bg(theme::surface())
            .border_b_1()
            .border_color(theme::border())
            .text_color(theme::muted())
            .child(div().flex_none().text_color(theme::accent()).child("✦"))
            .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(text))
            .child(
                Button::new("archives-agent-take-over")
                    .ghost()
                    .xsmall()
                    .label(button)
                    .on_click(cx.listener(move |this, _, _, cx| this.take_over(i, cx))),
            )
    }

    /// The tab shortcuts while the bar has the keyboard (the page sends its own, see init.js).
    fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let m = &k.modifiers;
        if m.secondary(cx) && !m.alt && !m.shift && k.key == "t" {
            self.new_tab(None, window, cx);
        } else if m.secondary(cx) && !m.alt && !m.shift && k.key == "w" {
            self.close_tab(self.active, window, cx);
        } else if m.control && k.key == "tab" {
            self.cycle(if m.shift { -1 } else { 1 }, window, cx);
        } else {
            return;
        }
        cx.stop_propagation();
    }
}

impl Render for Archives {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let message = self.tab().message.clone();
        // From two tabs on, as in Safari, or for a lead's or an agent's tab, which names it.
        let tabs = self.tabs.len() > 1 || self.tabs.iter().any(|t| t.lead.is_some() || t.agent.is_some());
        let strip = self.tab().agent.is_some();
        // Below the bar, the tabs, the agent's line and the message, the page.
        let top = BAR
            + if tabs { TABS } else { 0. }
            + if strip { STRIP } else { 0. }
            + if message.is_some() { 26. } else { 0. };
        if let Some(p) = &self.tab().page {
            p.place(top, window.viewport_size());
        }
        v_flex()
            .key_context("Archives")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .size_full()
            .bg(theme::bg())
            .text_color(theme::text())
            .text_sm()
            .child(self.render_bar(cx))
            .when(tabs, |d| d.child(self.render_tabs(cx)))
            .when(strip, |d| d.child(self.render_agent(cx)))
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
            .when(self.tab().page.is_none(), |d| {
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

    /// The session of the pages: sign-ins and accepted conditions, kept from one launch to the
    /// next and shared by the tabs.
    pub struct Web {
        context: WebContext,
    }

    impl Web {
        pub fn new() -> Result<Self, String> {
            #[cfg(target_os = "linux")]
            gtk::init().map_err(|e| e.to_string())?;
            let dir = dirs::data_dir().map(|d| d.join("GEDRoots").join("archives"));
            Ok(Self { context: WebContext::new(dir) })
        }
    }

    pub struct Page {
        view: WebView,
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
        pub fn new(
            url: &str,
            window: &Window,
            web: &mut Web,
            id: u64,
            tx: async_channel::Sender<(u64, PageEvent)>,
        ) -> Result<Self, String> {
            let (t1, t2, t3, t4) = (tx.clone(), tx.clone(), tx.clone(), tx);
            let view = WebViewBuilder::new_with_web_context(&mut web.context)
                .with_url(url)
                .with_bounds(Rect {
                    position: LogicalPosition::new(0., super::BAR as f64).into(),
                    size: LogicalSize::new(800., 600.).into(),
                })
                .with_initialization_script(INIT_JS)
                .with_ipc_handler(move |req| {
                    let _ = t1.try_send((id, PageEvent::Message(req.into_body())));
                })
                .with_on_page_load_handler(move |ev, url| {
                    if matches!(ev, PageLoadEvent::Finished) {
                        let _ = t2.try_send((id, PageEvent::Loaded(url)));
                    }
                })
                .with_document_title_changed_handler(move |title| {
                    let _ = t3.try_send((id, PageEvent::Title(title)));
                })
                .with_new_window_req_handler(move |url, _| {
                    let _ = t4.try_send((id, PageEvent::NewWindow(url)));
                    NewWindowResponse::Deny
                })
                .build_as_child(&Parent(window))
                .map_err(|e| e.to_string())?;
            Ok(Self { view })
        }

        pub fn set_visible(&self, visible: bool) {
            let _ = self.view.set_visible(visible);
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

    pub struct Web;

    impl Web {
        pub fn new() -> Result<Self, String> {
            Err("no web engine in this build".into())
        }
    }

    pub struct Page;

    impl Page {
        pub fn new(
            _: &str,
            _: &Window,
            _: &mut Web,
            _: u64,
            _: async_channel::Sender<(u64, PageEvent)>,
        ) -> Result<Self, String> {
            Err("no web engine in this build".into())
        }
        pub fn set_visible(&self, _: bool) {}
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
        let Message::Capture { ok, via, mime, data, .. } = m else { panic!() };
        assert!(ok && via == "iiif");
        assert_eq!(image_of(&mime, &data).map(|(_, f)| f), Some(ImageFormat::Jpeg));
        assert!(image_of("text/html", &data).is_none());
    }
}
