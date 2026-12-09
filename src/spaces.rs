//! Spaces: named sets of tabs, each with its own cookies and logins (Personal, Work,
//! Dev, and any you create in the space picker, ⌘⇧S).
//!
//! They're listed in ~/.config/genz/spaces.tsv, one per line:
//! number, name, cookie store ID, colour. The number names the space's saved tabs file
//! (session-3.tsv) and never changes, so deleting one space doesn't mix up the others.
//! The first space is always Personal: number 0, the default cookie store (the logins
//! you had before spaces existed), and no colour.

/// A colour as red, green and blue, each 0 to 1.
pub type Rgb = (f64, f64, f64);

#[derive(Clone, Debug, PartialEq)]
pub struct Space {
    pub num: usize,
    pub name: String,
    /// The UUID of the space's own WKWebsiteDataStore; empty = the default store.
    pub store: String,
    pub color: Option<Rgb>,
}

/// Accents for spaces, in the order new spaces get them: blue, green, orange, pink,
/// purple, teal.
const PALETTE: [Rgb; 6] = [
    (0.39, 0.62, 1.0),
    (0.36, 0.82, 0.53),
    (1.0, 0.62, 0.29),
    (0.96, 0.42, 0.67),
    (0.66, 0.5, 1.0),
    (0.3, 0.8, 0.85),
];

fn file() -> std::path::PathBuf {
    crate::store::dir().join("spaces.tsv")
}

/// The spaces Gen Z started with. Their store IDs are the ones 1.1 used, so their
/// logins carry over.
fn defaults() -> Vec<Space> {
    vec![
        Space { num: 0, name: "Personal".into(), store: String::new(), color: None },
        Space { num: 1, name: "Work".into(), store: "6B1F0C2E-5D7A-4E33-9A51-2C0E8F4B7A01".into(), color: Some(PALETTE[0]) },
        Space { num: 2, name: "Dev".into(), store: "6B1F0C2E-5D7A-4E33-9A51-2C0E8F4B7A02".into(), color: Some(PALETTE[1]) },
    ]
}

pub fn load() -> Vec<Space> {
    let all = std::fs::read_to_string(file()).map(|t| parse(&t)).unwrap_or_default();
    if all.first().is_some_and(|s| s.num == 0) { all } else { defaults() }
}

fn parse(text: &str) -> Vec<Space> {
    text.lines()
        .filter_map(|l| {
            let mut f = l.split('\t');
            let num = f.next()?.trim().parse().ok()?;
            let name = f.next()?.trim().to_string();
            let store = f.next().unwrap_or("").trim().to_string();
            let color = f.next().and_then(unhex);
            (!name.is_empty()).then_some(Space { num, name, store, color })
        })
        .collect()
}

fn format(all: &[Space]) -> String {
    all.iter().map(|s| format!("{}\t{}\t{}\t{}\n", s.num, s.name, s.store, s.color.map(hex).unwrap_or_default())).collect()
}

pub fn save(all: &[Space]) -> Result<(), String> {
    std::fs::create_dir_all(crate::store::dir())
        .and_then(|()| std::fs::write(file(), format(all)))
        .map_err(|e| format!("Couldn't save the spaces: {e}"))
}

/// A new space called `name`: the next unused number, a new cookie store, and the
/// first colour no other space has (or the next one round the palette).
pub fn create(all: &[Space], name: &str, store_id: String) -> Space {
    let num = all.iter().map(|s| s.num).max().unwrap_or(0) + 1;
    // Compared as saved (#rrggbb): colours read back from the file are rounded.
    let taken = |c: &Rgb| all.iter().any(|s| s.color.map(hex) == Some(hex(*c)));
    let color = PALETTE.iter().find(|c| !taken(c)).copied().unwrap_or(PALETTE[num % PALETTE.len()]);
    Space { num, name: name.trim().to_string(), store: store_id, color: Some(color) }
}

fn hex((r, g, b): Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", (r * 255.0).round() as u8, (g * 255.0).round() as u8, (b * 255.0).round() as u8)
}

fn unhex(text: &str) -> Option<Rgb> {
    let t = text.trim().strip_prefix('#')?;
    let c = |i: usize| u8::from_str_radix(t.get(i..i + 2)?, 16).ok().map(|v| f64::from(v) / 255.0);
    Some((c(0)?, c(2)?, c(4)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spaces_round_trip_and_new_ones_get_free_numbers_and_colours() {
        let all = defaults();
        let back = parse(&format(&all));
        assert_eq!(back.len(), 3);
        assert_eq!(back[1].name, "Work");
        assert_eq!(back[1].store, all[1].store);
        assert_eq!(back[0].color, None);
        let new = create(&back, " Study ", "X".into());
        assert_eq!((new.num, new.name.as_str()), (3, "Study"));
        assert!(!back.iter().any(|s| s.color.map(hex) == new.color.map(hex)), "a new space gets an unused colour");
        assert_eq!(parse("bad line\n5\tA\t\t\n"), vec![Space { num: 5, name: "A".into(), store: String::new(), color: None }]);
    }
}
