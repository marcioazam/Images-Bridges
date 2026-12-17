//! Which rendered tiles are this call's new generations (stage 2d, docs/2026-12-17-nanobanana-flow-agente-imagem.md):
//! the virtual grid renders a window that can move with the send and bring in an old upload below the baseline tiles
//! (real failure of 2026-12-17T06:54Z), so a new id alone is not a generation.

use super::GridState;
use serde_json::{json, Value};

/// `ref-<digits>-<8 hex>.<png|jpg|jpeg|webp>`, case-insensitive: the name the bridge stages a reference under in any
/// call (`upload::stage_references`), which Flow shows as the upload tile's title.
fn staged_name(title: &str) -> bool {
    let lower = title.to_ascii_lowercase();
    let Some((number, rest)) = lower.strip_prefix("ref-").and_then(|r| r.split_once('-')) else {
        return false;
    };
    let Some((hex, ext)) = rest.split_once('.') else {
        return false;
    };
    !number.is_empty()
        && number.bytes().all(|b| b.is_ascii_digit())
        && hex.len() == 8
        && hex.bytes().all(|b| b.is_ascii_hexdigit())
        && matches!(ext, "png" | "jpg" | "jpeg" | "webp")
}

/// The `redo` of the `n`th image tile: `None` without a hotbar (or a short list).
fn redo(state: &GridState, n: usize) -> Option<bool> {
    state.redo.get(n).copied().flatten()
}

/// `check_ui`'s read of the grid, as `new_ids` sees it: per rendered image tile its DOM `index`, whether its title is a
/// staged upload name and its `redo`. Never an id, a title or a URL (the project's media stay out of the output).
pub(super) fn report(state: &GridState) -> Value {
    let tiles: Vec<Value> = (0..state.ids.len())
        .map(|n| {
            let title = state.titles.get(n).map_or("", String::as_str);
            json!({"index": state.index.get(n), "staged_upload": staged_name(title), "redo": redo(state, n)})
        })
        .collect();
    json!({"top": state.top, "pending": state.pending, "tiles": tiles})
}

