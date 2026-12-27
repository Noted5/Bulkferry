import { Download04Icon } from "@hugeicons/core-free-icons";
import type { SharedFile } from "@/api";
import { Icon } from "@/components/arc/lib/icons";
import type { Door } from "~/secret/open";

/** A real link where there is one, so that people can copy it or open it elsewhere */
export function Save({ door, file, className, label }: { door: Door; file: SharedFile; className: string; label: string }) {
  const icon = <Icon icon={Download04Icon} size={18} />;
  return door.address ? (
    <a className={className} href={door.address(file)} download aria-label={label}>
      {icon}
    </a>
  ) : (
    <button type="button" className={className} aria-label={label} onClick={() => door.save(file)}>
      {icon}
    </button>
  );
}
