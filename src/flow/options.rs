//! Options of `generate_image_nanobanana`, validated before the profile lock and Chrome. The
//! values mirror the Flow settings popover mapped on 2026-12-11 (docs/flow-element-map.md).

use crate::chatgpt::{validate_options, RawOptions};
use std::path::PathBuf;

/// Every model offers the same 14 ratios (live map, 2026-12-11).
pub const ASPECT_RATIOS: [&str; 14] = [
    "1:1", "16:9", "9:16", "4:3", "3:4", "3:2", "2:3", "5:4", "4:5", "21:9", "4:1", "1:4", "8:1",
    "1:8",
];
pub const MAX_COUNT: u64 = 4;
pub const RESOLUTIONS: [&str; 2] = ["1k", "2k"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Model {
    Nb3,
    Nb21,
    Nb2Lite,
    Pro,
}

impl Model {
    pub const ALL: [Self; 4] = [Self::Nb3, Self::Nb21, Self::Nb2Lite, Self::Pro];

    /// Name in Flow's model picker (after the 🍌).
    pub fn label(self) -> &'static str {
        match self {
            Self::Nb3 => "Nano Banana 3",
            Self::Nb21 => "Nano Banana 2.1",
            Self::Nb2Lite => "Nano Banana 2 Lite",
            Self::Pro => "Nano Banana Pro",
        }
    }

    /// Value of the `model` argument.
    pub fn id(self) -> &'static str {
        match self {
            Self::Nb3 => "nano-banana-3",
            Self::Nb21 => "nano-banana-2.1",
            Self::Nb2Lite => "nano-banana-2-lite",
            Self::Pro => "nano-banana-pro",
        }
    }

    /// Only Nano Banana 3 shows "Resolução da imagem" (1k/2k).
    pub fn has_resolution(self) -> bool {
        self == Self::Nb3
    }

    /// Nano Banana 3 and 2.1 show "Nível de raciocínio".
    pub fn has_reasoning(self) -> bool {
        matches!(self, Self::Nb3 | Self::Nb21)
    }

    /// Accepts the id, the label or a short form (`3`, `nb3`, `2.1`, `2 lite`, `pro`).
    fn parse(text: &str) -> Option<Self> {
        let key: String = text
            .to_lowercase()
            .chars()
            .filter(|c| !c.is_whitespace() && !matches!(c, '-' | '_' | '🍌'))
            .collect();
        let short = key
            .strip_prefix("nanobanana")
            .or_else(|| key.strip_prefix("nb"))
            .unwrap_or(&key);
        match short {
            "3" => Some(Self::Nb3),
            "2.1" => Some(Self::Nb21),
            "2lite" => Some(Self::Nb2Lite),
            "pro" => Some(Self::Pro),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reasoning {
    Low,
    Medium,
    High,
}

impl Reasoning {
    pub fn id(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }

    /// Radio labels in pt-BR and English.
    pub fn labels(self) -> &'static [&'static str] {
        match self {
            Self::Low => &["Baixo", "Low"],
            Self::Medium => &["Médio", "Medium"],
            Self::High => &["Alto", "High"],
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text.trim().to_lowercase().as_str() {
            "low" | "baixo" => Some(Self::Low),
            "medium" | "médio" | "medio" => Some(Self::Medium),
            "high" | "alto" => Some(Self::High),
            _ => None,
        }
    }
}

/// Which file the tile's "Fazer o download" menu gives: the original or an upscale.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Download {
    Original,
    Upscale2k,
    Upscale4k,
}

impl Download {
    pub fn id(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Upscale2k => "2k",
            Self::Upscale4k => "4k",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text.trim().to_lowercase().as_str() {
            "original" => Some(Self::Original),
            "2k" => Some(Self::Upscale2k),
            "4k" => Some(Self::Upscale4k),
            _ => None,
        }
    }
}

/// The optional arguments exactly as the client sent them.
#[derive(Debug, Default, Clone)]
pub struct RawFlowOptions {
    pub model: Option<String>,
    pub aspect_ratio: Option<String>,
    pub resolution: Option<String>,
    pub reasoning: Option<String>,
    pub count: Option<u64>,
    pub download: Option<String>,
    pub reference_images: Option<Vec<String>>,
    pub output_dir: Option<String>,
    pub filename: Option<String>,
}

/// Validated options; `resolution`/`reasoning` are `None` when the model lacks the control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowOptions {
    pub model: Model,
    pub aspect_ratio: &'static str,
    pub resolution: Option<&'static str>,
    pub reasoning: Option<Reasoning>,
    pub count: u8,
    pub download: Download,
    pub references: Vec<PathBuf>,
    pub output_dir: Option<PathBuf>,
    pub filename: Option<String>,
}

/// How far a delivered image's width/height may be from the requested ratio (relative).
const RATIO_TOLERANCE: f64 = 0.03;

