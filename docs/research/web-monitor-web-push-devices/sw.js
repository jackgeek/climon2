// Throwaway service worker for the Web Push device probe. It shows what a
// declarative payload declares and reports what it saw to the probe. The
// reports are for measuring only: the decided worker makes no request.
const VERSION = 4;
const report = (o) => fetch("/report", { method: "POST", body: JSON.stringify({ who: "sw", v: VERSION, scope: self.registration.scope, ...o }) }).catch(() => {});

self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", (e) => e.waitUntil(self.clients.claim()));

self.addEventListener("push", (e) => {
  e.waitUntil((async () => {
    let msg = null;
    let text = "";
    try { text = e.data ? e.data.text() : ""; msg = JSON.parse(text); } catch {}
    const windows = await self.clients.matchAll({ type: "window", includeUncontrolled: true });
    const seen = windows.map((c) => ({ url: c.url, focused: c.focused, visibility: c.visibilityState }));
    if (msg && msg.probe === "silent") {
      await report({ ev: "push", shown: false, windows: seen });
      return;
    }
    const n = msg && msg.web_push === 8030 ? msg.notification : msg && msg.probe === "show" ? msg : { title: "Probe: not declarative", body: text.slice(0, 80) };
    await self.registration.showNotification(n.title, { body: n.body, tag: n.tag, data: { navigate: n.navigate, ...(n.data || {}) } });
    const open = await self.registration.getNotifications();
    await report({ ev: "push", shown: true, title: n.title, tag: n.tag, windows: seen, openNotifications: open.map((x) => ({ title: x.title, body: x.body, tag: x.tag })) });
  })());
});

self.addEventListener("notificationclick", (e) => {
  e.notification.close();
  const target = e.notification.data && e.notification.data.navigate;
  e.waitUntil((async () => {
    const windows = await self.clients.matchAll({ type: "window", includeUncontrolled: true });
    const seen = windows.map((c) => ({ url: c.url, focused: c.focused, visibility: c.visibilityState }));
    let how = "none";
    let error = null;
    try {
      // A window of this origin is brought forward and told where to go; with
      // none, or for an address on another site, a new window is opened.
      const same = windows.find((c) => new URL(c.url).origin === self.location.origin);
      if (same && new URL(target).origin === self.location.origin) {
        await same.focus();
        same.postMessage({ navigate: target });
        how = "focused existing window";
      } else {
        const opened = await self.clients.openWindow(target);
        how = opened ? "opened new window" : "opened new window (no client returned)";
      }
    } catch (err) { error = String(err); }
    await report({ ev: "notificationclick", target, windows: seen, how, error });
  })());
});

self.addEventListener("pushsubscriptionchange", (e) => {
  e.waitUntil(report({ ev: "pushsubscriptionchange", hasNew: !!e.newSubscription, hasOld: !!e.oldSubscription }));
});
