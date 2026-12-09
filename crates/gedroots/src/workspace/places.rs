//! Places: menu of the Place field (places of the file, locality of a known place, real places
//! found in OpenStreetMap, creation), “New Place” window split according to the file’s place
//! format, and “Locate” on the record of a place without coordinates.
//!
//! Online searches are done one at a time, after a typing pause; nothing is written without a
//! click.

use super::*;
use crate::gazetteer;
use crate::t;
use gedcom::gazetteer::{Candidate, Level, join_parts, sub_place};
use std::collections::HashMap;

/// Real places suggested while typing a place.
#[derive(Default)]
pub(super) struct PlaceSearch {
    /// Input whose results are displayed.
    query: String,
    results: Vec<Candidate>,
    cache: HashMap<String, Vec<Candidate>>,
    generation: u64,
}

/// Coordinates of a created place, written as soon as the place appears in the file (when the event
/// or record is saved).
pub(super) struct PendingPlace {
    pub(super) name: String,
    lat: f64,
    lon: f64,
    exid: Option<(String, String)>,
}

/// “New Place” window.
pub(super) struct NewPlace {
    /// Place field that will receive the name.
    target: Entity<InputState>,
    fields: Vec<(SharedString, Entity<InputState>)>,
    pin: Option<(f64, f64)>,
    exid: Option<(String, String)>,
    map: Entity<MapView>,
    error: Option<SharedString>,
    _sub: Subscription,
}

/// “Locate” on a place’s record.
pub(super) struct Locate {
    name: String,
    /// `None`: search in progress.
    results: Option<Result<Vec<Candidate>, String>>,
}

/// Example shown in a jurisdiction’s empty field.
fn example(level: Level) -> SharedString {
    match level {
        Level::Locality => t!("places.example_locality").into(),
        Level::Municipality => t!("places.example_municipality").into(),
        Level::PostCode => t!("places.example_postcode").into(),
        Level::County => t!("places.example_county").into(),
        Level::State => t!("places.example_state").into(),
        Level::Country => t!("places.example_country").into(),
        Level::Other => "".into(),
    }
}

/// A clickable row of the places menu: name, and below it the broader jurisdictions.
fn place_row(id: SharedString, ic: IconName, name: SharedString, context: Option<SharedString>) -> Stateful<Div> {
    h_flex()
        .id(id)
        .gap_2()
        .px_2()
        .py_1()
        .items_start()
        .rounded(theme::RADIUS_SM)
        .cursor_pointer()
        .hover(|d| d.bg(theme::hover()))
        .child(icon(ic).text_color(theme::muted()).mt(px(3.)))
        .child(
            v_flex()
                .min_w_0()
                .child(div().overflow_hidden().whitespace_nowrap().text_ellipsis().child(name))
                .when_some(context, |d, c| {
                    d.child(
                        div()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_xs()
                            .text_color(theme::muted())
                            .child(c),
                    )
                }),
        )
}

impl Workspace {
    /// Typing in a place field: shows the menu, and searches real places after a pause.
    pub(super) fn on_place_input(&mut self, input: &Entity<InputState>, ev: &InputEvent, cx: &mut Context<Self>) {
        if matches!(ev, InputEvent::Focus | InputEvent::Change) {
            self.place_input(input, matches!(ev, InputEvent::Change), cx);
        }
    }

    /// Active place field; `changed`: restart the search for real places.
    pub(super) fn place_input(&mut self, input: &Entity<InputState>, changed: bool, cx: &mut Context<Self>) {
        self.place_focus = Some(input.entity_id());
        if changed {
            let value = input.read(cx).value().to_string();
            self.search_places(value, cx);
        }
        cx.notify();
    }

