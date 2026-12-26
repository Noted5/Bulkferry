import { type ReactNode, useCallback, useState } from "react";
import { BottomSheet } from "@/components/arc/bottom-sheet/bottom-sheet";
import { Dialog, DialogContent } from "@/components/arc/dialog/dialog";
import { useMedia } from "@/use";

type Props = { open: boolean; onClose: () => void; title: string; description?: string; children: ReactNode };

/** Handle, title and explanation of a sheet, and the free space at its end */
const AROUND = 150;

/** A dialog on a desktop, a sheet at the lower edge on a phone, where the thumb is. */
export function Sheet({ open, onClose, title, description, children }: Props) {
  const phone = useMedia("(max-width: 640px)");
  const [height, setHeight] = useState(0);
  // As high as its content, so that no button hides below the edge
  const measure = useCallback((element: HTMLDivElement | null) => {
    if (!element) return;
    const observer = new ResizeObserver(() => setHeight(element.offsetHeight));
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  const change = (next: boolean) => {
    if (!next) onClose();
  };
  if (phone) {
    return (
      <BottomSheet open={open} onOpenChange={change} title={title} description={description} detents={[height ? Math.min(0.94, (height + AROUND) / innerHeight) : 0.5]}>
        <div ref={measure}>{children}</div>
      </BottomSheet>
    );
  }
  return (
    <Dialog open={open} onOpenChange={change}>
      <DialogContent title={title} description={description}>
        {children}
      </DialogContent>
    </Dialog>
  );
}
