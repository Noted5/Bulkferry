import { createContext, useContext } from "react";
import type { State } from "@/api";

/** The page of a link that waits until somebody has signed in, in the storage of this tab */
export const BACK = "bulkferry.back";

export const StateContext = createContext<{ state: State; reload: () => Promise<void> } | null>(null);

export function useServer() {
  const value = useContext(StateContext);
  if (!value) throw new Error("outside of the app");
  return value;
}
