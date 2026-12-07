(() => {
    // Attach CSRF token automatically to every HTMX request.
    document.addEventListener("htmx:configRequest", (evt) => {
        const meta = document.querySelector('meta[name="csrf-token"]');
        if (meta && meta.content) {
            evt.detail.headers["X-CSRF-Token"] = meta.content;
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

    // Client-side theme toggle (cycles system -> light -> dark).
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
