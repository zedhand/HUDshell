//! Property tests (random inputs) for the pure parts: settings, hotkeys, sessions, layouts, placement, tab lists and program places.
//! A panic in the release build aborts and takes every shell with it, so the first property everywhere is "never panics".
//! More cases for a long run: `PROPTEST_CASES=20000 cargo test proptests`.

use proptest::prelude::*;
use serde_json::{json, Value};

use crate::config;
use crate::gamepos::{self, Place};
use crate::layout::{Layout, Preset};
use crate::place::{self, Rect};
use crate::session::Session;
use crate::shells::{Shells, MAX_SHELLS};

/// Any JSON value, small enough to stay fast, with the awkward numbers (huge, negative, fractional) mixed in.
fn any_json() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        any::<i64>().prop_map(|n| json!(n)),
        any::<u64>().prop_map(|n| json!(n)),
        (-1e12f64..1e12).prop_map(|f| json!(f)),
        "[ -~]{0,12}".prop_map(Value::String),
        Just(json!("Ctrl+Alt+T")),
        Just(json!("#123abc")),
    ];
    leaf.prop_recursive(3, 24, 6, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..6).prop_map(Value::Array),
            prop::collection::btree_map("[a-z_]{1,10}", inner, 0..6).prop_map(|m| Value::Object(m.into_iter().collect())),
        ]
    })
}

/// The real top-level settings names, so random values land on keys the parser knows.
fn config_keys() -> Vec<String> {
    match serde_json::to_value(config::Config::default()) {
        Ok(Value::Object(m)) => m.keys().cloned().collect(),
        _ => Vec::new(),
    }
}

fn settings_object() -> impl Strategy<Value = Value> {
    let keys = config_keys();
    prop::collection::vec((prop::sample::select(keys), any_json()), 0..12)
        .prop_map(|kv| Value::Object(kv.into_iter().collect()))
}

fn rect() -> impl Strategy<Value = Rect> {
    (-40_000i32..40_000, -40_000i32..40_000, -100i32..20_000, -100i32..20_000).prop_map(|(l, t, w, h)| Rect::new(l, t, l + w, t + h))
}

fn work_area() -> impl Strategy<Value = Rect> {
    (-20_000i32..20_000, -20_000i32..20_000, 0i32..12_000, 0i32..12_000).prop_map(|(l, t, w, h)| Rect::new(l, t, l + w, t + h))
}

#[derive(Debug, Clone)]
enum LayoutOp {
    Preset(usize),
    Cycle,
    Area(u32, u32),
    Split(u32, u32),
    Min(u32, u32),
    Show(u32),
    PlaceNew(u32),
    FocusStep(i32),
    SetFocus(usize),
    Zoom,
    Remove(u32, u32),
    Own(bool),
    Restore(usize, u32, u32, Vec<u32>, Vec<Vec<u32>>, usize),
}

fn layout_op() -> impl Strategy<Value = LayoutOp> {
    prop_oneof![
        (0usize..4).prop_map(LayoutOp::Preset),
        Just(LayoutOp::Cycle),
        (0u32..3000, 0u32..1500).prop_map(|(c, r)| LayoutOp::Area(c, r)),
        (0u32..200, 0u32..200).prop_map(|(c, r)| LayoutOp::Split(c, r)),
        (0u32..300, 0u32..300).prop_map(|(c, r)| LayoutOp::Min(c, r)),
        (0u32..12).prop_map(LayoutOp::Show),
        (0u32..12).prop_map(LayoutOp::PlaceNew),
        (-5i32..5).prop_map(LayoutOp::FocusStep),
        (0usize..8).prop_map(LayoutOp::SetFocus),
        Just(LayoutOp::Zoom),
        (0u32..12, 0u32..12).prop_map(|(i, p)| LayoutOp::Remove(i, p)),
        any::<bool>().prop_map(LayoutOp::Own),
        (
            0usize..4,
            0u32..120,
            0u32..120,
            prop::collection::vec(0u32..12, 0..6),
            prop::collection::vec(prop::collection::vec(0u32..12, 0..4), 0..6),
            0usize..8
        )
            .prop_map(|(p, a, b, s, g, f)| LayoutOp::Restore(p, a, b, s, g, f)),
    ]
}

#[derive(Debug, Clone)]
enum ShellOp {
    Add,
    Adopt(u32),
    Rename(u32, String),
    MoveTo(u32, usize),
    Activate(u32),
    Step(i32),
    Jump(usize),
    Remove(u32),
    Close(u32, u64),
}

