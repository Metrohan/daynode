(() => {
    const getCsrf = () => {
        const meta = document.querySelector('meta[name="csrf-token"]');
        return meta ? meta.content : "";
    };

    const showToast = (message) => {
        const container = document.getElementById("toast-container");
        if (!container) return;
        const toast = document.createElement("div");
        toast.className = "toast-item";
        toast.textContent = message;
        container.appendChild(toast);
        requestAnimationFrame(() => toast.classList.add("show"));
        setTimeout(() => {
            toast.classList.remove("show");
            setTimeout(() => toast.remove(), 220);
        }, 2600);
    };

    // FLIP animation helper: smoothly slides sibling Post-its when DOM order changes.
    const animateFlip = (board, mutateDom) => {
        const cards = Array.from(board.querySelectorAll(".postit-card"));
        const before = new Map(cards.map((c) => [c, c.getBoundingClientRect()]));

        mutateDom();

        const afterCards = Array.from(board.querySelectorAll(".postit-card"));
        afterCards.forEach((c) => {
            const first = before.get(c);
            if (!first) return;
            const last = c.getBoundingClientRect();
            const dx = first.left - last.left;
            const dy = first.top - last.top;
            if (dx === 0 && dy === 0) return;

            c.style.transition = "none";
            c.style.transform = `translate(${dx}px, ${dy}px)`;
            requestAnimationFrame(() => {
                c.style.transition = "transform 200ms cubic-bezier(0.22, 1, 0.36, 1)";
                c.style.transform = "";
            });
        });
    };

    const persistOrder = async (board) => {
        const ids = Array.from(board.querySelectorAll(".postit-card"))
            .map((c) => Number(c.dataset.noteId))
            .filter((n) => Number.isFinite(n) && n > 0);
        if (ids.length === 0) return;

        try {
            await fetch("/notes/reorder", {
                method: "POST",
                headers: {
                    "Content-Type": "application/json",
                    "X-CSRF-Token": getCsrf(),
                },
                body: JSON.stringify({ note_ids: ids }),
            });
        } catch (_) {
            // Silent fallback; order stays visually intact.
        }
    };

    // Quick Post-it composer color swatches.
    document.addEventListener("click", (evt) => {
        const swatch = evt.target && evt.target.closest("[data-postit-swatch]");
        if (!swatch) return;
        const color = swatch.dataset.postitSwatch;
        const form = swatch.closest("form");
        if (!form) return;

        const input = form.querySelector('input[name="color"]');
        if (input) input.value = color;

        form.querySelectorAll("[data-postit-swatch]").forEach((btn) => {
            btn.classList.toggle("active", btn === swatch);
        });

        const card = form.closest(".postit-composer");
        if (card) {
            card.dataset.postitColor = color;
        }
    });

    // Left / right slide nudge buttons on Post-its.
    document.addEventListener("click", (evt) => {
        const btn = evt.target && evt.target.closest("[data-postit-nudge]");
        if (!btn) return;
        evt.preventDefault();
        evt.stopPropagation();

        const dir = btn.dataset.postitNudge;
        const card = btn.closest(".postit-card");
        const board = card && card.closest("[data-postit-board]");
        if (!card || !board) return;

        const sibling = dir === "left" ? card.previousElementSibling : card.nextElementSibling;
        if (!sibling || !sibling.classList.contains("postit-card")) return;

        animateFlip(board, () => {
            if (dir === "left") {
                board.insertBefore(card, sibling);
            } else {
                board.insertBefore(sibling, card);
            }
        });
        persistOrder(board);
    });

    // Drag-and-drop: reorder Post-its AND drop onto any project card or sidebar project.
    let draggedCard = null;
    let draggedBoard = null;
    let orderChanged = false;

    document.addEventListener("dragstart", (evt) => {
        const card = evt.target && evt.target.closest(".postit-card");
        if (!card) return;
        draggedCard = card;
        draggedBoard = card.closest("[data-postit-board]");
        orderChanged = false;

        card.classList.add("dragging");
        document.body.classList.add("dragging-postit");
        if (evt.dataTransfer) {
            evt.dataTransfer.effectAllowed = "move";
            evt.dataTransfer.setData("text/plain", card.dataset.noteId || "");
        }
    });

    document.addEventListener("dragover", (evt) => {
        if (!draggedCard) return;

        // 1. Hovering over a project drop target (Home project card or Sidebar project).
        const dropProject = evt.target && evt.target.closest("[data-drop-project-id]");
        if (dropProject) {
            evt.preventDefault();
            if (evt.dataTransfer) evt.dataTransfer.dropEffect = "move";
            document.querySelectorAll(".drop-target-active").forEach((el) => {
                if (el !== dropProject) el.classList.remove("drop-target-active");
            });
            dropProject.classList.add("drop-target-active");
            return;
        }

        // Clear project highlights when not over one.
        document.querySelectorAll(".drop-target-active").forEach((el) => {
            el.classList.remove("drop-target-active");
        });

        // 2. Hovering over another Post-it card in the same board -> FLIP slide reorder!
        const overCard = evt.target && evt.target.closest(".postit-card");
        if (overCard && overCard !== draggedCard && draggedBoard && draggedBoard.contains(overCard)) {
            evt.preventDefault();
            const rect = overCard.getBoundingClientRect();
            const insertAfter = evt.clientX > rect.left + rect.width / 2;
            const refNode = insertAfter ? overCard.nextElementSibling : overCard;
            if (refNode !== draggedCard && draggedCard.nextElementSibling !== refNode) {
                animateFlip(draggedBoard, () => {
                    draggedBoard.insertBefore(draggedCard, refNode);
                });
                orderChanged = true;
            }
        }
    });

    document.addEventListener("drop", async (evt) => {
        if (!draggedCard) return;
        const dropProject = evt.target && evt.target.closest("[data-drop-project-id]");
        if (!dropProject) return;

        evt.preventDefault();
        dropProject.classList.remove("drop-target-active");

        const noteId = draggedCard.dataset.noteId;
        const noteTitle = draggedCard.dataset.noteTitle || "Note";
        const projectId = dropProject.dataset.dropProjectId;
        const projectName = dropProject.dataset.dropProjectName || "Project";
        const cardRef = draggedCard;

        try {
            const body = new URLSearchParams({ project_id: projectId });
            const resp = await fetch(`/notes/${noteId}/assign-project`, {
                method: "POST",
                headers: {
                    "Accept": "application/json",
                    "Content-Type": "application/x-www-form-urlencoded",
                    "X-CSRF-Token": getCsrf(),
                },
                body: body.toString(),
            });

            if (resp.ok) {
                cardRef.classList.add("postit-dropped");
                // Update project card's note count badge live if present.
                const countEl = dropProject.querySelector("[data-project-note-count]");
                if (countEl) {
                    const current = parseInt(countEl.textContent || "0", 10);
                    if (!Number.isNaN(current)) {
                        countEl.textContent = String(current + 1);
                    }
                }
                showToast(`Moved "${noteTitle}" → ${projectName}`);
                setTimeout(() => {
                    // Refresh pill or remove from Quick-Only board cleanly.
                    if (cardRef.dataset.removeOnAssign === "true") {
                        cardRef.remove();
                    } else {
                        cardRef.classList.remove("postit-dropped");
                        const sel = cardRef.querySelector('select[name="project_id"]');
                        if (sel) sel.value = projectId;
                        const badge = cardRef.querySelector("[data-note-project-badge]");
                        if (badge) {
                            badge.textContent = projectName;
                            badge.classList.remove("badge-unassigned");
                        }
                    }
                }, 260);
            }
        } catch (_) {
            showToast("Could not move note. Please try again.");
        }
    });

    document.addEventListener("dragend", () => {
        if (draggedCard) {
            draggedCard.classList.remove("dragging");
        }
        document.body.classList.remove("dragging-postit");
        document.querySelectorAll(".drop-target-active").forEach((el) => {
            el.classList.remove("drop-target-active");
        });
        if (orderChanged && draggedBoard) {
            persistOrder(draggedBoard);
        }
        draggedCard = null;
        draggedBoard = null;
        orderChanged = false;
    });
})();
