//! The page a browser gets at the assistant's address: how to plug this
//! arcade into each AI app, with the address already filled in.

/// One app: its name, where the snippet goes (English, French), and the
/// snippet, with `{URL}` standing for the arcade's address.
struct App {
    name: &'static str,
    english: &'static str,
    french: &'static str,
    snippet: &'static str,
}

const APPS: &[App] = &[
    App {
        name: "Claude Code",
        english: "In a terminal:",
        french: "Dans un terminal :",
        snippet: "claude mcp add -s user -t http arcade {URL}",
    },
    App {
        name: "Codex (OpenAI)",
        english: "Add to ~/.codex/config.toml:",
        french: "Ajoute dans ~/.codex/config.toml :",
        snippet: "[mcp_servers.arcade]\nurl = \"{URL}\"",
    },
    App {
        name: "Gemini CLI (Google)",
        english: "In ~/.gemini/settings.json (keep what is already there, add \"arcade\" inside \"mcpServers\"):",
        french: "Dans ~/.gemini/settings.json (garde ce qui y est déjà, ajoute « arcade » dans « mcpServers ») :",
        snippet: "{\n  \"mcpServers\": {\n    \"arcade\": { \"httpUrl\": \"{URL}\" }\n  }\n}",
    },
    App {
        name: "VS Code + GitHub Copilot",
        english: "In a terminal:",
        french: "Dans un terminal :",
        snippet: "code --add-mcp '{\"name\":\"arcade\",\"type\":\"http\",\"url\":\"{URL}\"}'",
    },
    App {
        name: "Cursor",
        english: "In ~/.cursor/mcp.json (add \"arcade\" inside \"mcpServers\" if the file exists):",
        french: "Dans ~/.cursor/mcp.json (ajoute « arcade » dans « mcpServers » si le fichier existe) :",
        snippet: "{\n  \"mcpServers\": {\n    \"arcade\": { \"url\": \"{URL}\" }\n  }\n}",
    },
    App {
        name: "Claude Desktop",
        english: "Settings > Developer > Edit Config, then (needs Node.js):",
        french: "Réglages > Développeur > Modifier la config, puis (il faut Node.js) :",
        snippet: "{\n  \"mcpServers\": {\n    \"arcade\": {\n      \"command\": \"npx\",\n      \"args\": [\"-y\", \"mcp-remote\", \"{URL}\", \"--allow-http\"]\n    }\n  }\n}",
    },
    App {
        name: "LM Studio",
        english: "Program > Install > Edit mcp.json:",
        french: "Program > Install > Edit mcp.json :",
        snippet: "{\n  \"mcpServers\": {\n    \"arcade\": { \"url\": \"{URL}\" }\n  }\n}",
    },
    App {
        name: "Windsurf",
        english: "In ~/.codeium/windsurf/mcp_config.json:",
        french: "Dans ~/.codeium/windsurf/mcp_config.json :",
        snippet: "{\n  \"mcpServers\": {\n    \"arcade\": { \"serverUrl\": \"{URL}\" }\n  }\n}",
    },
    App {
        name: "opencode",
        english: "In ~/.config/opencode/opencode.json:",
        french: "Dans ~/.config/opencode/opencode.json :",
        snippet: "{\n  \"mcp\": {\n    \"arcade\": { \"type\": \"remote\", \"url\": \"{URL}\" }\n  }\n}",
    },
    App {
        name: "Any other app",
        english: "Anything that takes an MCP server address (Streamable HTTP):",
        french: "Toute appli qui accepte l'adresse d'un serveur MCP (Streamable HTTP) :",
        snippet: "{URL}",
    },
];