impl FlowOptions {
    /// pt-BR warnings when what Flow delivered differs from the request: fewer or more images than `count`, or an
    /// image (`dims`, in order; `None` = not measured, skipped) off `aspect_ratio` by more than 3%. Never discards.
    pub fn delivery_warnings(&self, dims: &[Option<(u32, u32)>]) -> Vec<String> {
        let mut warnings = Vec::new();
        if dims.len() != usize::from(self.count) {
            warnings.push(format!(
                "o Flow entregou {} de {} imagens pedidas",
                dims.len(),
                self.count
            ));
        }
        let Some((w, h)) = self.aspect_ratio.split_once(':') else {
            return warnings;
        };
        let (Ok(w), Ok(h)) = (w.parse::<f64>(), h.parse::<f64>()) else {
            return warnings;
        };
        for (n, (width, height)) in dims
            .iter()
            .enumerate()
            .filter_map(|(n, d)| Some((n, (*d)?)))
        {
            let off = (f64::from(width) / f64::from(height)) / (w / h) - 1.0;
            if height == 0 || off.abs() > RATIO_TOLERANCE {
                warnings.push(format!(
                    "a imagem {} tem {width}×{height}, fora da proporção pedida {} (±3%)",
                    n + 1,
                    self.aspect_ratio
                ));
            }
        }
        warnings
    }
}

fn one_of<T: Copy>(
    field: &str,
    value: Option<&str>,
    parse: impl Fn(&str) -> Option<T>,
    valid: &str,
) -> Result<Option<T>, String> {
    value
        .map(|text| parse(text).ok_or_else(|| format!("{field}: use um de {valid} ({text:?})")))
        .transpose()
}

