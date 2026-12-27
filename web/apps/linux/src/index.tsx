import { listen } from "@tauri-apps/api/event";
import { start } from "@/parts/start";
import { system } from "./agent";
import { App } from "./app";
import { begin, dragged } from "./model";

await begin();
start(<App />);
void listen<Parameters<typeof dragged>[0]>("dragged", ({ payload }) => dragged(payload));
// Not before the first page is there, so nobody sees an empty window. A hidden one gets no frames to wait for.
if (document.hidden) setTimeout(() => void system.painted());
else requestAnimationFrame(() => requestAnimationFrame(() => void system.painted()));