pub fn page(url: &str, french: bool) -> String {
    let pick = |english: &'static str, french_text: &'static str| if french { french_text } else { english };
    let mut cards = String::new();
    for (index, app) in APPS.iter().enumerate() {
        let snippet = escape(&app.snippet.replace("{URL}", url));
        cards.push_str(&format!(
            "<section><h2>{name}</h2><p>{place}</p><pre id=\"s{index}\">{snippet}</pre>\
             <button onclick=\"copy('s{index}', this)\">{copy}</button></section>\n",
            name = escape(app.name),
            place = escape(pick(app.english, app.french)),
            copy = pick("Copy", "Copier"),
        ));
    }
    format!(
        r#"<!doctype html>
<html lang="{lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title>
<style>
  body {{ margin: 0; background: #16102e; color: #fff8f0; font: 16px/1.5 system-ui, sans-serif; }}
  main {{ max-width: 760px; margin: 0 auto; padding: 32px 20px 64px; }}
  h1 {{ color: #ffde5c; font-size: 28px; margin: 0 0 4px; }}
  .lead {{ color: #c4b2ff; margin: 0 0 24px; }}
  .address {{ background: #2c215e; border: 3px solid #ffde5c; border-radius: 6px; padding: 12px 16px; margin-bottom: 8px;
             font: 600 18px ui-monospace, monospace; color: #ffde5c; word-break: break-all; }}
  .note {{ color: #9688cc; font-size: 14px; margin: 0 0 28px; }}
  section {{ background: #2c215e; border-left: 6px solid #ff66aa; border-radius: 6px; padding: 14px 16px; margin: 0 0 16px; }}
  h2 {{ margin: 0; font-size: 18px; color: #ff9ece; }}
  section p {{ margin: 4px 0 8px; color: #c4b2ff; font-size: 14px; }}
  pre {{ background: #0a061a; color: #7cf0ac; padding: 10px 12px; border-radius: 4px; overflow-x: auto; margin: 0 0 8px;
        font: 14px/1.4 ui-monospace, monospace; white-space: pre-wrap; word-break: break-all; }}
  button {{ background: #ff66aa; color: #16102e; border: 0; border-radius: 4px; padding: 6px 14px; font-weight: 700; cursor: pointer; }}
  .cloud {{ border-left-color: #9688cc; }}
</style>
</head>
<body>
<main>
<h1>🍕 {title}</h1>
<p class="lead">{lead}</p>
<div class="address">{url}</div>
<p class="note">{note}</p>
{cards}<section class="cloud"><h2>ChatGPT, claude.ai, Le Chat…</h2><p>{cloud}</p></section>
<p class="note">{after}</p>
</main>
<script>
function copy(id, button) {{
  var text = document.getElementById(id).innerText;
  var done = function () {{ button.textContent = "{copied}"; setTimeout(function () {{ button.textContent = "{copy}"; }}, 1500); }};
  if (navigator.clipboard && window.isSecureContext) {{ navigator.clipboard.writeText(text).then(done); return; }}
  var area = document.createElement("textarea");
  area.value = text; document.body.appendChild(area); area.select();
  document.execCommand("copy"); area.remove(); done();
}}
</script>
</body>
</html>
"#,
        lang = if french { "fr" } else { "en" },
        title = pick("Connect your AI to the arcade", "Branche ton IA sur la borne"),
        lead = pick(
            "Your AI can then list your games, change settings, check controls, read problems… Every change can be undone.",
            "Ton IA pourra alors lister tes jeux, changer les réglages, vérifier les commandes, lire les problèmes… Chaque changement peut être annulé.",
        ),
        url = escape(url),
        note = pick(
            "Works from this computer or any other one at home. The code at the end is the key: keep it secret. A new code in Options > AI ASSISTANT locks out the old address.",
            "Marche depuis cet ordi ou n'importe quel autre à la maison. Le code à la fin est la clé : garde-le secret. Un nouveau code (Options > ASSISTANT IA) bloque l'ancienne adresse.",
        ),
        cloud = pick(
            "These connect from their own servers on the internet, and cannot see your home network: not possible yet.",
            "Ceux-là se connectent depuis leurs serveurs sur internet et ne voient pas ton réseau maison : pas encore possible.",
        ),
        after = pick(
            "Then ask your AI, for example: “What games are on my arcade?”",
            "Ensuite demande à ton IA, par exemple : « Quels jeux sont sur ma borne ? »",
        ),
        copy = pick("Copy", "Copier"),
        copied = pick("Copied!", "Copié !"),
    )
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

#[cfg(test)]
mod preview {
    /// INSERT_PIZZA_GUIDE=page.html cargo test guide -- --ignored
    #[test]
    #[ignore]
    fn write_the_page() {
        let path = crate::env_var("GUIDE").expect("INSERT_PIZZA_GUIDE");
        let french = crate::env_var("GUIDE_LANG").is_some_and(|lang| lang == "fr");
        std::fs::write(path, super::page("http://192.168.1.20:8477/K7RM2QXP", french)).unwrap();
    }
}
