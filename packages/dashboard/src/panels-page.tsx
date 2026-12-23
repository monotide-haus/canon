import { afterDrawn, PanelCard } from "@rhodeve/rhei-ui";
import { useEffect, useState } from "react";
import { SnapshotBanner } from "./banner";
import type { PageState } from "./boot";
import { PANELS } from "./panels";
import { renderTable } from "./render-table";

/** The banner and, unless the snapshot cannot be shown, the six panels: their places are held while it loads. */
export function PanelsView({ state }: { state: PageState }) {
  return (
    <main className="flex flex-col gap-6">
      <SnapshotBanner state={state} />
      {state.status === "loading" || state.status === "ready"
        ? PANELS.map((panel, index) => (
            <PanelCard key={panel.id} id={`panel-${panel.id}`} title={panel.title}>
              <p className="panel-source font-mono text-xs text-muted-foreground">{panel.source}</p>
              {renderTable(panel, state.status === "ready" ? state.rows[index] : undefined)}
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
