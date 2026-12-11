//! MCP prompt templates: ready-made requests that lead the client model to one well-built
//! tool call. Guidance follows Google's published Gemini image prompting advice (sources in
//! docs/2026-12-11-nanobanana-flow.md).

use super::Bridge;
use rmcp::{
    handler::server::wrapper::Parameters,
    model::{PromptMessage, Role},
    prompt, prompt_router, schemars,
};
use serde::Deserialize;

/// The scene structure every NanoBanana prompt is written in.
const NANOBANANA_GUIDE: &str = "Escreva o prompt em inglês, como uma descrição narrativa da cena em frases completas (não uma lista de palavras-chave), nesta ordem: sujeito (quem/o quê, com detalhes concretos) → ação → cenário e época → composição e enquadramento (plano, ângulo, lente) → estilo visual (fotografia, ilustração, 3D, aquarela…) → luz e cor → humor. Diga o que deve aparecer em termos positivos (\"an empty street\" em vez de \"no cars\"). Texto dentro da imagem vai entre aspas, com o estilo da fonte e onde ele fica. Para cenas complexas, descreva em passos.";

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct NanoBananaImagePrompt {
    #[schemars(description = "O que a imagem deve mostrar (qualquer idioma)")]
    pub idea: String,
    #[schemars(
        description = "Estilo visual desejado (ex.: fotografia de produto, aquarela, 3D isométrico)"
    )]
    pub style: Option<String>,
    #[schemars(
        description = "Proporção: 1:1, 16:9, 9:16, 4:3, 3:4, 3:2, 2:3, 5:4, 4:5, 21:9, 4:1, 1:4, 8:1 ou 1:8"
    )]
    pub aspect_ratio: Option<String>,
    #[schemars(description = "Texto literal que deve aparecer escrito na imagem")]
    pub text: Option<String>,
    #[schemars(
        description = "Imagens de referência separadas por vírgula (caminhos absolutos em $HOME ou /tmp)"
    )]
    pub references: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct NanoBananaEditPrompt {
    #[schemars(description = "Caminho absoluto da imagem a editar (em $HOME ou /tmp)")]
    pub image_path: String,
    #[schemars(description = "A mudança pedida (ex.: trocar o fundo por uma praia ao pôr do sol)")]
    pub change: String,
    #[schemars(
        description = "O que deve continuar idêntico (padrão: tudo que a mudança não toca)"
    )]
    pub keep: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ChatGptImagePrompt {
    #[schemars(description = "O que a imagem deve mostrar (qualquer idioma)")]
    pub idea: String,
    #[schemars(description = "Proporção: 1:1, 2:3, 3:2, 3:4, 4:3, 9:16, 16:9 ou 21:9")]
    pub aspect_ratio: Option<String>,
    #[schemars(description = "\"true\" para fundo transparente (PNG com alfa)")]
    pub transparent: Option<String>,
}

fn optional(label: &str, value: Option<&str>) -> String {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map_or_else(String::new, |value| format!("\n- {label}: {value}"))
}

fn user(text: String) -> Vec<PromptMessage> {
    vec![PromptMessage::new_text(Role::User, text)]
}

fn nanobanana_image_text(args: &NanoBananaImagePrompt) -> String {
    let references = args.references.as_deref().map(|list| {
        list.split(',')
            .map(str::trim)
            .filter(|path| !path.is_empty())
            .map(|path| format!("{path:?}"))
            .collect::<Vec<_>>()
            .join(", ")
    });
    format!(
        "Gere uma imagem com o NanoBanana.\n\nPedido:\n- ideia: {idea}{style}{ratio}{text}{refs}\n\n{NANOBANANA_GUIDE}\n\nDepois chame a tool generate_image_nanobanana UMA vez com esse prompt{ratio_arg}{refs_arg}. Deixe model, resolution e reasoning no padrão (nano-banana-3, 2k, high) salvo pedido explícito. Ao final, mostre o prompt usado e os paths das imagens.",
        idea = args.idea.trim(),
        style = optional("estilo", args.style.as_deref()),
        ratio = optional("proporção", args.aspect_ratio.as_deref()),
        text = optional("texto literal na imagem", args.text.as_deref()),
        refs = optional("referências", references.as_deref()),
        ratio_arg = args
            .aspect_ratio
            .as_deref()
            .map(|ratio| format!(", aspect_ratio {:?}", ratio.trim()))
            .unwrap_or_default(),
        refs_arg = references
            .filter(|list| !list.is_empty())
            .map(|list| format!(", reference_images [{list}] (no prompt, chame-as de \"image 1\", \"image 2\"… na ordem enviada e diga o papel de cada uma: personagem, produto, cenário, estilo)"))
            .unwrap_or_default(),
    )
}

fn nanobanana_edit_text(args: &NanoBananaEditPrompt) -> String {
    let keep = args
        .keep
        .as_deref()
        .map(str::trim)
        .filter(|keep| !keep.is_empty())
        .unwrap_or("todo o resto (pessoas, rostos, objetos, enquadramento, luz e estilo)");
    format!(
        "Edite uma imagem com o NanoBanana.\n\n- imagem: {path:?}\n- mudança: {change}\n- manter igual: {keep}\n\nEscreva em inglês um prompt de edição no formato: \"Using the provided image, <mudança precisa, com onde e como>. Keep <o que fica> exactly the same, preserving the original lighting, perspective and style.\" Descreva só a mudança e o que preservar; não redescreva a cena inteira. Depois chame generate_image_nanobanana UMA vez com reference_images [{path:?}] e o mesmo aspect_ratio da imagem original quando ele for um dos 14 aceitos. Mostre o prompt usado e os paths.",
        path = args.image_path.trim(),
        change = args.change.trim(),
    )
}

