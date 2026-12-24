// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// Copyright (c) 2026 OmegaGiven and contributors

//! What the settings page holds, and the search over it. The page itself is
//! drawn in `ui/settings_page.rs`; every row there has an entry here with
//! the words people use for it, so search finds "black mode", "rubber" or
//! "opne" as well as the name on screen. All local, no network.

/// One thing on the settings page.
pub struct Setting {
    pub id: &'static str,
    pub section: &'static str,
    /// The name on screen.
    pub label: &'static str,
    /// Other words for it, separated by commas.
    pub words: &'static str,
}

/// The page's sections, top to bottom: (id, heading).
pub const SECTIONS: [(&str, &str); 11] = [
    ("sec.file", "File"),
    ("sec.page", "Page"),
    ("sec.insert", "Insert"),
    ("sec.look", "Appearance"),
    ("sec.tools", "Tools and bars"),
    ("sec.input", "Pen and input"),
    ("sec.share", "Sharing and server"),
    ("sec.account", "Account"),
    ("sec.plugins", "Plugins"),
    ("sec.keys", "Keyboard shortcuts"),
    ("sec.about", "About"),
];

macro_rules! settings {
    ($($sec:literal { $($id:literal $label:literal $words:literal)* })*) => {
        pub const SETTINGS: &[Setting] = &[$($(
            Setting { id: $id, section: $sec, label: $label, words: $words },
        )*)*];
    };
}

