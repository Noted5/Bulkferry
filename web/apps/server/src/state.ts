import { createContext, useContext } from "react";
import type { State } from "@/api";

export const StateContext = createContext<{ state: State; reload: () => Promise<void> } | null>(null);

export function useServer() {
  const value = useContext(StateContext);
  if (!value) throw new Error("outside of the app");
  return value;
}
