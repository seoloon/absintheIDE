import { Component, type ComponentType, type ReactNode } from "react";
import { Button } from "@coresys/cscl-ui";
import { reportError } from "./reportError";
import { tr } from "./i18n.ts";

/** A panel that throws shows this instead; the rest of the window keeps working. */
class ErrorBoundary extends Component<{ children: ReactNode }, { error: Error | null; run: number }> {
  state = { error: null as Error | null, run: 0 };
  static getDerivedStateFromError(error: Error) {
    return { error };
  }
  componentDidCatch(error: Error) {
    reportError(error);
  }
  render() {
    const { error, run } = this.state;
    if (!error) return <div key={run} className="contents">{this.props.children}</div>;
    return (
      <div role="alert" className="flex h-full flex-col items-start gap-3 overflow-auto bg-surface p-4">
        <p className="text-[13px]">{tr("errorBoundary.this_panel_ran_into_an")}</p>
        <pre className="selectable whitespace-pre-wrap text-xs text-text-muted">{error.message}</pre>
        <div className="flex gap-1.5">
          <Button size="sm" onClick={() => this.setState({ error: null, run: run + 1 })}>{tr("errorBoundary.reload_panel")}</Button>
          <Button size="sm" variant="secondary" onClick={() => void navigator.clipboard.writeText(error.stack ?? error.message).catch(reportError)}>{tr("errorBoundary.copy_error")}</Button>
        </div>
      </div>
    );
  }
}

export const withBoundary = <P extends object>(Panel: ComponentType<P>) =>
  function Bounded(props: P) {
    return <ErrorBoundary><Panel {...props} /></ErrorBoundary>;
  };
