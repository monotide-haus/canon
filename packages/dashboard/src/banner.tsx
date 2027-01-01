import { Button, Callout, DescriptionList, InlineCode, Swap } from "@rhodeve/rhei-ui";
import type { PageState } from "./boot";
import { shortAmong } from "./web-view";

// Freshness banner (task 5.4): surfaces manifest.json's own provenance
// fields. design.md's Risk section is explicit that "matches `canon
// report`" is scoped to THIS recorded snapshot input, not the live
// checkout — the banner states that scoping directly rather than
// implying the numbers are current.
//
// It can be neither dismissed nor collapsed. The states replace one another
// in place: each is a node of its own from the first frame of the change, so
// a failure is inserted as a new alert and announced, and the provenance is
// not an alert. None of them fades in either: the part's own entrance would draw the first frame with no banner.
const STANDING = "motion-safe:animate-none";
const DASHBOARD_CMD = "canon dashboard";
const RESTART_AFTER_CMD = " on the computer that runs it and start it again. Without ";
const RESTART_AFTER_FLAG = " it writes a new snapshot when it starts.";

export function SnapshotBanner({ state }: { state: PageState }) {
  return (
    <Swap view={state.status}>
      <Banner state={state} />
    </Swap>
  );
}

function Banner({ state }: { state: PageState }) {
  switch (state.status) {
    case "loading":
      return <Callout className={STANDING}>Loading snapshot…</Callout>;
    case "ready": {
      const { generated_at, source_git_sha, source_digest } = state.manifest;
      // A commit that is `unknown` is no number, and stays as it is.
      const shown = shortAmong([source_git_sha, source_digest]);
      return (
        <Callout className={STANDING}>
          <div className="flex flex-col gap-2">
            <p>
              {
                "Numbers below match canon report for the snapshot recorded at the timestamp below, not necessarily the live checkout."
              }
            </p>
            <DescriptionList
              className="text-foreground"
              items={(
                [
                  ["generated_at", generated_at],
                  ["source_git_sha", shown(source_git_sha)],
                  ["source_digest", shown(source_digest)],
                ] as const
              ).map(([label, value]) => ({ label, value, isMono: true }))}
            />
          </div>
        </Callout>
      );
    }
    case "error":
      return (
        <Callout className={STANDING} tone="destructive" role="alert">
          {/* The part mutes its body: the ink is set here, or the button reads as one that cannot be pressed. */}
          <div className="flex flex-col items-start gap-2 text-foreground wrap-anywhere">
            <p>Failed to load snapshot: {state.message}</p>
            {/* A reload reads the same files again. A new start writes them anew, unless `--snapshot` names a folder. */}
            <p>
              If a reload does not help, stop <InlineCode>{DASHBOARD_CMD}</InlineCode>
              {RESTART_AFTER_CMD}
              <InlineCode>--snapshot</InlineCode>
              {RESTART_AFTER_FLAG}
            </p>
            <Button variant="outline" size="sm" onPress={() => window.location.reload()}>
              Reload the page
            </Button>
          </div>
        </Callout>
      );
    // The repo has no snapshot (`canon dashboard`'s /api/status says so): why,
    // and the fix, in place of panels.
    case "no-snapshot":
      return (
        <Callout className={STANDING} tone="destructive" role="alert" title="No snapshot to show.">
          <div className="flex flex-col gap-2 text-foreground wrap-anywhere">
            <p>{state.reason ?? "The repo's snapshot is not available."}</p>
            <p>{state.fix}</p>
          </div>
        </Callout>
      );
  }
}
