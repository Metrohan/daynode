const CACHE_NAME = "daynode-static-v11";
const STATIC_ASSETS = [
    "/static/app.css?v=11",
    "/static/app.js?v=11",
    "/static/highlight.js?v=11",
    "/static/postit.js?v=11",
    "/static/htmx.min.js?v=11",
    "/favicon.svg",
    "/manifest.json"
];

self.addEventListener("install", (event) => {
    event.waitUntil(
        caches.open(CACHE_NAME).then((cache) => cache.addAll(STATIC_ASSETS))
    );
    self.skipWaiting();
});

self.addEventListener("activate", (event) => {
    event.waitUntil(
        caches.keys().then((keys) =>
            Promise.all(
                keys
                    .filter((k) => k !== CACHE_NAME)
                    .map((k) => caches.delete(k))
            )
        )
    );
    self.clients.claim();
});

self.addEventListener("fetch", (event) => {
    const req = event.request;
    if (req.method !== "GET") return;
    const url = new URL(req.url);
    if (url.origin !== self.location.origin) return;

    const fullPath = url.pathname + url.search;
    if (STATIC_ASSETS.includes(fullPath)) {
        event.respondWith(
            caches.match(req).then((cached) => cached || fetch(req))
        );
    }
});