settings! {
    "sec.file" {
        "new" "New" "new canvas, new file, new page, blank, create, start over, fresh, empty page, add page"
        "open" "Open" "open file, load, load file, browse, find file, import file, read, get file, choose file, open canvas, open document"
        "save" "Save" "save file, keep, store, write, save now, save changes"
        "saveas" "Save as" "save copy, save a copy, download, download copy, duplicate file, back up, backup, offline copy, rename file, save to, save file as, ogp, ogpt"
        "export" "Export" "export picture, export pdf, png, jpg, jpeg, svg, pdf, image, save as picture, save as pdf, print, screenshot, share picture, convert"
        "import" "Import canvas" "bring in, insert file, add canvas, place canvas, combine, insert canvas"
        "pages" "All pages" "pages, my files, files, documents, folders, workspaces, library of pages, list, rename page, delete page, delete file, rename"
        "recent" "Recent" "recent files, history, last opened, previous, open recent, reopen, latest"
    }
    "sec.page" {
        "paper" "Paper" "grid, grid lines, dots, dotted, squared, lined, graph paper, background, plain, ruled, canvas background, squares"
        "rulers" "Rulers" "ruler, measure, measurements, guides, units"
        "home" "Home" "home view, go home, reset view, reset zoom, start, centre, center, back to start, zoom to normal, lost"
        "search" "Search text" "find, find text, search canvas, look for, find words"
        "views" "Views" "bookmarks, bookmark, saved views, places, saved places, favourites, favorites, go to"
        "timeline" "Timeline" "history, playback, replay, versions, version history, time travel, earlier, restore, undo history"
        "layers" "Layers" "layer, hide layer, lock layer, stack, order"
        "frames" "Frames" "frame, artboard, artboards, slides, presentation"
    }
    "sec.insert" {
        "paste" "Paste" "clipboard, insert copied, paste image"
        "picture" "Picture / PDF" "picture, insert picture, image, photo, photos, insert image, add image, import picture, import pdf, insert pdf, jpg, png"
        "library" "Library" "stickers, sticker, saved drawings, stamps, clip art, templates"
        "symbols" "Symbols" "flowchart, electrical, mechanical, icons, schematic, parts"
    }
    "sec.look" {
        "dark" "Dark mode" "dark theme, dark, black mode, black, night, night mode, theme, light mode, light theme, light, day mode, white mode, invert, colour scheme, color scheme, eyes, dim, appearance"
        "size" "Size" "ui size, interface size, scale, bigger, smaller, larger, zoom interface, button size, big buttons, small buttons, text size of menus, too small, too big"
        "fullscreen" "Full screen" "fullscreen, maximise, maximize, hide browser, hide status bar, immersive, whole screen"
        "hints" "Helper text" "hints, help, tips, tooltips, explanations, instructions, how to"
        "perf" "Frame time" "show frame time, fps, frames per second, performance, speed, lag, slow, slowness, benchmark"
    }
    "sec.tools" {
        "from" "Tools from" "bar, reticle, tool bar, taskbar, task bar, toolbar, quick bar, hotbar, radial menu, radial, wheel, ring, round menu, circle menu, fan, hide toolbar, show toolbar, hide bar, show tools, hide tools, tool button"
        "panel" "Tool panel" "tool settings, brush settings, show panel, hide panel, properties, side panel, color panel, colour panel"
        "bars" "Toolbars and inventory" "inventory, bag, toolbars, saved tools, slots, presets, add toolbar, new toolbar, edit toolbar, customise toolbar, customize toolbar"
        "layout" "Move the controls" "edit layout, layout, rearrange, move buttons, move toolbar, position, left handed, left hand, lefty, reset layout"
        "diagram" "Diagram mode" "diagram, connect, connectors, sticky arrows, snap arrows, flowchart lines, attach lines"
        "profile" "Whose tools" "whose tools and settings, sync settings, sync tools, my settings, whose settings, device settings, account settings, profile"
        "tool.pen" "Brush" "pen, pencil, draw, ink, paint, marker, write, line, brush colour, color"
        "tool.texture" "Texture" "texture brush, spray, chalk, pattern, foliage, watercolour, watercolor"
        "tool.highlighter" "Highlighter" "highlight, marker pen, yellow, fluorescent"
        "tool.bucket" "Bucket" "fill, paint bucket, flood fill, color in, colour in, fill colour"
        "tool.eraser" "Eraser" "rubber, erase, rub out, remove ink, clear, delete ink, wipe"
        "tool.select" "Select" "selection, pick, choose, move things, arrow, cursor, pointer, resize, rotate"
        "tool.lasso" "Lasso" "free select, freehand select, loop select, circle things"
        "tool.shapes" "Shapes" "shape, rectangle, square, circle, ellipse, arrow, line, polygon, star, triangle, diamond, box"
        "tool.text" "Text" "type, words, write text, font, fonts, letters, label, textbox, text box, note"
        "tool.hand" "Pan" "hand, move canvas, scroll, drag canvas, move around"
        "tool.portal" "Portal" "window, magic window, link view, teleport, doorway"
        "tool.write" "Write" "handwriting, handwriting to text, ocr, convert handwriting, recognise, recognize"
    }
    "sec.input" {
        "pressure" "Pen pressure" "pressure, stylus, s pen, apple pencil, pressure sensitivity, thickness, tablet, wacom, line width"
        "spell" "Spell check" "spelling, spellcheck, spell checker, autocorrect, typos, dictionary, red underline, misspelled, grammar"
    }
    "sec.share" {
        "live.name" "Your name" "my name, display name, nickname, user name, who am i"
        "live" "Share live" "share, collaborate, collaboration, multiplayer, draw together, invite, host, link, live, together, friends, send link, stop sharing"
        "relay" "Relay" "share via relay, relay server, relay address"
        "join" "Join" "join link, paste link, join page, invitation, open link, open shared"
        "connect" "Connect to server" "server, workspace, add server, server address, self hosted, sign in to server, url"
        "folder" "Sync folder" "sync, dropbox, syncthing, google drive, cloud, onedrive, shared folder, synchronise, synchronize"
        "merge" "Merge copy" "merge, merge file, combine copies, bring together, conflicts"
        "changes" "Save changes only" "changes, changes copy, diff, difference, patch, export changes"
    }
    "sec.account" {
        "account" "Account" "my account, sign in, signin, log in, login, sign out, log out, logout, og studio, vault, og vault, profile, user, switch account, delete account, password, cloud"
    }
    "sec.plugins" {
        "plugins" "Plugins" "plugin, extensions, extension, add ons, addons, install plugin, packs, pack, mods, share my toolbars"
    }
    "sec.keys" {
        "keys" "Keyboard shortcuts" "hotkeys, hotkey, keys, shortcuts, shortcut, key bindings, keybindings, rebind, keyboard, ctrl"
    }
    "sec.about" {
        "version" "Version" "about, version number, app version, which version, build, update, updates, release"
        "tour" "Tour" "tutorial, guide, help, getting started, learn, how to use, introduction"
    }
}

/// Words that say nothing about which setting is meant.
const FILLER: [&str; 38] = [
    "a", "an", "the", "to", "of", "in", "on", "off", "for", "and", "or", "is", "it", "i", "my",
    "me", "do", "does", "how", "can", "where", "what", "want", "please", "turn", "set", "make",
    "change", "enable", "disable", "switch", "use", "with", "at", "this", "setting", "settings",
    "option",
];

/// Lowercase words, spelled one way (colour = color), without accents.
fn words(s: &str) -> Vec<String> {
    let flat: String = s
        .chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .collect();
    flat.split_whitespace()
        .map(|w| {
            w.replace("colour", "color")
                .replace("favourite", "favorite")
                .replace("centre", "center")
                .replace("grey", "gray")
                .replace("isation", "ization")
        })
        .map(|w| match w.strip_suffix("ise") {
            // customise, synchronise, maximise (not "precise", "noise").
            Some(stem) if stem.len() > 5 => format!("{stem}ize"),
            _ => w,
        })
        .collect()
}