/// The ids of `state` that are new generations, in grid order. Each one is:
/// 1. not in `baseline`;
/// 2. not an upload: its title is neither one of this call's `uploads` nor a staged name of any call, and its hotbar,
///    when the tile shows one, has `redo`;
/// 3. at the head of the grid: before the first baseline tile still rendered (DOM order) or, with none rendered, the
///    grid at the top and the tile among the first `want` + pending tiles.
///
/// Tiles that fail 2 or 3 are ignored: the wait goes on for the real ones.
pub(in crate::flow) fn new_ids(
    state: &GridState,
    baseline: &[String],
    uploads: &[String],
    want: usize,
) -> Vec<String> {
    let index = |n: usize| state.index.get(n).copied();
    let first_old = (0..state.ids.len())
        .filter(|&n| baseline.contains(&state.ids[n]))
        .filter_map(index)
        .min();
    let at_head = |at: usize| match first_old {
        Some(first) => at < first,
        None => state.top && at < want + state.pending,
    };
    state
        .ids
        .iter()
        .enumerate()
        .filter(|&(n, id)| {
            let title = state.titles.get(n).map_or("", String::as_str);
            !baseline.contains(id)
                && !uploads.iter().any(|upload| upload == title)
                && !staged_name(title)
                && redo(state, n) != Some(false)
                && index(n).is_some_and(at_head)
        })
        .map(|(_, id)| id.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Image tiles `ids` at DOM positions 0.. (after `pending` pending tiles), generated (`redo`) and titled.
    fn grid(ids: &[&str], pending: usize) -> GridState {
        GridState {
            ids: ids.iter().map(|id| (*id).to_owned()).collect(),
            titles: ids.iter().map(|id| format!("title {id}")).collect(),
            index: (pending..pending + ids.len()).collect(),
            redo: vec![Some(true); ids.len()],
            top: true,
            pending,
            ..GridState::default()
        }
    }

    fn owned(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    #[test]
    fn the_report_has_no_id_or_title() {
        let mut state = grid(&["media-1", "media-2"], 1);
        state.titles[0] = "ref-1-0123abcd.png".to_owned();
        state.redo[0] = Some(false);
        state.redo.truncate(1);
        let report = report(&state);
        assert_eq!(
            report,
            json!({"top": true, "pending": 1, "tiles": [
                {"index": 1, "staged_upload": true, "redo": false},
                {"index": 2, "staged_upload": false, "redo": null}
            ]})
        );
        let text = report.to_string();
        assert!(!text.contains("media-") && !text.contains("ref-1") && !text.contains("title"));
    }

    #[test]
    fn staged_names_of_any_call_are_uploads() {
        for name in [
            "ref-1-0123abcd.png",
            "REF-12-ABCDEF01.JPG",
            "ref-2-8a899146.jpeg",
            "ref-3-00000000.webp",
        ] {
            assert!(staged_name(name), "{name}");
        }
        for name in [
            "ref-1-0123abc.png",
            "ref-1-0123abcg.png",
            "ref--0123abcd.png",
            "ref-x-0123abcd.png",
            "ref-1-0123abcd.gif",
            "ref-1-0123abcd",
            "xref-1-0123abcd.png",
            "ref-1-0123abcd.png.png",
            "Four giant eagle designs lineup",
            "",
        ] {
            assert!(!staged_name(name), "{name}");
        }
    }

    #[test]
    fn new_ids_skip_the_baseline_and_this_calls_uploads() {
        let mut state = grid(&["n1", "u1", "old"], 0);
        state.titles[1] = "my upload.png".to_owned();
        let fresh = new_ids(&state, &owned(&["old"]), &owned(&["my upload.png"]), 2);
        assert_eq!(fresh, owned(&["n1"]));
    }

    #[test]
    fn staged_titles_from_another_call_are_never_fresh() {
        let mut state = grid(&["n1", "up", "old"], 0);
        state.titles[1] = "ref-1-8a899146.png".to_owned();
        assert_eq!(
            new_ids(&state, &owned(&["old"]), &owned(&["ref-1-612077c6.png"]), 2),
            owned(&["n1"])
        );
    }

    #[test]
    fn a_fresh_id_counts_only_above_the_first_rendered_baseline_tile() {
        // The real failure: the old upload entered the window below the baseline tiles right after the send.
        let state = grid(&["new", "old1", "old2", "below"], 1);
        let baseline = owned(&["gone", "old1", "old2"]);
        assert_eq!(new_ids(&state, &baseline, &[], 1), owned(&["new"]));
        let only_below = grid(&["old1", "below"], 1);
        assert!(new_ids(&only_below, &baseline, &[], 1).is_empty());
    }

    #[test]
    fn a_hotbar_without_redo_is_an_upload() {
        let mut state = grid(&["n1", "n2", "old"], 0);
        state.redo[0] = Some(false);
        state.redo[1] = None;
        assert_eq!(
            new_ids(&state, &owned(&["old"]), &[], 2),
            owned(&["n2"]),
            "no hotbar: no verdict"
        );
    }

    #[test]
    fn missing_tile_fields_never_panic() {
        let mut state = grid(&["n1", "n2", "old"], 0);
        state.titles.clear();
        state.redo.clear();
        assert_eq!(
            new_ids(&state, &owned(&["old"]), &[], 2),
            owned(&["n1", "n2"])
        );
        state.index.truncate(1);
        assert_eq!(
            new_ids(&state, &owned(&["old"]), &[], 2),
            owned(&["n1"]),
            "no index: not at the head"
        );
    }

    #[test]
    fn with_no_baseline_tile_rendered_the_grid_must_be_at_the_top() {
        // Positions 0 (pending), 1..=3 (images): want 1 + 1 pending = the first two tiles.
        let mut state = grid(&["n1", "n2", "n3"], 1);
        assert_eq!(new_ids(&state, &owned(&["gone"]), &[], 1), owned(&["n1"]));
        assert_eq!(
            new_ids(&state, &[], &[], 2),
            owned(&["n1", "n2"]),
            "an empty project"
        );
        state.top = false;
        assert!(
            new_ids(&state, &owned(&["gone"]), &[], 1).is_empty(),
            "scrolled away"
        );
    }
}
