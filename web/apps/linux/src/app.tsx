import "./app.css";
import { type ComponentType, useEffect } from "react";
import styles from "./app.module.css";
import { Inbox, Inboxes, MyLink, Links, Extend, NewInbox } from "./links";
import { type Screen, back, keyOf, useModel } from "./model";
import { Connect, NewLink, Server, Servers } from "./online";
import { Address, Files, Guest, History, Home, Nearby, Offer, Past, Send, Text, Transfer, Welcome, Write } from "./screens";
import { Device, Devices, General, Kinds, Notifications, Profile, Receiving, Sending, Settings, Sounds } from "./settings";

const SCREENS: Record<Screen["at"], ComponentType> = {
  welcome: Welcome, home: Home, send: Send, nearby: Nearby, address: Address, link: NewLink, servers: Servers, server: Server,
  connect: Connect, links: Links, myLink: MyLink, extend: Extend, inboxes: Inboxes, newInbox: NewInbox, inbox: Inbox, write: Write,
  guest: Guest, history: History, past: Past, offer: Offer, transfer: Transfer, files: Files, text: Text, settings: Settings,
  profile: Profile, receiving: Receiving, kinds: Kinds, sending: Sending, sounds: Sounds, notifications: Notifications,
  devices: Devices, device: Device, general: General,
};

export function App() {
  const { screen } = useModel();
  const Shown = SCREENS[screen.at];
  useEffect(() => {
    const pressed = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !event.defaultPrevented) back();
    };
    // The menu of the browser has nothing for this window, except where somebody types.
    const menu = (event: MouseEvent) => {
      if (!(event.target instanceof Element && event.target.closest("input, textarea"))) event.preventDefault();
    };
    addEventListener("keydown", pressed);
    addEventListener("contextmenu", menu);
    return () => {
      removeEventListener("keydown", pressed);
      removeEventListener("contextmenu", menu);
    };
  }, []);
  return (
    <div className={styles.window}>
      <Shown key={keyOf(screen)} />
    </div>
  );
}