/// Explicit options the chosen model does not have fail here, before any prompt is sent.
pub fn validate(raw: &RawFlowOptions, roots: &[PathBuf]) -> Result<FlowOptions, String> {
    let models = Model::ALL.map(Model::id).join(", ");
    let model = one_of("model", raw.model.as_deref(), Model::parse, &models)?.unwrap_or(Model::Nb3);
    let aspect_ratio = match raw.aspect_ratio.as_deref().map(str::trim) {
        None => "1:1",
        Some(ratio) => ASPECT_RATIOS
            .into_iter()
            .find(|known| *known == ratio)
            .ok_or_else(|| format!("aspect_ratio: use um de {}", ASPECT_RATIOS.join(", ")))?,
    };
    let resolution = one_of(
        "resolution",
        raw.resolution.as_deref(),
        |text| {
            let text = text.trim().to_lowercase();
            RESOLUTIONS.into_iter().find(|known| *known == text)
        },
        "1k, 2k",
    )?;
    if resolution.is_some() && !model.has_resolution() {
        return Err(format!(
            "resolution: o {} não tem 1k/2k (só o Nano Banana 3)",
            model.label()
        ));
    }
    let reasoning = one_of(
        "reasoning",
        raw.reasoning.as_deref(),
        Reasoning::parse,
        "low, medium, high",
    )?;
    if reasoning.is_some() && !model.has_reasoning() {
        return Err(format!(
            "reasoning: o {} não tem nível de raciocínio (só o Nano Banana 3 e o 2.1)",
            model.label()
        ));
    }
    let count = raw.count.unwrap_or(1);
    if !(1..=MAX_COUNT).contains(&count) {
        return Err(format!("count: de 1 a {MAX_COUNT} imagens"));
    }
    let download = one_of(
        "download",
        raw.download.as_deref(),
        Download::parse,
        "original, 2k, 4k",
    )?
    .unwrap_or(Download::Original);
    let files = validate_options(
        &RawOptions {
            reference_images: raw.reference_images.clone(),
            output_dir: raw.output_dir.clone(),
            filename: raw.filename.clone(),
            ..RawOptions::default()
        },
        roots,
    )?;
    Ok(FlowOptions {
        model,
        aspect_ratio,
        resolution: resolution.or(model.has_resolution().then_some("2k")),
        reasoning: reasoning.or(model.has_reasoning().then_some(Reasoning::High)),
        count: count as u8,
        download,
        references: files.references,
        output_dir: files.output_dir,
        filename: files.filename,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw() -> RawFlowOptions {
        RawFlowOptions::default()
    }

    #[test]
    fn defaults_follow_the_model() {
        let options = validate(&raw(), &[]).unwrap();
        assert_eq!(options.model, Model::Nb3);
        assert_eq!(options.aspect_ratio, "1:1");
        assert_eq!(options.resolution, Some("2k"));
        assert_eq!(options.reasoning, Some(Reasoning::High));
        assert_eq!((options.count, options.download), (1, Download::Original));
        assert!(options.references.is_empty() && options.output_dir.is_none());
        let lite = validate(
            &RawFlowOptions {
                model: Some("2 Lite".into()),
                ..raw()
            },
            &[],
        )
        .unwrap();
        assert_eq!((lite.resolution, lite.reasoning), (None, None));
        let nb21 = validate(
            &RawFlowOptions {
                model: Some("nano-banana-2.1".into()),
                reasoning: Some("Médio".into()),
                ..raw()
            },
            &[],
        )
        .unwrap();
        assert_eq!(
            (nb21.resolution, nb21.reasoning),
            (None, Some(Reasoning::Medium))
        );
    }

    #[test]
    fn deliveries_off_the_count_or_the_ratio_warn() {
        let options = validate(
            &RawFlowOptions {
                aspect_ratio: Some("3:4".into()),
                count: Some(2),
                ..raw()
            },
            &[],
        )
        .unwrap();
        assert!(options
            .delivery_warnings(&[Some((1024, 1365)), Some((768, 1024))])
            .is_empty());
        // 3% either side: 0.75 × 1.03 ≈ 0.7725 is in, 0.80 is out; an unmeasured image is skipped.
        assert!(options
            .delivery_warnings(&[Some((772, 1000)), None])
            .is_empty());
        assert_eq!(
            options.delivery_warnings(&[Some((1493, 640))]),
            [
                "o Flow entregou 1 de 2 imagens pedidas",
                "a imagem 1 tem 1493×640, fora da proporção pedida 3:4 (±3%)"
            ]
        );
        assert_eq!(
            options.delivery_warnings(&[Some((800, 1000)), Some((10, 0)), Some((3, 4))]),
            [
                "o Flow entregou 3 de 2 imagens pedidas",
                "a imagem 1 tem 800×1000, fora da proporção pedida 3:4 (±3%)",
                "a imagem 2 tem 10×0, fora da proporção pedida 3:4 (±3%)"
            ]
        );
    }

    #[test]
    fn models_parse_from_ids_labels_and_short_forms() {
        for (text, model) in [
            ("nano-banana-3", Model::Nb3),
            ("🍌 Nano Banana 3", Model::Nb3),
            ("nb3", Model::Nb3),
            ("3", Model::Nb3),
            ("Nano Banana 2.1", Model::Nb21),
            ("nano_banana_2_lite", Model::Nb2Lite),
            ("PRO", Model::Pro),
        ] {
            assert_eq!(Model::parse(text), Some(model), "{text}");
        }
        for bad in ["", "2", "21", "4", "imagen", "nano banana"] {
            assert_eq!(Model::parse(bad), None, "{bad}");
        }
        for model in Model::ALL {
            assert_eq!(Model::parse(model.id()), Some(model));
            assert_eq!(Model::parse(model.label()), Some(model));
        }
    }

    #[test]
    fn options_the_model_lacks_are_rejected() {
        let error = validate(
            &RawFlowOptions {
                model: Some("pro".into()),
                resolution: Some("1k".into()),
                ..raw()
            },
            &[],
        )
        .unwrap_err();
        assert!(error.starts_with("resolution:"), "{error}");
        let error = validate(
            &RawFlowOptions {
                model: Some("2-lite".into()),
                reasoning: Some("low".into()),
                ..raw()
            },
            &[],
        )
        .unwrap_err();
        assert!(error.starts_with("reasoning:"), "{error}");
    }

    #[test]
    fn values_out_of_range_are_rejected() {
        let cases = [
            RawFlowOptions {
                model: Some("imagen 4".into()),
                ..raw()
            },
            RawFlowOptions {
                aspect_ratio: Some("7:5".into()),
                ..raw()
            },
            RawFlowOptions {
                resolution: Some("4k".into()),
                ..raw()
            },
            RawFlowOptions {
                reasoning: Some("max".into()),
                ..raw()
            },
            RawFlowOptions {
                count: Some(0),
                ..raw()
            },
            RawFlowOptions {
                count: Some(5),
                ..raw()
            },
            RawFlowOptions {
                download: Some("8k".into()),
                ..raw()
            },
            RawFlowOptions {
                reference_images: Some(vec!["relative.png".into()]),
                ..raw()
            },
            RawFlowOptions {
                filename: Some("../x".into()),
                ..raw()
            },
        ];
        for case in cases {
            assert!(validate(&case, &[]).is_err(), "{case:?}");
        }
    }

    #[test]
    fn every_listed_value_is_accepted() {
        for ratio in ASPECT_RATIOS {
            let options = validate(
                &RawFlowOptions {
                    aspect_ratio: Some(format!(" {ratio} ")),
                    ..raw()
                },
                &[],
            )
            .unwrap();
            assert_eq!(options.aspect_ratio, ratio);
        }
        for (text, download) in [
            ("original", Download::Original),
            ("2K", Download::Upscale2k),
            ("4k", Download::Upscale4k),
        ] {
            let options = validate(
                &RawFlowOptions {
                    download: Some(text.into()),
                    resolution: Some("1K".into()),
                    count: Some(4),
                    ..raw()
                },
                &[],
            )
            .unwrap();
            assert_eq!(
                (options.download, options.resolution, options.count),
                (download, Some("1k"), 4)
            );
            assert_eq!(Download::parse(download.id()), Some(download));
        }
        for effort in [Reasoning::Low, Reasoning::Medium, Reasoning::High] {
            assert_eq!(Reasoning::parse(effort.id()), Some(effort));
            assert_eq!(Reasoning::parse(effort.labels()[0]), Some(effort));
        }
    }
}
