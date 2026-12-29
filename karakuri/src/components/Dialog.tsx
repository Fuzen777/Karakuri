import { useEffect, useId, useRef, type ReactNode } from "react";

interface DialogProps {
  title: string;
  subtitle?: ReactNode;
  footer: ReactNode;
  onClose: () => void;
  children: ReactNode;
  wide?: boolean;
}

const FOCUSABLE = "button:not(:disabled), input:not(:disabled), a[href], [tabindex]:not([tabindex='-1'])";

/** A modal following the shared design: Escape closes it, and the keyboard stays inside. */
export function Dialog({ title, subtitle, footer, onClose, children, wide }: DialogProps) {
  const titleId = useId();
  const card = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const before = document.activeElement as HTMLElement | null;
    if (!card.current?.contains(document.activeElement)) card.current?.focus();
    return () => before?.focus();
  }, []);

  // On the window, since a button that disables itself drops the focus outside. An open menu closes before the dialog.
  useEffect(() => {
    const closeOnEscape = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !event.defaultPrevented) onClose();
    };
    window.addEventListener("keydown", closeOnEscape);
    return () => window.removeEventListener("keydown", closeOnEscape);
  }, [onClose]);

  return (
    <div
      className="scrim"
      onKeyDown={(event) => {
        if (event.key !== "Tab" || !card.current) return;
        const reachable = [...card.current.querySelectorAll<HTMLElement>(FOCUSABLE)];
        const edge = event.shiftKey ? reachable[0] : reachable[reachable.length - 1];
        if (document.activeElement === edge || document.activeElement === card.current) {
          event.preventDefault();
          (event.shiftKey ? reachable[reachable.length - 1] : reachable[0])?.focus();
        }
      }}
    >
      <div className="dialog fui-floating" data-wide={wide || undefined} role="dialog" aria-modal="true" aria-labelledby={titleId} tabIndex={-1} ref={card}>
        <div className="dialog-body">
          <div>
            <h2 id={titleId}>{title}</h2>
            {subtitle ? <small>{subtitle}</small> : null}
          </div>
          {children}
        </div>
        <div className="footer">{footer}</div>
      </div>
    </div>
  );
}
