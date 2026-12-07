import type { ReactNode } from "react";
import { X } from "lucide-react";
import { Modal } from "@coresys/cscl-ui";
import { tr } from "./i18n.ts";

/** cscl-ui's Modal with a visible close button (clicking outside or Esc also close it; a button is what people look for).
 * shortcut: local wrapper; propose a `closable` option to cscl-ui and drop this. */
export function AppModal({ onClose, labelledBy, className = "", children }: { onClose: () => void; labelledBy?: string; className?: string; children: ReactNode }) {
  return (
    <Modal onClose={onClose} labelledBy={labelledBy} className={`relative ${className}`}>
      <button
        type="button" aria-label={tr("appModal.close")} title={tr("appModal.close_esc")} onClick={onClose}
        className="absolute right-3 top-3 z-10 flex size-7 items-center justify-center rounded-md text-text-muted hover:bg-surface-hover hover:text-text"
      >
        <X size={15} strokeWidth={1.75} />
      </button>
      {children}
    </Modal>
  );
}
