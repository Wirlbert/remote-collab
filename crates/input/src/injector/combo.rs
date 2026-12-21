use super::*;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct Combo {
    pub code: String,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

pub(super) type Cache = HashMap<Win, (Instant, HashMap<Combo, u32>)>;

fn normalize(text: &str) -> Option<Combo> {
    let mut combo = Combo::default();
    for part in text.split('+') {
        let part = part.trim().to_ascii_uppercase();
        match part.as_str() {
            "CTRL" | "CONTROL" | "STRG" if !combo.ctrl => combo.ctrl = true,
            "ALT" if !combo.alt => combo.alt = true,
            "SHIFT" if !combo.shift => combo.shift = true,
            _ if !combo.code.is_empty() => return None,
            key => {
                combo.code = match key {
                    "INS" => "Insert".into(),
                    "DEL" => "Delete".into(),
                    "PGUP" => "PageUp".into(),
                    "PGDN" => "PageDown".into(),
                    "SPACE" => "Space".into(),
                    "ENTER" => "Enter".into(),
                    _ => match key.as_bytes() {
                        [b'A'..=b'Z'] => format!("Key{key}"),
                        [b'0'..=b'9'] => format!("Digit{key}"),
                        [b'F', b'1'..=b'9'] | [b'F', b'1', b'0'..=b'2'] => part,
                        _ => return None,
                    },
                }
            }
        }
    }
    (!combo.code.is_empty()).then_some(combo)
}

fn collect(items: &[MenuItem], commands: &mut HashMap<Combo, u32>) {
    for item in items {
        match item {
            MenuItem::Command {
                enabled: true,
                label,
                id,
                ..
            } => {
                if let Some((_, key)) = label.split_once('\t')
                    && let Some(combo) = normalize(key)
                {
                    commands.entry(combo).or_insert(*id);
                }
            }
            MenuItem::Submenu {
                enabled: true,
                items,
                ..
            } => collect(items, commands),
            _ => {}
        }
    }
}

impl<D: Desktop> Injector<D> {
    pub(super) fn combo(&mut self, w: Win, combo: Combo, now: Instant) -> Posted {
        let root = self.desktop.root(w);
        self.check(root)?;
        if combo.alt && !combo.ctrl && !combo.shift {
            match combo.code.as_str() {
                "F4" => return self.desktop.system_command(root, SystemCommand::Close),
                "Space" => {
                    let origin = self
                        .desktop
                        .window_rect(root)
                        .ok_or(Reason::NoTarget)?
                        .origin;
                    return self.open_menu(root, true, origin);
                }
                _ => {}
            }
        }
        self.accelerators
            .retain(|_, (at, _)| now.duration_since(*at) < Duration::from_secs(2));
        let (_, commands) = self.accelerators.entry(root).or_insert_with(|| {
            let mut commands = HashMap::new();
            collect(&self.desktop.accelerators(root), &mut commands);
            (now, commands)
        });
        let command = commands.get(&combo).copied();
        // Menu initialization can block while the target closes or control is revoked.
        if !self.allowed() {
            return Ok(());
        }
        if let Some(id) = command {
            self.check(root)?;
            return self.desktop.menu_command(root, false, id);
        }
        self.check(w)?;
        self.desktop.post_combo(w, &combo)?;
        self.feedback = Some(crate::protocol::Notice::ComboUnverified);
        Ok(())
    }
}

#[test]
fn menu_shortcut_spelling() {
    for (label, code, ctrl, alt, shift) in [
        ("Ctrl+Shift+S", "KeyS", true, false, true),
        ("Shift+Ctrl+s", "KeyS", true, false, true),
        ("Control+O", "KeyO", true, false, false),
        ("Ctrl+PgDn", "PageDown", true, false, false),
        ("Alt+F4", "F4", false, true, false),
        ("F5", "F5", false, false, false),
        ("Strg + 3", "Digit3", true, false, false),
    ] {
        assert_eq!(
            normalize(label),
            Some(Combo {
                code: code.into(),
                ctrl,
                alt,
                shift
            })
        );
    }
    for label in [
        "Ctrl+",
        "Ctrl+A+B",
        "Ctrl+F13",
        "Ctrl+Unknown",
        "Ctrl+Ctrl+S",
    ] {
        assert_eq!(normalize(label), None);
    }
}
