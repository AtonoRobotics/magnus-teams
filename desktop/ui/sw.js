// Magnus Zero-PII Service Worker for PWA Push Notifications.
// Privacy invariant: NEVER display message bodies, task titles, recipients,
// dollar amounts, or arbitrary payload fields in OS push notifications.
"use strict";

function safeApproveUrl(raw) {
  if (typeof raw === "string" && raw.startsWith("/#/approve")) return raw;
  return "/#/approve";
}

function buildZeroPiiNotification(payload) {
  const data = payload && typeof payload === "object" ? payload : {};
  const kind = data.kind === "test_ping" ? "test_ping" : "approval_pending";
  const askId = typeof data.ask_id === "string" && data.ask_id ? data.ask_id : "";
  const pending = Number.isFinite(Number(data.pending)) ? Math.max(0, Math.floor(Number(data.pending))) : 0;
  const body = kind === "test_ping"
    ? "Push alerts are enabled for approvals."
    : pending > 1
      ? `1 action needs your approval (${pending} pending).`
      : "1 action needs your approval.";
  return {
    title: "Magnus",
    options: {
      body,
      tag: askId ? `magnus-ask-${askId}` : "magnus-inbox",
      data: { url: safeApproveUrl(data.url) },
    },
  };
}

self.addEventListener("install", event => {
  event.waitUntil(self.skipWaiting());
});

self.addEventListener("activate", event => {
  event.waitUntil(self.clients.claim());
});

self.addEventListener("push", event => {
  let payload = {};
  try {
    payload = event.data ? event.data.json() : {};
  } catch {
    payload = {};
  }
  const notice = buildZeroPiiNotification(payload);
  event.waitUntil(self.registration.showNotification(notice.title, notice.options));
});

self.addEventListener("notificationclick", event => {
  event.notification.close();
  const target = safeApproveUrl(event.notification?.data?.url);
  event.waitUntil(
    self.clients.matchAll({ type: "window", includeUncontrolled: true }).then(list => {
      for (const client of list) {
        if ("navigate" in client && "focus" in client) {
          return client.navigate(target).then(c => c ? c.focus() : client.focus()).catch(() => client.focus());
        }
        if ("focus" in client) return client.focus();
      }
      return self.clients.openWindow(target);
    }),
  );
});
