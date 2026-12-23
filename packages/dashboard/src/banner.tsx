import { AlertBanner, DescriptionList } from "@rhodeve/rhei-ui";
import type { PageState } from "./boot";

// Freshness banner (task 5.4): surfaces manifest.json's own provenance
// fields. design.md's Risk section is explicit that "matches `canon
// report`" is scoped to THIS recorded snapshot input, not the live
// checkout — the banner states that scoping directly rather than
// implying the numbers are current.
//
// It can be neither dismissed nor collapsed. Each state is a node of its
// own (`key`), so a failure is inserted as a new alert and announced, and
// the provenance is not an alert.
export function SnapshotBanner({ state }: { state: PageState }) {
  switch (state.status) {
    case "loading":
      return <AlertBanner key="loading">Loading snapshot…</AlertBanner>;
    case "ready":
      return (
        <AlertBanner key="ready">
          <div className="flex flex-col gap-2">
            <p>
              Numbers below match canon report for the snapshot recorded at the timestamp below —
              not necessarily the live checkout.
            </p>
            <DescriptionList
              className="text-foreground"
              items={(["generated_at", "source_git_sha", "source_digest"] as const).map(
                (field) => ({
                  label: field,
                  value: state.manifest[field],
                  mono: true,
                }),
              )}
            />
          </div>
        </AlertBanner>
      );
    case "error":
      return (
        <AlertBanner key="error" tone="destructive">
          <p className="text-foreground wrap-anywhere">Failed to load snapshot: {state.message}</p>
        </AlertBanner>
      );
    // The repo has no snapshot (`canon dashboard`'s /api/status says so): why,
    // and the fix, in place of panels.
    case "no-snapshot":
      return (
        <AlertBanner key="no-snapshot" tone="destructive" title="No snapshot to show.">
          <div className="flex flex-col gap-2 text-foreground wrap-anywhere">
            <p>{state.reason ?? "The repo's snapshot is not available."}</p>
            <p>{state.fix}</p>
          </div>
        </AlertBanner>
      );
  }
}