fn chatgpt_image_text(args: &ChatGptImagePrompt) -> String {
    let transparent = args
        .transparent
        .as_deref()
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("true"));
    format!(
        "Gere uma imagem com o GPT (ChatGPT web).\n\n- ideia: {idea}{ratio}\n\nEscreva um prompt claro e específico (sujeito, cenário, estilo, luz, composição; texto literal entre aspas) e chame a tool generate_image UMA vez{ratio_arg}{transparent_arg}. Mostre o prompt usado e os paths das imagens.",
        idea = args.idea.trim(),
        ratio = optional("proporção", args.aspect_ratio.as_deref()),
        ratio_arg = args
            .aspect_ratio
            .as_deref()
            .map(|ratio| format!(" com aspect_ratio {:?}", ratio.trim()))
            .unwrap_or_default(),
        transparent_arg = if transparent { " e transparent_background true" } else { "" },
    )
}

#[prompt_router(vis = "pub(super)")]
impl Bridge {
    #[prompt(
        name = "nanobanana_image",
        description = "Cria uma imagem nova com o NanoBanana (Google Flow): monta um prompt narrativo no padrão recomendado pelo Google e chama generate_image_nanobanana uma vez."
    )]
    async fn nanobanana_image(
        &self,
        Parameters(args): Parameters<NanoBananaImagePrompt>,
    ) -> Vec<PromptMessage> {
        user(nanobanana_image_text(&args))
    }

    #[prompt(
        name = "nanobanana_edit",
        description = "Edita uma imagem existente com o NanoBanana: descreve só a mudança, preserva o resto e envia a imagem como referência."
    )]
    async fn nanobanana_edit(
        &self,
        Parameters(args): Parameters<NanoBananaEditPrompt>,
    ) -> Vec<PromptMessage> {
        user(nanobanana_edit_text(&args))
    }

    #[prompt(
        name = "chatgpt_image",
        description = "Cria uma imagem com o GPT (ChatGPT web, Create image) e chama generate_image uma vez."
    )]
    async fn chatgpt_image(
        &self,
        Parameters(args): Parameters<ChatGptImagePrompt>,
    ) -> Vec<PromptMessage> {
        user(chatgpt_image_text(&args))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_image_prompt_carries_the_request_and_the_guide() {
        let text = nanobanana_image_text(&NanoBananaImagePrompt {
            idea: " um gato astronauta ".into(),
            style: Some("aquarela".into()),
            aspect_ratio: Some("16:9".into()),
            text: Some("HELLO".into()),
            references: Some("/tmp/a.png, ,/tmp/b.png".into()),
        });
        assert!(text.contains("- ideia: um gato astronauta\n"), "{text}");
        assert!(text.contains("- estilo: aquarela"));
        assert!(text.contains("- texto literal na imagem: HELLO"));
        assert!(text.contains(r#"aspect_ratio "16:9""#));
        assert!(
            text.contains(r#"reference_images ["/tmp/a.png", "/tmp/b.png"]"#),
            "{text}"
        );
        assert!(text.contains(r#""image 1", "image 2""#), "{text}");
        assert!(text.contains(NANOBANANA_GUIDE));
        let bare = nanobanana_image_text(&NanoBananaImagePrompt {
            idea: "x".into(),
            style: None,
            aspect_ratio: None,
            text: Some("  ".into()),
            references: None,
        });
        assert!(!bare.contains("aspect_ratio \"") && !bare.contains("reference_images ["));
        assert!(!bare.contains("texto literal na imagem"));
    }

    #[test]
    fn the_edit_prompt_names_the_image_and_what_stays() {
        let text = nanobanana_edit_text(&NanoBananaEditPrompt {
            image_path: "/tmp/foto.png".into(),
            change: "fundo de praia".into(),
            keep: None,
        });
        assert!(
            text.contains(r#"reference_images ["/tmp/foto.png"]"#),
            "{text}"
        );
        assert!(text.contains("- manter igual: todo o resto"));
        let kept = nanobanana_edit_text(&NanoBananaEditPrompt {
            image_path: "/tmp/foto.png".into(),
            change: "x".into(),
            keep: Some("o rosto".into()),
        });
        assert!(kept.contains("- manter igual: o rosto"));
    }

    #[test]
    fn the_chatgpt_prompt_maps_its_options() {
        let text = chatgpt_image_text(&ChatGptImagePrompt {
            idea: "logo".into(),
            aspect_ratio: Some("1:1".into()),
            transparent: Some("TRUE".into()),
        });
        assert!(
            text.contains(r#"aspect_ratio "1:1""#) && text.contains("transparent_background true")
        );
        let plain = chatgpt_image_text(&ChatGptImagePrompt {
            idea: "logo".into(),
            aspect_ratio: None,
            transparent: Some("no".into()),
        });
        assert!(!plain.contains("transparent_background") && !plain.contains("aspect_ratio"));
        assert_eq!(user(plain).len(), 1);
    }
}
