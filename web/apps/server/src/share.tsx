import { lazy, Suspense } from "react";
import { start } from "@/parts/start";
import { SharePage } from "~/share/page";

/** Most visitors have a link with files, so the page with several links is loaded only when it is needed. */
const CollectionPage = lazy(() => import("~/share/collection"));

const [, kind, slug = ""] = location.pathname.split("/");
start(
  kind === "c" ? (
    <Suspense>
      <CollectionPage slug={slug} />
    </Suspense>
  ) : (
    <SharePage slug={slug} />
  ),
);