fn shell_op() -> impl Strategy<Value = ShellOp> {
    prop_oneof![
        Just(ShellOp::Add),
        (0u32..20).prop_map(ShellOp::Adopt),
        (0u32..20, "\\PC{0,40}").prop_map(|(i, n)| ShellOp::Rename(i, n)),
        (0u32..20, 0usize..15).prop_map(|(i, t)| ShellOp::MoveTo(i, t)),
        (0u32..20).prop_map(ShellOp::Activate),
        (-20i32..20).prop_map(ShellOp::Step),
        (0usize..15).prop_map(ShellOp::Jump),
        (0u32..20).prop_map(ShellOp::Remove),
        (0u32..20, 0u64..10_000).prop_map(|(i, t)| ShellOp::Close(i, t)),
    ]
}

proptest! {
    // ---- settings ----

    #[test]
    fn settings_text_never_panics(text in "\\PC{0,300}") {
        let _ = config::parse_lenient(&text);
        let _ = config::try_parse(&text);
    }

    #[test]
    fn settings_bytes_never_panic(bytes in prop::collection::vec(any::<u8>(), 0..300)) {
        if let Ok(t) = config::decode_text(&bytes) {
            let _ = config::try_parse(&t);
        }
    }

    /// Random values on the real keys: parsing keeps what is valid, validation keeps it valid, and a save read back is the same.
    #[test]
    fn settings_validate_and_round_trip(obj in settings_object()) {
        let text = obj.to_string();
        let (cfg, _dropped) = config::parse_lenient(&text).expect("an object always parses leniently");
        let validated = config::try_parse(&serde_json::to_string(&cfg).unwrap()).expect("a parsed config is valid again");
        let saved = serde_json::to_string(&validated).unwrap();
        let again = config::try_parse(&saved).expect("a saved config reads back");
        prop_assert_eq!(saved, serde_json::to_string(&again).unwrap(), "validation is stable: a second pass changes nothing");
        prop_assert!(again.opacity >= config::MIN_OPACITY && again.opacity <= 100);
        prop_assert!(!again.profiles.is_empty());
        prop_assert!(!again.sizes.is_empty() && again.sizes.len() <= 8);
        if let Some(g) = &again.window {
            prop_assert!((240..=8000).contains(&g.w) && (120..=8000).contains(&g.h));
            prop_assert!(g.x.abs() <= config::COORD_LIMIT && g.y.abs() <= config::COORD_LIMIT);
        }
    }

    #[test]
    fn hotkeys_never_panic_and_always_have_a_real_modifier(s in "\\PC{0,30}") {
        if let Some((mods, vk)) = config::parse_hotkey(&s) {
            prop_assert!(mods & 0x4000 != 0, "MOD_NOREPEAT is always set");
            prop_assert!(mods & 0xB != 0, "Ctrl, Alt or Win is always part of it");
            prop_assert!(vk > 0 && vk < 0x100);
        }
    }

    #[test]
    fn hotkey_words_never_panic(parts in prop::collection::vec(prop::sample::select(vec![
        "ctrl", "alt", "shift", "win", "", "+", "f", "f0", "f25", "f24", "a", "é", "space", "[", "]", "pageup", "F12", "ß", "1"
    ]), 0..6)) {
        let _ = config::parse_hotkey(&parts.join("+"));
    }

    // ---- sessions ----

    #[test]
    fn session_text_never_panics(text in "\\PC{0,300}") {
        let _ = Session::parse(&text);
    }

    /// Session-shaped JSON with random values: a file that parses resolves against any shell ids without panicking.
    #[test]
    fn session_values_parse_and_resolve(
        shells in prop::collection::vec("[a-z]{0,8}", 0..12),
        active in 0usize..15, layout in prop::sample::select(vec!["single", "side-by-side", "stacked", "grid", "x"]),
        split in (0u32..150, 0u32..150), slots in prop::collection::vec(-3i32..15, 0..6), focus in 0usize..8,
        groups in prop::collection::vec(prop::collection::vec(0usize..15, 0..5), 0..6),
        names in prop::collection::vec("\\PC{0,30}", 0..12),
        ids in prop::collection::vec(1u32..30, 0..12),
        version in 0u32..4,
    ) {
        let text = json!({
            "version": version, "shells": shells, "active": active, "layout": layout, "split": [split.0, split.1],
            "slots": slots, "focus": focus, "groups": groups, "names": names, "windows": [],
        }).to_string();
        if let Some(s) = Session::parse(&text) {
            let _ = s.resolve(&ids);
        }
    }

    // ---- layout ----

    #[test]
    fn layout_operations_never_panic_and_keep_their_shape(ops in prop::collection::vec(layout_op(), 0..40), order in prop::collection::vec(0u32..12, 1..9)) {
        let mut l = Layout::new();
        l.start(order[0]);
        for op in ops {
            match op {
                LayoutOp::Preset(i) => { l.set_preset(Preset::ALL[i % Preset::ALL.len()], &order, order[0]); }
                LayoutOp::Cycle => { l.cycle(&order, order[0]); }
                LayoutOp::Area(c, r) => { l.set_area(c, r); }
                LayoutOp::Split(c, r) => l.set_split(c, r),
                LayoutOp::Min(c, r) => l.set_min(c, r),
                LayoutOp::Show(id) => l.show(id),
                LayoutOp::PlaceNew(id) => l.place_new(id),
                LayoutOp::FocusStep(d) => { l.focus_step(d); }
                LayoutOp::SetFocus(i) => { l.set_focus(i); }
                LayoutOp::Zoom => { l.toggle_zoom(); }
                LayoutOp::Remove(id, p) => l.remove(id, &order, p),
                LayoutOp::Own(o) => l.set_own(o),
                LayoutOp::Restore(p, a, b, s, g, f) => l.restore(Preset::ALL[p % Preset::ALL.len()], (a, b), s, g, f, &order),
            }
            let shown = l.shown();
            prop_assert!(shown.panes() <= l.preset().panes(), "never more panes drawn than the preset has");
            let (a, b) = l.split();
            prop_assert!((crate::layout::SPLIT_MIN..=crate::layout::SPLIT_MAX).contains(&a));
            prop_assert!((crate::layout::SPLIT_MIN..=crate::layout::SPLIT_MAX).contains(&b));
            // a cell names its pane in the chosen preset (a smaller window draws the focused pane and the ones after it)
            let cells = l.cells();
            prop_assert!(cells.len() <= shown.panes(), "more cells than drawn panes");
            for (cell, _) in &cells {
                prop_assert!(*cell < l.slots().len(), "a cell index past the panes");
            }
            prop_assert!(l.slots().is_empty() || l.focus() < l.slots().len(), "focus past the panes");
            let _ = l.focused_id();
            let _ = l.empty_panes();
        }
    }

    // ---- placement ----

    #[test]
    fn placement_never_panics_at_screen_scale(
        win in rect(), work in work_area(), others in prop::collection::vec(rect(), 0..6),
        corner in 0usize..8, step in -9i32..9, distance in 0i32..400, margin in 0i32..400, zone in 0i32..400,
        sizes in prop::collection::vec((0i32..9000, 0i32..9000), 0..8), dpi in (1i32..600, 1i32..600),
    ) {
        let _ = place::corner_of(win, work);
        let _ = place::corner_pos(corner, win.w(), win.h(), work, margin);
        let _ = place::fit_for_docking(win.w(), win.h(), work, margin);
        let _ = place::step_corner(corner, step);
        let fitted = place::fit_sizes(&sizes, work);
        let _ = place::next_size(&fitted, win.w(), win.h());
        let _ = place::snap_rect(win, work, distance, margin);
        let _ = place::corner_snap(win, work, zone);
        let _ = place::touches_corner(win, work);
        let _ = place::snap_to_rects(win, &others, distance);
        let _ = place::rescue_rect((win.w().max(1), win.h().max(1)), dpi, work, margin, step.abs(), 24);
        let mut all = others.clone();
        all.push(win);
        for start in 0..all.len() {
            let g = place::group_of(&all, start, 2);
            prop_assert!(g.iter().all(|i| *i < all.len()));
        }
        let mut drag = place::SnapDrag::new(win);
        for o in &others {
            let _ = drag.peek(*o);
            let _ = drag.step(*o, work, distance, margin, &all);
        }
    }

    /// A window that fits is docked inside the work area (the promise behind the corner hotkey).
    #[test]
    fn docking_stays_inside_the_work_area(w in 1i32..4000, h in 1i32..3000, work in work_area(), corner in 0usize..4, margin in 0i32..40) {
        prop_assume!(work.w() > 2 * margin + 10 && work.h() > 2 * margin + 10);
        let (fw, fh) = place::fit_for_docking(w, h, work, margin);
        let (x, y) = place::corner_pos(corner, fw, fh, work, margin);
        prop_assert!(x >= work.l && y >= work.t && x + fw <= work.r && y + fh <= work.b,
            "docked {fw}x{fh} at {x},{y} outside {work:?}");
    }

    // ---- tab lists and program places ----

    #[test]
    fn shell_list_operations_keep_it_consistent(ops in prop::collection::vec(shell_op(), 0..60)) {
        let mut s = Shells::new();
        for op in ops {
            match op {
                ShellOp::Add => { s.add("pwsh"); }
                ShellOp::Adopt(i) => s.adopt(i, "pwsh"),
                ShellOp::Rename(i, n) => { s.rename(i, &n); }
                ShellOp::MoveTo(i, t) => { s.move_to(i, t); }
                ShellOp::Activate(i) => { s.activate(i); }
                ShellOp::Step(d) => { s.step(d); }
                ShellOp::Jump(n) => { s.jump(n); }
                ShellOp::Remove(i) => { s.remove(i); }
                ShellOp::Close(i, t) => { s.request_close(i, t); }
            }
            let ids = s.ids();
            prop_assert!(ids.len() <= MAX_SHELLS);
            let mut uniq = ids.clone();
            uniq.sort_unstable();
            uniq.dedup();
            prop_assert_eq!(uniq.len(), ids.len(), "ids are unique");
            if !ids.is_empty() {
                prop_assert!(ids.contains(&s.active()), "the active shell is one of the list");
            }
            for e in s.entries() {
                prop_assert!(!e.name.chars().any(char::is_control), "no control characters in a tab name");
            }
        }
    }

    #[test]
    fn program_places_are_sanitized(raw in prop::collection::vec(("\\PC{0,30}", any::<[i32; 4]>()), 0..80)) {
        let mut places: Vec<Place> = raw.into_iter().map(|(app, rect)| Place { app, rect }).collect();
        gamepos::sanitize(&mut places);
        prop_assert!(places.len() <= gamepos::MAX_PLACES);
        for p in &places {
            prop_assert!(p.rect[2] >= 50 && p.rect[3] >= 50 && p.rect[2] <= 16000 && p.rect[3] <= 16000);
            prop_assert!(p.rect[0].abs() <= config::COORD_LIMIT && p.rect[1].abs() <= config::COORD_LIMIT);
            prop_assert!(!gamepos::ignored(&p.app));
        }
        let mut apps: Vec<&str> = places.iter().map(|p| p.app.as_str()).collect();
        apps.sort_unstable();
        let n = apps.len();
        apps.dedup();
        prop_assert_eq!(apps.len(), n, "one place per program");
    }

    #[test]
    fn exclusive_list_is_sanitized(raw in prop::collection::vec("\\PC{0,40}", 0..80)) {
        let mut list = raw;
        gamepos::sanitize_exclusive(&mut list);
        prop_assert!(list.len() <= gamepos::MAX_EXCLUSIVE);
        let mut l2 = list.clone();
        gamepos::sanitize_exclusive(&mut l2);
        prop_assert_eq!(list, l2, "sanitizing twice changes nothing");
    }

    #[test]
    fn env_expansion_never_panics(s in "[%A-Za-z0-9_ \\\\:éß]{0,60}") {
        let _ = crate::expand_env(&s);
    }
}

#[cfg(not(feature = "harness"))]
#[test]
fn the_user_folder_is_masked_in_the_log() {
    let Ok(home) = std::env::var("USERPROFILE") else { return };
    let line = format!(r"config: loaded {home}\AppData\Roaming\HUDshell\config.json; again {}", home.to_uppercase());
    let out = crate::redact(&line).into_owned();
    assert!(!out.to_lowercase().contains(&home.to_lowercase()), "{out}");
    assert_eq!(out.matches("%USERPROFILE%").count(), 2, "{out}");
    assert_eq!(crate::redact("nothing personal").as_ref(), "nothing personal");
}

#[cfg(not(feature = "harness"))]
#[test]
fn the_user_folder_is_masked_when_unicode_lowercasing_changes_byte_offsets() {
    let home = r"c:\users\i̇pek";
    let line = r"İ: C:\Users\İpek\config.json; Ⱥ: C:\USERS\İPEK";
    assert_eq!(crate::redact_profile(line, home), r"İ: %USERPROFILE%\config.json; Ⱥ: %USERPROFILE%");
}
