(() => {
    // Minimal, zero-dependency, XSS-safe client-side code highlighter (~2 KB).
    // Uses DOM text nodes only (never innerHTML) so rendered Markdown stays safe.
    const KEYWORDS = new Set([
        "fn", "let", "mut", "pub", "struct", "enum", "impl", "trait", "for", "in",
        "while", "loop", "if", "else", "match", "return", "use", "mod", "async",
        "await", "const", "static", "type", "where", "ref", "move", "self", "Self",
        "def", "class", "import", "from", "as", "try", "except", "finally", "with",
        "yield", "lambda", "pass", "break", "continue", "and", "or", "not", "None",
        "True", "False", "function", "var", "export", "default", "new", "this",
        "SELECT", "FROM", "WHERE", "INSERT", "INTO", "VALUES", "UPDATE", "SET",
        "DELETE", "CREATE", "TABLE", "INDEX", "JOIN", "INNER", "LEFT", "ON", "AND",
        "OR", "ORDER", "BY", "LIMIT", "GROUP", "true", "false", "null", "void"
    ]);

    const TOKEN_RE =
        /(\/\/[^\n]*|#[^\n]*|\/\*[\s\S]*?\*\/|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|`(?:\\.|[^`\\])*`|\b\d+(?:\.\d+)?\b|\b[A-Za-z_][A-Za-z0-9_]*\b)/g;

    const highlightBlock = (codeEl) => {
        if (codeEl.dataset.highlighted === "1") return;
        const text = codeEl.textContent || "";
        const frag = document.createDocumentFragment();
        let lastIndex = 0;

        TOKEN_RE.lastIndex = 0;
        let match;
        while ((match = TOKEN_RE.exec(text)) !== null) {
            if (match.index > lastIndex) {
                frag.appendChild(document.createTextNode(text.slice(lastIndex, match.index)));
            }
            const tok = match[0];
            let cls = "";
            if (tok.startsWith("//") || tok.startsWith("#") || tok.startsWith("/*")) {
                cls = "hl-comment";
            } else if (tok.startsWith('"') || tok.startsWith("'") || tok.startsWith("`")) {
                cls = "hl-string";
            } else if (/^\d/.test(tok)) {
                cls = "hl-number";
            } else if (KEYWORDS.has(tok)) {
                cls = "hl-keyword";
            }

            if (cls) {
                const span = document.createElement("span");
                span.className = cls;
                span.textContent = tok;
                frag.appendChild(span);
            } else {
                frag.appendChild(document.createTextNode(tok));
            }
            lastIndex = TOKEN_RE.lastIndex;
        }

        if (lastIndex < text.length) {
            frag.appendChild(document.createTextNode(text.slice(lastIndex)));
        }

        codeEl.textContent = "";
        codeEl.appendChild(frag);
        codeEl.dataset.highlighted = "1";
    };

    const run = (root) => {
        (root || document).querySelectorAll("pre code").forEach(highlightBlock);
    };

    document.addEventListener("DOMContentLoaded", () => run(document));
    document.addEventListener("htmx:afterSwap", (evt) => run(evt.target));
})();
