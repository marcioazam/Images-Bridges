//! Accessibility-tree element search over CDP (`Accessibility.queryAXTree` /
//! `getFullAXTree`), the native equivalent of Playwright's `getByRole`: role + accessible
//! name → backend node → `DOM.getBoxModel` → a click point. Ignored, disabled and boxless
//! (invisible) nodes never match.

use super::cdp::CdpClient;
use serde_json::{json, Value};

/// Depth cap of the full-tree walk (chatgpt.com nests deeply, a runaway tree stays bounded).
const FULL_TREE_DEPTH: u32 = 80;

#[derive(Debug, Clone, PartialEq)]
pub struct AxMatch {
    pub backend_node_id: i64,
    pub role: String,
    pub name: String,
    /// `aria-pressed` as the tree reports it (`true`/`false`/`mixed`).
    pub pressed: Option<String>,
    pub point: (f64, f64),
}

/// A candidate node before the visibility check.
#[derive(Debug, Clone, PartialEq)]
struct Candidate {
    backend_node_id: i64,
    role: String,
    name: String,
    pressed: Option<String>,
}

fn text(value: &Value) -> String {
    value
        .get("value")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn property(node: &Value, name: &str) -> Option<String> {
    node.get("properties")?
        .as_array()?
        .iter()
        .find(|property| property["name"] == name)
        .map(|property| match &property["value"]["value"] {
            Value::String(value) => value.clone(),
            other => other.to_string(),
        })
}

/// Parses an `AXNode`; ignored, disabled or DOM-less nodes yield `None`.
fn candidate(node: &Value) -> Option<Candidate> {
    if node["ignored"] == json!(true) || property(node, "disabled").as_deref() == Some("true") {
        return None;
    }
    Some(Candidate {
        backend_node_id: node.get("backendDOMNodeId")?.as_i64()?,
        role: text(&node["role"]),
        name: text(&node["name"]),
        pressed: property(node, "pressed"),
    })
}

fn name_matches(name: &str, wanted: &[&str], contains: bool) -> bool {
    let name = name.to_lowercase();
    wanted.iter().any(|wanted| {
        let wanted = wanted.to_lowercase();
        if contains {
            name.contains(&wanted)
        } else {
            name == wanted
        }
    })
}

/// Center and area of a `DOM.getBoxModel` content quad (8 numbers: x1 y1 … x4 y4).
fn quad_center(quad: &[f64]) -> Option<((f64, f64), f64)> {
    if quad.len() != 8 {
        return None;
    }
    let points: Vec<(f64, f64)> = quad.chunks(2).map(|pair| (pair[0], pair[1])).collect();
    let center = (
        points.iter().map(|point| point.0).sum::<f64>() / 4.0,
        points.iter().map(|point| point.1).sum::<f64>() / 4.0,
    );
    let area = (0..4)
        .map(|index| {
            let (x1, y1) = points[index];
            let (x2, y2) = points[(index + 1) % 4];
            x1 * y2 - x2 * y1
        })
        .sum::<f64>()
        .abs()
        / 2.0;
    Some((center, area))
}

async fn visible_point(cdp: &CdpClient, backend_node_id: i64) -> Option<(f64, f64)> {
    // Best effort: the node may already be in view, or not scrollable.
    let _ = cdp
        .call(
            "DOM.scrollIntoViewIfNeeded",
            json!({"backendNodeId": backend_node_id}),
        )
        .await;
    let model = cdp
        .call("DOM.getBoxModel", json!({"backendNodeId": backend_node_id}))
        .await
        .ok()?;
    let quad: Vec<f64> = model["model"]["content"]
        .as_array()?
        .iter()
        .filter_map(Value::as_f64)
        .collect();
    let (center, area) = quad_center(&quad)?;
    (area > 0.0).then_some(center)
}

fn nodes_of(response: &Value) -> Vec<Value> {
    response["nodes"].as_array().cloned().unwrap_or_default()
}

/// Visible nodes with `role` whose name is one of `names` (exact, via `queryAXTree`) or
/// contains one of them (`contains`, via `getFullAXTree`), in tree order.
pub async fn find(
    cdp: &CdpClient,
    role: &str,
    names: &[&str],
    contains: bool,
) -> Result<Vec<AxMatch>, String> {
    cdp.call("Accessibility.enable", json!({})).await?;
    let mut candidates: Vec<Candidate> = Vec::new();
    if contains {
        let tree = cdp
            .call(
                "Accessibility.getFullAXTree",
                json!({"depth": FULL_TREE_DEPTH}),
            )
            .await?;
        candidates.extend(
            nodes_of(&tree)
                .iter()
                .filter_map(candidate)
                .filter(|node| node.role == role && name_matches(&node.name, names, true)),
        );
    } else {
        let document = cdp.call("DOM.getDocument", json!({"depth": 0})).await?;
        let root = document["root"]["backendNodeId"]
            .as_i64()
            .ok_or("DOM.getDocument returned no root node")?;
        for name in names {
            let found = cdp
                .call(
                    "Accessibility.queryAXTree",
                    json!({"backendNodeId": root, "role": role, "accessibleName": name}),
                )
                .await?;
            for node in nodes_of(&found).iter().filter_map(candidate) {
                let known = candidates
                    .iter()
                    .any(|seen| seen.backend_node_id == node.backend_node_id);
                if !known && node.role == role {
                    candidates.push(node);
                }
            }
        }
    }
    let mut matches = Vec::new();
    for node in candidates {
        if let Some(point) = visible_point(cdp, node.backend_node_id).await {
            matches.push(AxMatch {
                backend_node_id: node.backend_node_id,
                role: node.role,
                name: node.name,
                pressed: node.pressed,
                point,
            });
        }
    }
    Ok(matches)
}

/// Value of an attribute of a DOM node (`DOM.describeNode` lists them as a flat name/value array).
pub async fn attribute(
    cdp: &CdpClient,
    backend_node_id: i64,
    name: &str,
) -> Result<Option<String>, String> {
    let described = cdp
        .call(
            "DOM.describeNode",
            json!({"backendNodeId": backend_node_id}),
        )
        .await?;
    let attributes = described["node"]["attributes"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    Ok(attributes
        .chunks(2)
        .find(|pair| pair[0] == name)
        .and_then(|pair| pair.get(1)?.as_str().map(str::to_owned)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(role: &str, name: &str) -> Value {
        json!({"nodeId": "1", "ignored": false, "role": {"type": "role", "value": role},
               "name": {"type": "computedString", "value": name}, "backendDOMNodeId": 7,
               "properties": [{"name": "pressed", "value": {"type": "tristate", "value": "false"}}]})
    }

    #[test]
    fn candidate_reads_role_name_and_pressed() {
        let parsed = candidate(&node("button", "Chat")).unwrap();
        assert_eq!(
            parsed,
            Candidate {
                backend_node_id: 7,
                role: "button".into(),
                name: "Chat".into(),
                pressed: Some("false".into())
            }
        );
    }

    #[test]
    fn ignored_disabled_and_domless_nodes_are_skipped() {
        let mut ignored = node("button", "Send");
        ignored["ignored"] = json!(true);
        assert!(candidate(&ignored).is_none());
        let mut disabled = node("button", "Send");
        disabled["properties"] =
            json!([{"name": "disabled", "value": {"type": "boolean", "value": true}}]);
        assert!(candidate(&disabled).is_none());
        let mut domless = node("button", "Send");
        domless.as_object_mut().unwrap().remove("backendDOMNodeId");
        assert!(candidate(&domless).is_none());
    }

    #[test]
    fn name_match_is_exact_or_contains_case_insensitive() {
        assert!(name_matches("send", &["Send", "Enviar"], false));
        assert!(!name_matches("Send feedback", &["Send"], false));
        assert!(name_matches(
            "Esforço de RACIOCÍNIO: Alta",
            &["raciocínio"],
            true
        ));
        assert!(!name_matches("Chat", &["raciocínio"], true));
    }

    #[test]
    fn quad_center_and_area() {
        let ((x, y), area) =
            quad_center(&[10.0, 20.0, 50.0, 20.0, 50.0, 40.0, 10.0, 40.0]).unwrap();
        assert_eq!((x, y, area), (30.0, 30.0, 800.0));
        let (_, flat) = quad_center(&[1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0]).unwrap();
        assert_eq!(flat, 0.0);
        assert!(quad_center(&[1.0, 2.0]).is_none());
    }
}
