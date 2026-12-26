import { start } from "@/parts/start";
import { SharePage } from "~/share/page";

start(<SharePage slug={location.pathname.split("/")[2] ?? ""} />);
