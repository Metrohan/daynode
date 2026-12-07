(() => {
    // Attach CSRF token automatically to every HTMX request.
    document.addEventListener("htmx:configRequest", (evt) => {
        const meta = document.querySelector('meta[name="csrf-token"]');
        if (meta && meta.content) {
            evt.detail.headers["X-CSRF-Token"] = meta.content;
        }
    });

    // Clear quick-add input and hide empty state after HTMX task creation.
    document.addEventListener("htmx:afterRequest", (evt) => {
        const form = evt.detail.elt;
        if (form && form.matches('[data-quick-add="true"]') && evt.detail.successful) {
            const titleInput = form.querySelector('input[name="title"]');
            if (titleInput) {
                titleInput.value = "";
                titleInput.focus();
            }
            const empty = document.getElementById("empty-state");
            if (empty) empty.remove();
        }
        if (form && form.matches('[data-close-on-submit="true"]') && evt.detail.successful) {
            const panel = document.getElementById("detail-panel");
            if (panel) panel.innerHTML = "";
        }
    });

    // Close detail panel via close button or Escape key.
    document.addEventListener("click", (evt) => {
        if (evt.target && evt.target.closest('[data-close-detail="true"]')) {
            const panel = document.getElementById("detail-panel");
            if (panel) panel.innerHTML = "";
        }
    });

    document.addEventListener("keydown", (evt) => {
        if (evt.key === "Escape") {
            const panel = document.getElementById("detail-panel");
            if (panel && panel.innerHTML.trim() !== "") {
                panel.innerHTML = "";
            }
        }
    });

    // Bulk selection toolbar visibility.
    const updateBulkBar = () => {
        const bar = document.getElementById("bulk-bar");
        const countEl = document.getElementById("bulk-count");
        if (!bar || !countEl) return;
        const checked = document.querySelectorAll(".bulk-select:checked").length;
        bar.hidden = checked === 0;
        countEl.textContent = `${checked} selected`;
    };
    document.addEventListener("change", (evt) => {
        if (evt.target && evt.target.classList.contains("bulk-select")) {
            updateBulkBar();
        }
    });

    // Mobile sidebar drawer controls.
    const sidebar = document.getElementById("sidebar");
    const backdrop = document.getElementById("sidebar-backdrop");
    const openBtn = document.getElementById("open-sidebar");
    const closeBtn = document.getElementById("close-sidebar");

    const setSidebar = (open) => {
        if (!sidebar || !backdrop) return;
        sidebar.classList.toggle("open", open);
        backdrop.classList.toggle("open", open);
    };

    if (openBtn) openBtn.addEventListener("click", () => setSidebar(true));
    if (closeBtn) closeBtn.addEventListener("click", () => setSidebar(false));
    if (backdrop) backdrop.addEventListener("click", () => setSidebar(false));

    // Client-side theme toggle (cycles system -> dark -> light).
    const html = document.documentElement;
    const saved = localStorage.getItem("daynode-theme");
    if (saved === "light" || saved === "dark" || saved === "system") {
        html.setAttribute("data-theme", saved);
    }

    const themeBtn = document.getElementById("theme-toggle");
    if (themeBtn) {
        themeBtn.addEventListener("click", () => {
            const current = html.getAttribute("data-theme") || "system";
            const next = current === "system" ? "dark" : current === "dark" ? "light" : "system";
            html.setAttribute("data-theme", next);
            localStorage.setItem("daynode-theme", next);
        });
    }
})();

(() => {
    // Keyboard shortcuts (ignored while typing inside inputs/textareas).
    let pendingG = false;
    let gTimer = null;

    const isEditable = (el) => {
        if (!el) return false;
        const tag = el.tagName;
        return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || el.isContentEditable;
    };

    document.addEventListener("keydown", (evt) => {
        if (evt.metaKey || evt.ctrlKey || evt.altKey) return;
        if (isEditable(evt.target)) return;

        if (pendingG) {
            pendingG = false;
            if (gTimer) clearTimeout(gTimer);
            const map = {
                h: "/",
                t: "/today",
                i: "/inbox",
                u: "/upcoming",
                l: "/timeline",
                c: "/calendar",
                n: "/notes",
                p: "/projects",
            };
            if (map[evt.key]) {
                evt.preventDefault();
                window.location.href = map[evt.key];
            }
            return;
        }

        if (evt.key === "g") {
            pendingG = true;
            gTimer = setTimeout(() => { pendingG = false; }, 1000);
        } else if (evt.key === "n") {
            evt.preventDefault();
            const quick = document.getElementById("quick-task-input");
            if (quick) {
                quick.focus();
            } else {
                window.location.href = "/inbox";
            }
        } else if (evt.key === "/") {
            evt.preventDefault();
            const search = document.querySelector('.topbar-search input[name="q"]');
            if (search) {
                search.focus();
            } else {
                window.location.href = "/search";
            }
        }
    });
})();

// Register PWA service worker for static asset caching.
if ("serviceWorker" in navigator) {
    window.addEventListener("load", () => {
        navigator.serviceWorker.register("/sw.js").catch(() => {});
    });
}

// CSP-safe auto-submit for inline priority / project assignment selects.
document.addEventListener("change", (evt) => {
    const el = evt.target;
    if (el && el.matches('[data-autosubmit="true"]') && el.form) {
        el.form.submit();
    }
});
