// GEDRoots extension for Claude Desktop: passes the MCP messages Claude Desktop sends on stdin to
// the server of the open GEDRoots app (Streamable HTTP on 127.0.0.1), and its answers back on
// stdout. Claude Desktop runs it with its own Node.js, so nothing has to be installed.
//
// The token is never copied into the extension: it is read from GEDRoots' agents setting file
// (GEDROOTS_SETTINGS) at each session, so a new token or a restarted app needs no reinstall.

"use strict";

const fs = require("fs");
const readline = require("readline");

const URL = process.env.GEDROOTS_URL || "http://127.0.0.1:47280/mcp";
const SETTINGS = process.env.GEDROOTS_SETTINGS || "";

/** Messages shown to the user through Claude when GEDRoots cannot be reached. */
const CLOSED = "GEDRoots is not open, or AI agents are not allowed (GEDRoots › Connect an AI Agent…).";

let session = null;
let protocol = null;
/** The `initialize` request, replayed when the app was restarted (new session). */
let init = null;
/** GEDRoots did not answer `initialize`: the bridge answered for it and waits for the app. */
let offline = false;
/** How often to look for GEDRoots while it is closed. */
const WAIT_MS = 3000;

function token() {
  try {
    const line = fs
      .readFileSync(SETTINGS, "utf8")
      .split(/\r?\n/)
      .find((l) => l.startsWith("token="));
    return line ? line.slice("token=".length).trim() : "";
  } catch {
    return "";
  }
}

function send(msg) {
  process.stdout.write(JSON.stringify(msg) + "\n");
}

/** Messages of an answer: one JSON body, or the `data:` lines of an event stream. */
function messages(type, text) {
  if (!text.trim()) return [];
  if (type.includes("text/event-stream")) {
    const out = [];
    let data = [];
    for (const line of text.split(/\r?\n/)) {
      if (line.startsWith("data:")) data.push(line.slice(5).trimStart());
      else if (line === "" && data.length) {
        out.push(data.join("\n"));
        data = [];
      }
    }
    if (data.length) out.push(data.join("\n"));
    // An event with an empty `data:` only primes the stream (`retry:`).
    return out.filter((d) => d.trim()).map((d) => JSON.parse(d));
  }
  const body = JSON.parse(text);
  return Array.isArray(body) ? body : [body];
}

async function post(msg) {
  const headers = {
    "Content-Type": "application/json",
    Accept: "application/json, text/event-stream",
    Authorization: `Bearer ${token()}`,
  };
  if (session) headers["Mcp-Session-Id"] = session;
  if (protocol) headers["MCP-Protocol-Version"] = protocol;
  const res = await fetch(URL, { method: "POST", headers, body: JSON.stringify(msg) });
  const sid = res.headers.get("mcp-session-id");
  if (sid) session = sid;
  const text = await res.text();
  return { status: res.status, out: res.ok ? messages(res.headers.get("content-type") || "", text) : [] };
}

/** Opens a new session with the `initialize` Claude Desktop sent first. */
async function reopen() {
  session = null;
  const { status } = await post(init);
  if (status >= 400) return false;
  await post({ jsonrpc: "2.0", method: "notifications/initialized" });
  return true;
}

/**
 * GEDRoots was closed when the client started: the session opens anyway with no tools, so the
 * client does not mark the server as failed, and the tools appear as soon as GEDRoots is open.
 */
function startOffline(msg) {
  offline = true;
  send({
    jsonrpc: "2.0",
    id: msg.id,
    result: {
      protocolVersion: (msg.params && msg.params.protocolVersion) || "2025-06-18",
      capabilities: { tools: { listChanged: true }, prompts: { listChanged: true }, resources: {} },
      serverInfo: { name: "gedroots", version: "0" },
      instructions: CLOSED,
    },
  });
  const timer = setInterval(async () => {
    try {
      if (!(await reopen())) return;
    } catch {
      return;
    }
    clearInterval(timer);
    offline = false;
    send({ jsonrpc: "2.0", method: "notifications/tools/list_changed" });
    send({ jsonrpc: "2.0", method: "notifications/prompts/list_changed" });
  }, WAIT_MS);
  timer.unref();
}

/** Answer while GEDRoots is closed: empty lists, an error for anything else. */
function answerOffline(msg) {
  if (msg.id === undefined) return;
  const empty = { "tools/list": "tools", "prompts/list": "prompts", "resources/list": "resources" }[msg.method];
  if (empty) send({ jsonrpc: "2.0", id: msg.id, result: { [empty]: [] } });
  else if (msg.method === "ping") send({ jsonrpc: "2.0", id: msg.id, result: {} });
  else send({ jsonrpc: "2.0", id: msg.id, error: { code: -32000, message: CLOSED } });
}

async function forward(msg) {
  if (msg.method === "initialize") {
    init = msg;
    session = null;
  } else if (offline) {
    return answerOffline(msg);
  }
  try {
    let { status, out } = await post(msg);
    // The app was restarted: its sessions are gone.
    if (status === 404 && init && msg.method !== "initialize" && (await reopen())) {
      ({ status, out } = await post(msg));
    }
    if (status === 401) throw new Error("token");
    if (status >= 400) throw new Error(`HTTP ${status}`);
    for (const m of out) {
      if (msg.method === "initialize" && m.result && m.result.protocolVersion) protocol = m.result.protocolVersion;
      send(m);
    }
  } catch (e) {
    if (msg.method === "initialize" && e.message !== "token") return startOffline(msg);
    if (msg.id === undefined) return;
    const message = e.message === "token" ? "GEDRoots refused the token: turn AI agents off and on again in GEDRoots." : CLOSED;
    send({ jsonrpc: "2.0", id: msg.id, error: { code: -32000, message } });
  }
}

// One message at a time, in order, as stdio requires.
let queue = Promise.resolve();
readline.createInterface({ input: process.stdin }).on("line", (line) => {
  if (!line.trim()) return;
  let msg;
  try {
    msg = JSON.parse(line);
  } catch {
    return;
  }
  queue = queue.then(() => forward(msg));
});
