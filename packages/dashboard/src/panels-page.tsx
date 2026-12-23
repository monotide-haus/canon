import { afterDrawn, LoadingState, PanelCard } from "@rhodeve/rhei-ui";
import { useEffect, useState } from "react";
import { SnapshotBanner } from "./banner";
import type { PageState } from "./boot";
import { PANELS } from "./panels";
import { renderTable } from "./render-table";

/**
 * The banner and, under it, the six panels once their rows are here; one placeholder holds their place while the
 * snapshot loads, so nothing on the page moves when it arrives. A snapshot that cannot be shown has no panels.
 */
export function PanelsView({ state }: { state: PageState }) {
  return (
    <main className="flex flex-col gap-6">
      <SnapshotBanner state={state} />
      {state.status === "loading" ? <LoadingState /> : null}
      {state.status === "ready"
        ? PANELS.map((panel, index) => (
            <PanelCard key={panel.id} id={`panel-${panel.id}`} title={panel.title}>
              {/* Drawn up to its title: the view's name belongs to the heading, not to the table. */}
              <p className="panel-source -mt-1 font-mono text-xs text-muted-foreground">
                {panel.source}
              </p>
              {renderTable(panel, state.rows[index]!)}
            </PanelCard>
          ))
        : null}
    </main>
  );
}

export function PanelsPage({ loading }: { loading: Promise<PageState> }) {
  const [state, setState] = useState<PageState>({ status: "loading" });
  useEffect(() => {
    void loading.then(setState);
  }, [loading]);
  // What the headless tests wait on instead of polling the DOM for table rows: set once the settled page is drawn.
  useEffect(() => {
    if (state.status === "loading") return undefined;
    return afterDrawn(() => {
      document.body.dataset.status = state.status;
    });
  }, [state.status]);
  return <PanelsView state={state} />;
}