    fn search_places(&mut self, value: String, cx: &mut Context<Self>) {
        let q = value.trim().to_string();
        let s = &mut self.place_search;
        s.generation += 1;
        // Locality of a place of the file (“La Borde, Troyes”): no online search.
        if q.chars().count() < 3 || q.contains(',') || gazetteer::offline() {
            return;
        }
        if let Some(hit) = s.cache.get(&q) {
            s.results = hit.clone();
            s.query = q;
            return;
        }
        let generation = s.generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(gazetteer::TYPING_PAUSE).await;
            let current = this.update(cx, |this, _| this.place_search.generation == generation).unwrap_or(false);
            if !current {
                return;
            }
            let query = q.clone();
            let res = cx.background_spawn(async move { gazetteer::search(&query, 5) }).await;
            let _ = this.update(cx, |this, cx| {
                let found = res.unwrap_or_default();
                let s = &mut this.place_search;
                s.cache.insert(q.clone(), found.clone());
                if s.generation == generation {
                    s.query = q;
                    s.results = found;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Menu under the place field being typed in.
    pub(super) fn place_suggestions(&self, input: &Entity<InputState>, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.place_focus != Some(input.entity_id()) {
            return None;
        }
        let value = input.read(cx).value().to_string();
        let typed = value.trim().to_string();
        let q = sort_key(&typed);
        if q.chars().count() < 2 {
            return None;
        }
        let doc = self.doc.as_ref()?;
        let places = doc.ged.places();
        let shown = |n: &str| n == value || place_label(n) == typed;
        if places.iter().any(|p| shown(&p.name)) || self.pending_places.iter().any(|p| shown(&p.name)) {
            return None;
        }
        let form = doc.ged.gazetteer_form();
        let key = sort_key(typed.split(',').next().unwrap_or("").trim());
        let mut hits: Vec<(String, String)> = places
            .iter()
            .filter(|p| key.chars().count() >= 2 && sort_key(&p.name).contains(&key))
            .map(|p| (p.short(), p.name.clone()))
            .collect();
        // Places starting with the input first.
        hits.sort_by_key(|(short, _)| (!sort_key(short).starts_with(&key), short.clone()));
        hits.truncate(4);
        let sub = sub_place(&typed, &places, &form);
        let real: Vec<Candidate> = if self.place_search.query == typed && sub.is_none() {
            self.place_search
                .results
                .iter()
                .filter(|c| !places.iter().any(|p| p.name == join_parts(&c.parts(&form))))
                .take(4)
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        let id = input.entity_id();
        let mut list = v_flex()
            .mt_1()
            .p_1()
            .gap_0p5()
            .rounded(theme::RADIUS_MD)
            .border_1()
            .border_color(theme::border_strong())
            .bg(theme::bg())
            .text_sm();
        let mut sections = 0;
        if !hits.is_empty() {
            sections += 1;
            list = list.children(hits.into_iter().enumerate().map(|(n, (short, full))| {
                let entity = input.clone();
                place_row(format!("pl-{id}-{n}").into(), IconName::MapPin, short.into(), None).on_click(cx.listener(
                    move |this, _, window, cx| {
                        entity.update(cx, |s, cx| s.set_value(place_label(&full), window, cx));
                        this.place_focus = None;
                        cx.notify();
                    },
                ))
            }));
        }
        if let Some((parts, parent)) = sub {
            let name = typed.split(',').next().unwrap_or("").trim().to_string();
            let near = places.iter().find(|p| p.name == parent).and_then(|p| p.coords());
            let entity = input.clone();
            list = list.when(sections > 0, |l| l.child(separator())).child(
                place_row(
                    format!("pl-sub-{id}").into(),
                    IconName::CornerDownRight,
                    name.into(),
                    Some(t!("places.locality_in", place = short_place(&parent)).into()),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_new_place(entity.clone(), parts.clone(), None, near, None, window, cx)
                })),
            );
            sections += 1;
        }
        if !real.is_empty() {
            list = list
                .when(sections > 0, |l| l.child(separator()))
                .child(div().px_2().pt_1().child(label_caps(t!("places.real_places"))))
                .children(real.into_iter().enumerate().map(|(n, c)| {
                    let entity = input.clone();
                    let parts = c.parts(&form);
                    place_row(
                        format!("pl-osm-{id}-{n}").into(),
                        IconName::Globe,
                        c.title().into(),
                        Some(c.context().into()),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let pin = Some((c.lat, c.lon));
                        this.open_new_place(entity.clone(), parts.clone(), pin, None, c.exid.clone(), window, cx)
                    }))
                }));
            sections += 1;
        }
        let entity = input.clone();
        let blank = {
            let mut v = vec![String::new(); form.len().max(1)];
            let slot = if form.len() >= 2 {
                form.iter().position(|f| Level::of(f) == Level::Municipality).unwrap_or(0)
            } else {
                0
            };
            v[slot] = typed.split(',').next().unwrap_or("").trim().to_string();
            if form.len() < 2 { vec![typed.clone()] } else { v }
        };
        list = list.when(sections > 0, |l| l.child(separator())).child(
            h_flex()
                .id(SharedString::from(format!("pl-new-{id}")))
                .gap_2()
                .px_2()
                .py_1()
                .items_center()
                .rounded(theme::RADIUS_SM)
                .cursor_pointer()
                .hover(|d| d.bg(theme::hover()))
                .text_color(theme::accent())
                .child(icon(IconName::Plus))
                .child(t!("places.create", name = typed))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_new_place(entity.clone(), blank.clone(), None, None, None, window, cx)
                })),
        );
        Some(list.into_any_element())
    }

    /// Opens the “New Place” window, jurisdictions prefilled.
    #[allow(clippy::too_many_arguments)]
    fn open_new_place(
        &mut self,
        target: Entity<InputState>,
        parts: Vec<String>,
        pin: Option<(f64, f64)>,
        near: Option<(f64, f64)>,
        exid: Option<(String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = &self.doc else { return };
        let form = doc.ged.place_form();
        let (labels, values): (Vec<(String, Level)>, Vec<String>) = if form.len() >= 2 && parts.len() == form.len() {
            (form.iter().map(|f| (f.replace('_', " "), Level::of(f))).collect(), parts)
        } else {
            (
                vec![(t!("editor.place").into_owned(), Level::Other)],
                vec![join_parts(&parts).trim_start_matches(", ").to_string()],
            )
        };
        let fields: Vec<(SharedString, Entity<InputState>)> = labels
            .into_iter()
            .zip(values)
            .map(|((label, level), value)| {
                let ph =
                    if label == t!("editor.place") { t!("editor.place_placeholder").into() } else { example(level) };
                let state = cx.new(|cx| InputState::new(window, cx).placeholder(ph).default_value(value));
                (SharedString::from(label), state)
            })
            .collect();
        let map = cx.new(|_| MapView::picker(pin, near));
        let sub = cx.subscribe(&map, |this, _, ev: &MapEvent, cx| {
            if let (MapEvent::SetCoords { lat, lon, .. }, Some(d)) = (ev, this.new_place.as_mut()) {
                d.pin = Some((*lat, *lon));
                cx.notify();
            }
        });
        // The cursor in the first jurisdiction to complete (Esc closes the window).
        let first = fields.iter().find(|(_, f)| f.read(cx).value().is_empty()).or(fields.first());
        if let Some((_, f)) = first {
            f.update(cx, |s, cx| s.focus(window, cx));
        }
        self.place_focus = None;
        self.new_place = Some(NewPlace { target, fields, pin, exid, map, error: None, _sub: sub });
        cx.notify();
    }

    fn close_new_place(&mut self, cx: &mut Context<Self>) {
        self.new_place = None;
        cx.notify();
    }

    /// “Create Place”: the name goes into the field, the coordinates wait for the save.
    fn create_new_place(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &mut self.new_place else { return };
        let values: Vec<String> = d.fields.iter().map(|(_, s)| s.read(cx).value().trim().to_string()).collect();
        let name = join_parts(&values);
        if name.is_empty() {
            d.error = Some(t!("places.empty").into());
            cx.notify();
            return;
        }
        let target = d.target.clone();
        if let Some((lat, lon)) = d.pin {
            let exid = d.exid.clone();
            self.pending_places.retain(|p| p.name != name);
            self.pending_places.push(PendingPlace { name: name.clone(), lat, lon, exid });
        }
        target.update(cx, |s, cx| s.set_value(place_label(&name), window, cx));
        self.new_place = None;
        self.place_focus = None;
        cx.notify();
    }

    /// Writes the coordinates of the created places that are now in the file.
    pub(super) fn apply_pending_places(&mut self) {
        if self.pending_places.is_empty() {
            return;
        }
        let Some(doc) = &mut self.doc else { return };
        let names: Vec<String> = doc.ged.places().into_iter().map(|p| p.name).collect();
        let pending = std::mem::take(&mut self.pending_places);
        for p in pending {
            if names.contains(&p.name) {
                let (la, lo) = (geo::format_latitude(p.lat), geo::format_longitude(p.lon));
                doc.ged.locate_place(&p.name, &la, &lo, p.exid.as_ref());
            } else {
                self.pending_places.push(p);
            }
        }
    }

    pub(super) fn render_new_place(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.new_place.as_ref()?;
        let fields = d.fields.iter().map(|(label, state)| {
            v_flex().w(px(196.)).gap_1().child(label_caps(label.clone())).child(Input::new(state).small())
        });
        let coords = match d.pin {
            Some((lat, lon)) => mono(format!("{} · {}", geo::format_latitude(lat), geo::format_longitude(lon))),
            None => div().text_xs().text_color(theme::muted()).child(t!("places.no_coords")),
        };
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .justify_center()
                .items_start()
                .pt(px(70.))
                .bg(theme::scrim())
                .child(
                    v_flex()
                        .id("new-place")
                        .occlude()
                        .w(px(800.))
                        .rounded(theme::RADIUS_LG)
                        .border_1()
                        .border_color(theme::border_strong())
                        .bg(theme::panel())
                        .shadow_lg()
                        .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                            if ev.keystroke.key == "escape" {
                                this.close_new_place(cx);
                            }
                        }))
                        .child(
                            h_flex()
                                .p_3()
                                .gap_2()
                                .items_center()
                                .border_b_1()
                                .border_color(theme::border())
                                .child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child(t!("places.new_place")))
                                .child(
                                    Button::new("new-place-close")
                                        .xsmall()
                                        .ghost()
                                        .icon(IconName::Close)
                                        .on_click(cx.listener(|this, _, _, cx| this.close_new_place(cx))),
                                ),
                        )
                        .child(
                            h_flex()
                                .p_4()
                                .gap_4()
                                .items_start()
                                .child(h_flex().w(px(404.)).flex_none().flex_wrap().gap_3().children(fields))
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap_2()
                                        .child(
                                            div()
                                                .h(px(240.))
                                                .rounded(theme::RADIUS_SM)
                                                .border_1()
                                                .border_color(theme::border())
                                                .overflow_hidden()
                                                .child(d.map.clone()),
                                        )
                                        .child(coords),
                                ),
                        )
                        .child(
                            h_flex()
                                .p_3()
                                .gap_2()
                                .items_center()
                                .border_t_1()
                                .border_color(theme::border())
                                .when_some(d.error.clone(), |r, e| {
                                    r.child(div().text_sm().text_color(theme::danger()).child(e))
                                })
                                .child(div().flex_1())
                                .child(
                                    Button::new("new-place-cancel")
                                        .ghost()
                                        .small()
                                        .label(t!("common.cancel"))
                                        .on_click(cx.listener(|this, _, _, cx| this.close_new_place(cx))),
                                )
                                .child(
                                    Button::new("new-place-create")
                                        .primary()
                                        .small()
                                        .icon(IconName::Check)
                                        .label(t!("places.create_place"))
                                        .on_click(cx.listener(|this, _, w, cx| this.create_new_place(w, cx))),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }

    // ------------------------------------------------------------------
    // Locate an existing place
    // ------------------------------------------------------------------

    /// Searches a place of the file in OpenStreetMap, with all its jurisdictions.
    pub(super) fn start_locate(&mut self, name: String, cx: &mut Context<Self>) {
        if gazetteer::offline() {
            self.set_error("places.offline", t!("places.offline"));
            cx.notify();
            return;
        }
        let Some(place) = self.doc.as_ref().and_then(|d| d.ged.places().into_iter().find(|p| p.name == name)) else {
            return;
        };
        let queries = place.geocode_queries();
        self.locate = Some(Locate { name: name.clone(), results: None });
        cx.notify();
        cx.spawn(async move |this, cx| {
            let mut out = Ok(Vec::new());
            for (i, q) in queries.into_iter().enumerate() {
                if i > 0 {
                    cx.background_executor().timer(gazetteer::PAUSE).await;
                }
                out = cx.background_spawn(async move { gazetteer::lookup(&q, 5, None) }).await;
                if !matches!(&out, Ok(v) if v.is_empty()) {
                    break;
                }
            }
            let _ = this.update(cx, |this, cx| {
                if let Some(l) = this.locate.as_mut().filter(|l| l.name == name) {
                    l.results = Some(out);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Locates a place of the file with the chosen result, and completes it: its empty
    /// jurisdictions (postal code, département, region) take the gazetteer's values, and a place
    /// written outside the file's format is written again in it. The tree's own spelling of a
    /// jurisdiction is kept; a name another place of the file already has is left alone.
    fn choose_location(&mut self, name: String, c: Candidate, window: &mut Window, cx: &mut Context<Self>) {
        self.locate = None;
        let mut renamed = None;
        self.mutate(window, cx, |g| {
            // A located place keeps its coordinates (perhaps placed by hand): completing it only
            // adds what it lacks.
            let known = g.places().into_iter().find(|p| p.name == name);
            let (la, lo) = match known.as_ref().filter(|p| p.coords().is_some()) {
                Some(p) => (p.latitude.clone().unwrap_or_default(), p.longitude.clone().unwrap_or_default()),
                None => (geo::format_latitude(c.lat), geo::format_longitude(c.lon)),
            };
            let completed = gedcom::gazetteer::complete(&name, &c, &g.gazetteer_form());
            let target = if completed != name && !g.places().iter().any(|p| p.name == completed) {
                g.update_place(&name, &completed, "", "");
                renamed = Some(completed.clone());
                completed
            } else {
                name.clone()
            };
            let n = g.locate_place(&target, &la, &lo, c.exid.as_ref());
            let msg = match &renamed {
                Some(new) => {
                    t!("places.located_completed", place = place_label(new), uses = crate::tn!("places.uses", n))
                }
                None => t!(
                    "places.located",
                    place = short_place(&name),
                    lat = la,
                    lon = lo,
                    uses = crate::tn!("places.uses", n)
                ),
            };
            Ok((msg.into_owned(), None))
        });
        if let Some(new) = renamed {
            self.goto_place(new, window, cx);
        }
    }

    pub(super) fn place_by_hand(&mut self, name: String, cx: &mut Context<Self>) {
        self.locate = None;
        self.tab = CenterTab::Map;
        self.map.update(cx, |m, cx| m.start_placing(name, cx));
        cx.notify();
    }

    /// “Position” section of the record of a place without coordinates.
    /// Place › Complete… (or Locate… for a place without coordinates), also from its context
    /// menu: opens the place's record and searches it in the gazetteer, to pick the result that
    /// completes it.
    pub(super) fn start_complete(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.goto_place(name.clone(), window, cx);
        self.tab = CenterTab::Form;
        self.start_locate(name, cx);
    }

    pub(super) fn render_locate(&self, place: &Place, cx: &mut Context<Self>) -> Option<AnyElement> {
        let name = place.name.clone();
        let completing = place.coords().is_some();
        // A located place shows the section only while it is being completed.
        if completing && !self.locate.as_ref().is_some_and(|l| l.name == name) {
            return None;
        }
        let by_hand = {
            let name = name.clone();
            place_row("locate-hand".into(), IconName::MapPin, t!("places.place_on_map").into(), None)
                .on_click(cx.listener(move |this, _, _, cx| this.place_by_hand(name.clone(), cx)))
        };
        let body = match self.locate.as_ref().filter(|l| l.name == name).map(|l| &l.results) {
            None => h_flex()
                .gap_2()
                .child(
                    Button::new("locate").primary().small().icon(IconName::Locate).label(t!("places.locate")).on_click(
                        cx.listener({
                            let name = name.clone();
                            move |this, _, _, cx| this.start_locate(name.clone(), cx)
                        }),
                    ),
                )
                .child(Button::new("locate-hand-btn").ghost().small().label(t!("places.place_on_map")).on_click(
                    cx.listener({
                        let name = name.clone();
                        move |this, _, _, cx| this.place_by_hand(name.clone(), cx)
                    }),
                ))
                .into_any_element(),
            Some(None) => div().text_color(theme::muted()).child(t!("places.searching")).into_any_element(),
            Some(Some(Err(e))) => v_flex()
                .gap_1()
                .child(div().text_color(theme::danger()).child(t!("places.search_failed", error = e)))
                .child(by_hand)
                .into_any_element(),
            Some(Some(Ok(found))) => v_flex()
                .gap_0p5()
                .when(found.is_empty(), |d| d.child(div().text_color(theme::muted()).child(t!("places.none_found"))))
                .children(found.iter().enumerate().map(|(n, c)| {
                    let (name, c2) = (name.clone(), c.clone());
                    place_row(format!("locate-{n}").into(), IconName::Globe, c.title().into(), Some(c.context().into()))
                        .on_click(
                            cx.listener(move |this, _, w, cx| this.choose_location(name.clone(), c2.clone(), w, cx)),
                        )
                }))
                .when(!completing, |d| d.child(by_hand))
                .when(completing, |d| {
                    d.child(
                        place_row("locate-cancel".into(), IconName::Close, t!("places.cancel").into(), None).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.locate = None;
                                cx.notify();
                            }),
                        ),
                    )
                })
                .into_any_element(),
        };
        Some(
            v_flex()
                .p_4()
                .gap_2()
                .border_b_1()
                .border_color(theme::border())
                .child(label_caps(if completing { t!("places.complete") } else { t!("places.position") }))
                .child(body)
                .into_any_element(),
        )
    }
}

/// `PLAC` value of an entered place (the field shows the place without its empty jurisdictions).
pub(super) fn place_value(ged: Option<&Gedcom>, pending: &[PendingPlace], typed: &str) -> String {
    let created: Vec<String> = pending.iter().map(|p| p.name.clone()).collect();
    match ged {
        Some(g) => g.place_value(typed, &created),
        None => typed.trim().to_string(),
    }
}

fn separator() -> Div {
    div().h(px(1.)).mx_1().my_0p5().bg(theme::border())
}
