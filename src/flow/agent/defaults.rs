//! Pure side of the "Padrões de imagem" sub-panel, read only by `check_ui` since stage 2c: which dimension a choice
//! group sets (by its entries) and the `options` map built from it.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// A setting the sub-panel may offer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Dim {
    Model,
    AspectRatio,
    Resolution,
    Reasoning,
    Count,
}

/// One choice of a group: a radio or a menu entry (text without icons and the leading 🍌).
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub(super) struct Entry {
    pub text: String,
    #[serde(default)]
    pub checked: bool,
    #[serde(default)]
    pub disabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    Radiogroup,
    Menu,
}

/// A choice group of the sub-panel; `index` among the panel's radio groups or menu openers.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(super) struct Group {
    pub label: Option<String>,
    pub kind: Kind,
    #[serde(skip)]
    pub index: usize,
    pub dimension: Option<Dim>,
    pub entries: Vec<Entry>,
}

/// `N` of "x2", "2", "2 saídas" or "2 outputs"; never of a ratio ("21:9").
pub(super) fn count_of(text: &str) -> Option<u8> {
    let text = text.trim();
    let text = text.strip_prefix(['x', 'X']).unwrap_or(text);
    let digits = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    let rest = &text[digits..];
    if digits == 0 || !(rest.is_empty() || rest.starts_with(char::is_whitespace)) {
        return None;
    }
    text[..digits].parse().ok()
}

fn first_word(text: &str) -> String {
    text.split_whitespace()
        .next()
        .unwrap_or_default()
        .to_lowercase()
}

fn is_ratio(text: &str) -> bool {
    first_word(text).split_once(':').is_some_and(|(a, b)| {
        !a.is_empty() && !b.is_empty() && (a.chars().chain(b.chars())).all(|c| c.is_ascii_digit())
    })
}

const RESOLUTIONS: [&str; 3] = ["1k", "2k", "4k"];
const EFFORTS: [&str; 7] = ["baixo", "médio", "medio", "alto", "low", "medium", "high"];

/// The dimension a group sets, from its entries: any "Nano Banana" is the model; otherwise every entry has to look
/// like a ratio, a resolution, a reasoning level or a count. `None` when nothing fits.
pub(super) fn classify(entries: &[Entry]) -> Option<Dim> {
    let texts: Vec<&str> = entries.iter().map(|entry| entry.text.as_str()).collect();
    if texts.is_empty() {
        return None;
    }
    let all = |test: &dyn Fn(&str) -> bool| texts.iter().all(|text| test(text));
    if texts
        .iter()
        .any(|text| text.to_lowercase().contains("nano banana"))
    {
        Some(Dim::Model)
    } else if all(&is_ratio) {
        Some(Dim::AspectRatio)
    } else if all(&|text| RESOLUTIONS.contains(&first_word(text).as_str())) {
        Some(Dim::Resolution)
    } else if all(&|text| EFFORTS.contains(&first_word(text).as_str())) {
        Some(Dim::Reasoning)
    } else if all(&|text| count_of(text).is_some()) {
        Some(Dim::Count)
    } else {
        None
    }
}

/// `nanobanana_status.options` from the sub-panel, in the old popover's shape plus `counts`, `resolutions` and
/// `reasoning_levels`; `None` unless the model, ratio and count groups were all found.
pub(super) fn options_of(groups: &[Group], caption: Option<&str>) -> Option<Value> {
    let of = |dim: Dim| groups.iter().find(|group| group.dimension == Some(dim));
    let texts = |group: &Group| -> Vec<String> {
        group
            .entries
            .iter()
            .map(|entry| entry.text.clone())
            .collect()
    };
    let checked = |group: &Group| {
        group
            .entries
            .iter()
            .find(|entry| entry.checked)
            .map(|entry| entry.text.clone())
    };
    let (model, ratio, count) = (of(Dim::Model)?, of(Dim::AspectRatio)?, of(Dim::Count)?);
    Some(json!({
        "model": checked(model), "models": texts(model),
        "aspect_ratio": checked(ratio).map(|text| first_word(&text)), "aspect_ratios": texts(ratio),
        "counts": texts(count),
        "resolutions": of(Dim::Resolution).map(texts),
        "reasoning_levels": of(Dim::Reasoning).map(texts),
        "groups": groups.iter().map(|group| json!({"label": group.label, "options": group.entries})).collect::<Vec<_>>(),
        "credits": null, "trigger": caption,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(texts: &[&str]) -> Vec<Entry> {
        texts
            .iter()
            .map(|text| Entry {
                text: (*text).to_owned(),
                checked: false,
                disabled: false,
            })
            .collect()
    }

    #[test]
    fn counts_come_from_digits_with_an_optional_x_or_a_word() {
        for (text, count) in [
            ("x2", 2),
            ("2", 2),
            ("3 saídas", 3),
            (" 4 outputs", 4),
            ("X1", 1),
        ] {
            assert_eq!(count_of(text), Some(count), "{text}");
        }
        for bad in ["21:9", "", "x", "2k", "Alto", "16:9 Widescreen"] {
            assert_eq!(count_of(bad), None, "{bad}");
        }
    }

    #[test]
    fn groups_are_classified_by_their_entries() {
        assert_eq!(
            classify(&entries(&["Nano Banana 3", "Nano Banana Pro"])),
            Some(Dim::Model)
        );
        assert_eq!(
            classify(&entries(&["16:9 Widescreen", "1:1 Perfil"])),
            Some(Dim::AspectRatio)
        );
        assert_eq!(classify(&entries(&["1k", "2K"])), Some(Dim::Resolution));
        assert_eq!(
            classify(&entries(&["Baixo", "Médio", "Alto"])),
            Some(Dim::Reasoning)
        );
        assert_eq!(classify(&entries(&["x1", "x2"])), Some(Dim::Count));
        assert_eq!(classify(&entries(&["1", "2", "3", "4"])), Some(Dim::Count));
        assert_eq!(classify(&entries(&["Sempre", "Nunca"])), None);
        assert_eq!(
            classify(&entries(&["16:9", "Sempre"])),
            None,
            "every entry has to fit"
        );
        assert_eq!(classify(&[]), None);
    }

    #[test]
    fn options_need_the_model_ratio_and_count_groups() {
        let group = |dim: Dim, texts: &[&str]| Group {
            label: Some("g".into()),
            kind: Kind::Menu,
            index: 0,
            dimension: Some(dim),
            entries: entries(texts),
        };
        let mut ratio = group(Dim::AspectRatio, &["16:9 Widescreen", "1:1 Perfil"]);
        ratio.entries[0].checked = true;
        let groups = vec![
            group(Dim::Model, &["Nano Banana 3"]),
            ratio,
            group(Dim::Count, &["1", "2"]),
        ];
        let mapped = options_of(&groups, Some("cap")).unwrap();
        assert_eq!(mapped["aspect_ratio"], "16:9");
        assert!(mapped["model"].is_null(), "nothing checked");
        assert_eq!(mapped["counts"], json!(["1", "2"]));
        assert!(mapped["resolutions"].is_null());
        assert_eq!(mapped["trigger"], "cap");
        assert_eq!(mapped["groups"][1]["options"][0]["checked"], true);
        assert!(options_of(&groups[..2], None).is_none());
        let value = serde_json::to_value(&groups[0]).unwrap();
        assert_eq!(value["kind"], "menu");
        assert_eq!(value["dimension"], "model");
        assert!(value.get("index").is_none());
    }
}
