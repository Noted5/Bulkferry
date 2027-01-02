import { start } from "@/parts/start";
import { App } from "~/app";
import { start as waitForShares } from "~/incoming/incoming";

waitForShares();
start(<App />);
