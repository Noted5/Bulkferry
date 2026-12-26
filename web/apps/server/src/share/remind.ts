import { useCallback, useEffect, useRef, useState } from "react";
import { t } from "@/lang";
import sound from "../../../../../assets/sounds/link-ready.wav";

/** A sound, a notification if the browser allows it, and a new title when the files are ready. */
export function useReminder(ready: boolean, name: string) {
  const [state, setState] = useState<"off" | "sound" | "notify">("off");
  const audio = useRef<HTMLAudioElement | null>(null);
  const told = useRef(false);

  const remind = useCallback(async () => {
    // Playing it once, right after the click, allows this page to play it later without one.
    audio.current ??= new Audio(sound);
    audio.current.play().catch(() => {});
    setState("sound");
    // Exists only over HTTPS, and on an iPhone only for pages on the home screen.
    if ("Notification" in window && Notification.permission !== "denied") {
      const answer = await Notification.requestPermission().catch(() => "denied");
      if (answer === "granted") setState("notify");
    }
  }, []);

  useEffect(() => {
    if (!ready || state === "off" || told.current) return;
    told.current = true;
    document.title = t("share.readyTitle", { name });
    audio.current?.play().catch(() => {});
    if (state === "notify") {
      try {
        const note = new Notification(name, { body: t("share.readyNotification"), icon: "/icon.svg" });
        note.onclick = () => {
          window.focus();
          note.close();
        };
      } catch {
        // Android allows this only to installed pages. The sound and the title are enough.
      }
    }
  }, [ready, state, name]);

  return { state, remind };
}