/// Edits between two words (insert, delete, replace, swap two neighbours).
fn distance(a: &[char], b: &[char]) -> usize {
    let (n, m) = (a.len(), b.len());
    let mut d = vec![vec![0usize; m + 1]; n + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=n {
        for j in 1..=m {
            let same = (a[i - 1] != b[j - 1]) as usize;
            let mut v = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + same);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = v;
        }
    }
    d[n][m]
}

/// How alike a typed word and a known one are: 1 the same, 0 unrelated.
fn alike(typed: &str, known: &str) -> f32 {
    if typed == known {
        return 1.0;
    }
    let t: Vec<char> = typed.chars().collect();
    let k: Vec<char> = known.chars().collect();
    // Still typing it, or an ending more or less (save / saving, dot / dots).
    if t.len() >= 2 && known.starts_with(typed) {
        return 0.8 + 0.15 * t.len() as f32 / k.len() as f32;
    }
    if k.len() >= 4 && typed.starts_with(known) && t.len() - k.len() <= 3 {
        return 0.85;
    }
    let allowed = match t.len() {
        0..=3 => 0,
        4..=5 => 1,
        6..=8 => 2,
        _ => 3,
    };
    if allowed == 0 {
        return 0.0;
    }
    let near = |b: &[char]| {
        let d = distance(&t, b);
        if d <= allowed {
            0.9 - 0.9 * d as f32 / t.len() as f32
        } else {
            0.0
        }
    };
    // The whole word, or (still typing) its beginning.
    let whole = near(&k);
    let start = if k.len() > t.len() {
        near(&k[..t.len()]) * 0.85
    } else {
        0.0
    };
    whole.max(start)
}

/// An entry made ready to search.
struct Indexed {
    id: &'static str,
    /// The label first, then its other words, then the section's name.
    phrases: Vec<Vec<String>>,
}

fn index() -> &'static [Indexed] {
    static I: std::sync::OnceLock<Vec<Indexed>> = std::sync::OnceLock::new();
    I.get_or_init(|| {
        let sections = SECTIONS.iter().map(|&(id, name)| Indexed {
            id,
            phrases: vec![words(name)],
        });
        SETTINGS
            .iter()
            .map(|s| Indexed {
                id: s.id,
                phrases: std::iter::once(words(s.label))
                    .chain(s.words.split(',').map(words))
                    .collect(),
            })
            .chain(sections)
            .collect()
    })
}

/// How well entry `e` answers the query, 0 to 100.
fn score(e: &Indexed, query: &[String]) -> f32 {
    let useful: Vec<&String> = query
        .iter()
        .filter(|w| !FILLER.contains(&w.as_str()))
        .collect();
    let useful = if useful.is_empty() {
        query.iter().collect()
    } else {
        useful
    };
    let joined: String = useful.iter().map(|s| s.as_str()).collect();
    let mut best = 0.0f32;
    for (i, phrase) in e.phrases.iter().enumerate() {
        // The name on screen counts a little more than its other words.
        let weight = if i == 0 { 1.0 } else { 0.95 };
        if phrase.is_empty() {
            continue;
        }
        // Every typed word against this phrase's best word for it...
        let hit: f32 = useful
            .iter()
            .map(|q| phrase.iter().map(|p| alike(q, p)).fold(0.0, f32::max))
            .sum::<f32>()
            / useful.len() as f32;
        // ...and how much of the phrase that covers.
        let cover = (useful.len() as f32 / phrase.len() as f32).min(1.0);
        best = best.max(weight * hit * (80.0 + 20.0 * cover));
        // Run together, or split differently: "darkmode", "full screen".
        let run: String = phrase.concat();
        best = best.max(weight * alike(&joined, &run) * 97.0);
    }
    // Words found in different phrases of the same entry.
    let spread: f32 = useful
        .iter()
        .map(|q| {
            e.phrases
                .iter()
                .flatten()
                .map(|p| alike(q, p))
                .fold(0.0, f32::max)
        })
        .sum::<f32>()
        / useful.len() as f32;
    best.max(spread * 70.0)
}

/// The entries that answer `query`, best first.
pub fn search(query: &str) -> Vec<&'static str> {
    let q = words(query);
    if q.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(f32, &'static str)> = index()
        .iter()
        .map(|e| (score(e, &q), e.id))
        .filter(|h| h.0 >= 45.0)
        .collect();
    // Stable: a tie keeps the page's order.
    hits.sort_by(|a, b| b.0.total_cmp(&a.0));
    let top = hits.first().map_or(0.0, |h| h.0);
    hits.retain(|h| h.0 >= top * 0.7);
    hits.into_iter().map(|h| h.1).collect()
}

