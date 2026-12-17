(() => {
    // Attach CSRF token automatically to every HTMX request.
    document.addEventListener("htmx:configRequest", (evt) => {
        const meta = document.querySelector('meta[name="csrf-token"]');
        if (meta && meta.content) {
            evt.detail.headers["X-CSRF-Token"] = meta.content;
        }
    });

    // Clear quick-add input, hide empty state, and show auto-save feedback after HTMX requests.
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
        if (form && form.matches('[data-autosave-form="true"]') && evt.detail.successful) {
            const status = document.getElementById("detail-autosave-status");
            if (status) {
                status.textContent = "Kaydedildi ✓";
                status.classList.add("saved");
            }
        }
    });

    // Close detail panel via close button or Escape key.
    const closeDetailPanel = () => {
        const panel = document.getElementById("detail-panel");
        if (panel && panel.innerHTML.trim() !== "") {
            panel.innerHTML = "";
            return true;
        }
        return false;
    };

    document.addEventListener("click", (evt) => {
        if (evt.target && evt.target.closest('[data-close-detail="true"]')) {
            closeDetailPanel();
        }
    });

    // Unified Composer tabs (Home & Quick Modal).
    document.addEventListener("click", (evt) => {
        const tab = evt.target && evt.target.closest("[data-composer-tab]");
        if (!tab) return;
        const target = tab.dataset.composerTab;
        const container = tab.closest(".unified-composer, .quick-modal-card");
        if (!container) return;

        container.querySelectorAll("[data-composer-tab]").forEach((btn) => {
            btn.classList.toggle("active", btn === tab);
        });
        container.querySelectorAll("[data-composer-pane]").forEach((pane) => {
            const show = pane.dataset.composerPane === target;
            pane.hidden = !show;
            if (show) {
                const input = pane.querySelector('input[type="text"]');
                if (input) input.focus();
            }
        });
    });

    // Global Quick Modal open/close (⌘K / Ctrl+K or "+ Hızlı Ekle" button).
    const quickModal = document.getElementById("quick-modal");
    const openQuickBtn = document.getElementById("open-quick-modal");
    const closeQuickBtn = document.getElementById("close-quick-modal");

    const setQuickModal = (open) => {
        if (!quickModal) return;
        quickModal.hidden = !open;
        if (open) {
            const input = quickModal.querySelector('.composer-pane:not([hidden]) input[type="text"]');
            if (input) requestAnimationFrame(() => input.focus());
        }
    };

    if (openQuickBtn) openQuickBtn.addEventListener("click", () => setQuickModal(true));
    if (closeQuickBtn) closeQuickBtn.addEventListener("click", () => setQuickModal(false));
    if (quickModal) {
        quickModal.addEventListener("click", (evt) => {
            if (evt.target === quickModal) setQuickModal(false);
        });
    }

    // 1-click quick date pills inside Task Detail drawer.
    const formatDateISO = (d) => {
        const y = d.getFullYear();
        const m = String(d.getMonth() + 1).padStart(2, "0");
        const day = String(d.getDate()).padStart(2, "0");
        return `${y}-${m}-${day}`;
    };

    const triggerAutosave = (form) => {
        if (!form) return;
        const status = document.getElementById("detail-autosave-status");
        if (status) {
            status.textContent = "Kaydediliyor…";
            status.classList.remove("saved");
        }
        if (window.htmx) {
            window.htmx.trigger(form, "submit");
        } else {
            form.requestSubmit();
        }
    };

    document.addEventListener("click", (evt) => {
        const btn = evt.target && evt.target.closest("[data-quick-date]");
        if (!btn) return;
        const form = btn.closest("form");
        if (!form) return;
        const dateInput = form.querySelector('input[name="due_date"]');
        if (!dateInput) return;

        const mode = btn.dataset.quickDate;
        const now = new Date();
        if (mode === "today") {
            dateInput.value = formatDateISO(now);
        } else if (mode === "tomorrow") {
            now.setDate(now.getDate() + 1);
            dateInput.value = formatDateISO(now);
        } else if (mode === "next-week") {
            now.setDate(now.getDate() + 7);
            dateInput.value = formatDateISO(now);
        } else if (mode === "clear") {
            dateInput.value = "";
        }
        triggerAutosave(form);
    });

    // Debounced auto-save for Task Detail form fields.
    let autosaveTimer = null;
    document.addEventListener("change", (evt) => {
        const el = evt.target;
        const form = el && el.closest('[data-autosave-form="true"]');
        if (!form) return;
        if (el.tagName === "SELECT" || el.type === "date" || el.type === "time" || el.type === "number") {
            if (autosaveTimer) clearTimeout(autosaveTimer);
            triggerAutosave(form);
        }
    });

    document.addEventListener("input", (evt) => {
        const el = evt.target;
        const form = el && el.closest('[data-autosave-form="true"]');
        if (!form) return;
        if (el.tagName === "TEXTAREA" || el.type === "text") {
            const status = document.getElementById("detail-autosave-status");
            if (status) {
                status.textContent = "Değişiklik var…";
                status.classList.remove("saved");
            }
            if (autosaveTimer) clearTimeout(autosaveTimer);
            autosaveTimer = setTimeout(() => triggerAutosave(form), 750);
        }
    });

    // Escape closes Quick Modal, User Menu, or Detail Panel.
    document.addEventListener("keydown", (evt) => {
        if ((evt.metaKey || evt.ctrlKey) && evt.key.toLowerCase() === "k") {
            evt.preventDefault();
            setQuickModal(quickModal ? quickModal.hidden : true);
            return;
        }
        if (evt.key === "Escape") {
            if (quickModal && !quickModal.hidden) {
                setQuickModal(false);
                return;
            }
            document.querySelectorAll("details.user-menu[open]").forEach((d) => {
                d.open = false;
            });
            closeDetailPanel();
        }
    });

    // Close user menu on outside click.
    document.addEventListener("click", (evt) => {
        document.querySelectorAll("details.user-menu[open]").forEach((menu) => {
            if (!menu.contains(evt.target)) {
                menu.open = false;
            }
        });
    });

    // Bulk selection toolbar visibility.
    const updateBulkBar = () => {
        const bar = document.getElementById("bulk-bar");
        const countEl = document.getElementById("bulk-count");
        if (!bar || !countEl) return;
        const checked = document.querySelectorAll(".bulk-select:checked").length;
        bar.hidden = checked === 0;
        countEl.textContent = `${checked} seçili`;
    };
    document.addEventListener("change", (evt) => {
        if (evt.target && evt.target.classList.contains("bulk-select")) {
            updateBulkBar();
        }
    });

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
                const openBtn = document.getElementById("open-quick-modal");
                if (openBtn) openBtn.click();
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
