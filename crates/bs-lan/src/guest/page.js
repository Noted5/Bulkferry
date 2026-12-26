"use strict";
const at = (id) => document.getElementById(id);
const say = (title, note) => { at("title").textContent = title; at("note").textContent = note || ""; };
const wait = (ms) => new Promise((done) => setTimeout(done, ms));
const plural = (count) => count === 1 ? "1 file" : `${count} files`;
let from = "";
let current = null;
let stopped = false;

function size(bytes) {
  let value = bytes, unit = "B";
  for (const next of ["KB", "MB", "GB", "TB"]) {
    if (value < 999.5) break;
    value /= 1000;
    unit = next;
  }
  return unit === "B" ? `${bytes} B` : `${value.toFixed(1)} ${unit}`;
}

function closed() {
  for (const id of ["get", "give", "plain"]) at(id).hidden = true;
  say("This page is closed", "The other computer has ended it. Ask for a new QR code.");
}

async function start() {
  let answer;
  try {
    answer = await fetch("join", { method: "POST" });
  } catch {
    return closed();
  }
  if (answer.status === 410) return say("This code was used already", "It works only for one browser. Ask for a new QR code.");
  if (!answer.ok) return closed();
  const { from: name, files } = await answer.json();
  from = name;
  for (const [index, file] of files.entries()) {
    const row = document.createElement("li"), link = document.createElement("a");
    const words = document.createElement("span"), detail = document.createElement("span");
    words.textContent = file.name;
    detail.textContent = size(file.size);
    link.href = `file/${index}`;
    link.download = "";
    link.append(words, detail);
    row.append(link);
    at("files").append(row);
  }
  at("get").hidden = files.length === 0;
  at("all").hidden = files.length < 2;
  at("give-title").textContent = files.length ? "Send files back" : "Send files";
  at("give").hidden = at("plain").hidden = false;
  if (files.length) say(`${from} shares ${plural(files.length)}`, "Tap a file to save it.");
  else say(`Send files to ${from}`, "They ask for permission there first.");
}

function show(words, share) {
  at("progress").hidden = false;
  at("pick").hidden = true;
  at("result").textContent = "";
  at("doing").textContent = words;
  const percent = Math.floor(100 * (share || 0));
  at("fill").style.width = `${percent}%`;
  at("bar").setAttribute("aria-valuenow", percent);
}

function end(words) {
  at("progress").hidden = true;
  at("pick").hidden = false;
  at("pick").textContent = "Choose files";
  at("input").value = "";
  at("result").textContent = words;
}

// Browsers only tell how much was sent with this older function.
const send = (file, id, progress) => new Promise((done) => {
  const request = current = new XMLHttpRequest();
  request.upload.onprogress = (event) => progress(event.loaded);
  request.onload = () => done(request.status);
  request.onerror = request.onabort = () => done(0);
  request.open("PUT", `file/${id}`);
  request.send(file);
});

// A phone that was asleep needs a moment until its network works again.
async function status() {
  for (let tries = 0; ; tries++) {
    let answer = null;
    try {
      answer = await fetch("status");
    } catch (error) {
      if (tries === 5) throw error;
    }
    if (answer && !answer.ok) throw new Error("closed");
    if (answer) return answer.json();
    await wait(1000);
  }
}

async function give(files) {
  stopped = false;
  show(`Waiting until ${from} accepts`);
  const list = files.map((file) => ({ name: file.name, size: file.size, modified: file.lastModified }));
  const asked = await fetch("offer", { method: "POST", body: JSON.stringify(list) });
  if (!asked.ok) return end("These files cannot be sent. Try again.");
  let now = await status();
  while (now.state === "asking") {
    await wait(700);
    now = await status();
  }
  if (now.state === "running") {
    const wanted = now.files, total = wanted.reduce((sum, id) => sum + files[id].size, 0) || 1;
    let before = 0;
    for (const id of wanted) {
      const file = files[id];
      const progress = (loaded) => show(`${size(before + loaded)} of ${size(total)}`, (before + loaded) / total);
      progress(0);
      // Empty files are there already. A lost connection gets a second and a third chance.
      for (let tries = 0; file.size > 0 && !stopped; tries++) {
        const code = await send(file, id, progress);
        if (code === 204 || code === 409) break;
        if (tries === 2) {
          await fetch(`skip/${id}`, { method: "POST" });
          break;
        }
        await wait(1500);
      }
      if (stopped) break;
      before += file.size;
    }
    now = await status();
  }
  end(now.state === "done" ? `Sent ${plural(files.length)} to ${from}.` : now.words || "Not sent.");
}

at("input").addEventListener("change", (event) => {
  const files = [...event.target.files];
  if (files.length) give(files).catch(closed);
});
at("cancel").addEventListener("click", async () => {
  stopped = true;
  if (current) current.abort();
  await fetch("cancel", { method: "POST" }).catch(() => {});
});
start();