/// The name of an entry or section, and the section it is in.
pub fn name_of(id: &str) -> (&'static str, &'static str) {
    let heading = |sec: &str| SECTIONS.iter().find(|s| s.0 == sec).map_or("", |s| s.1);
    match SETTINGS.iter().find(|s| s.id == id) {
        Some(s) => (s.label, heading(s.section)),
        None => (heading(id), ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What people type, and the setting they mean.
    const MEANT: &[(&str, &str)] = &[
        // Dark mode, by any name.
        ("dark mode", "dark"),
        ("black mode", "dark"),
        ("night", "dark"),
        ("night mode", "dark"),
        ("dark theme", "dark"),
        ("theme", "dark"),
        ("light mode", "dark"),
        ("darkmode", "dark"),
        ("drak mode", "dark"),
        ("turn on dark mode", "dark"),
        ("DARK", "dark"),
        ("blck mode", "dark"),
        // Files.
        ("open", "open"),
        ("opne", "open"),
        ("load", "open"),
        ("load file", "open"),
        ("how do i open a file", "open"),
        ("save", "save"),
        ("saev", "save"),
        ("how do I save a file?", "save"),
        ("save as", "saveas"),
        ("save a copy", "saveas"),
        ("download", "saveas"),
        ("backup", "saveas"),
        ("export", "export"),
        ("exprot", "export"),
        ("pdf", "export"),
        ("png", "export"),
        ("print", "export"),
        ("new file", "new"),
        ("blank", "new"),
        ("recent files", "recent"),
        ("my files", "pages"),
        ("import", "import"),
        // Tools.
        ("eraser", "tool.eraser"),
        ("rubber", "tool.eraser"),
        ("erasor", "tool.eraser"),
        ("pencil", "tool.pen"),
        ("color", "tool.pen"),
        ("colour", "tool.pen"),
        ("paint bucket", "tool.bucket"),
        ("circle", "tool.shapes"),
        ("font", "tool.text"),
        // Bars.
        ("reticle", "from"),
        ("reticule", "from"),
        ("radial menu", "from"),
        ("toolbar", "from"),
        ("taskbar", "from"),
        ("inventory", "bars"),
        ("inventroy", "bars"),
        ("move buttons", "layout"),
        ("left handed", "layout"),
        // The rest.
        ("grid", "paper"),
        ("graph paper", "paper"),
        ("dots", "paper"),
        ("full screen", "fullscreen"),
        ("fullscreen", "fullscreen"),
        ("maximise", "fullscreen"),
        ("maximize", "fullscreen"),
        ("bigger", "size"),
        ("spelling", "spell"),
        ("autocorrect", "spell"),
        ("fps", "perf"),
        ("stylus", "pressure"),
        ("bookmarks", "views"),
        ("favourites", "views"),
        ("version history", "timeline"),
        ("photo", "picture"),
        ("stickers", "library"),
        ("collaborate", "live"),
        ("invite", "live"),
        ("server", "connect"),
        ("dropbox", "folder"),
        ("log in", "account"),
        ("login", "account"),
        ("sign out", "account"),
        ("hotkeys", "keys"),
        ("shortcuts", "keys"),
        ("extensions", "plugins"),
        ("version", "version"),
    ];

    #[test]
    fn people_find_what_they_mean() {
        let wrong: Vec<String> = MEANT
            .iter()
            .filter_map(|(q, want)| {
                let got = search(q);
                (got.first() != Some(want)).then(|| format!("{q:?}: want {want}, got {got:?}"))
            })
            .collect();
        assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
    }

    #[test]
    fn found_while_still_typing() {
        for (q, want) in [
            ("da", "dark"),
            ("blac", "dark"),
            ("exp", "export"),
            ("rubb", "tool.eraser"),
        ] {
            assert!(
                search(q).iter().take(3).any(|i| *i == want),
                "{q}: {:?}",
                search(q)
            );
        }
    }

    #[test]
    fn nonsense_finds_nothing() {
        for q in ["", "   ", "zzqx", "xylophone"] {
            assert!(search(q).is_empty(), "{q}: {:?}", search(q));
        }
    }

    #[test]
    fn every_entry_is_found_by_its_own_name() {
        for s in SETTINGS {
            let got = search(s.label);
            assert!(
                got.iter().take(3).any(|i| *i == s.id),
                "{}: {got:?}",
                s.label
            );
        }
    }

    #[test]
    fn ids_are_unique_and_sections_exist() {
        let mut seen = std::collections::HashSet::new();
        for s in SETTINGS {
            assert!(seen.insert(s.id), "{} twice", s.id);
            assert!(SECTIONS.iter().any(|x| x.0 == s.section));
            assert!(!s.words.is_empty());
        }
    }
}
