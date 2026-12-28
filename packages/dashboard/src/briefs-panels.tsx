import { Card, CardContent, CardHeader, CardTitle } from "@rhodeve/rhei-ui";
import { useId } from "react";
import { delegationText, relayText, type DelegatedBrief, type RelayedBrief } from "./briefs-render";
import { shortAmong } from "./web-view";

interface Entry {
  changeId: string;
  brief: string;
  /** How the approval was recorded. */
  how: string;
}

function ApprovedPanel({ title, entries }: { title: string; entries: Entry[] }) {
  const titleId = useId();
  if (entries.length === 0) return null;
  return (
    <section aria-labelledby={titleId} className="p-2">
      <Card>
        <CardHeader>
          <CardTitle className="font-semibold">
            <h2 id={titleId}>{title}</h2>
          </CardTitle>
        </CardHeader>
        <CardContent>
          <ul className="flex flex-col gap-2 wrap-anywhere">
            {entries.map((one) => (
              <li key={one.changeId} data-change={one.changeId}>
                <strong>{one.changeId}</strong>
                {` · ${one.brief} · ${one.how}`}
              </li>
            ))}
          </ul>
        </CardContent>
      </Card>
    </section>
  );
}

/** The approved briefs an agent recorded the approval of, so the human can tell them from their own answers. */
export function RelayedPanel({ relayed }: { relayed: RelayedBrief[] }) {
  return (
    <ApprovedPanel
      title="Approved through an agent"
      entries={relayed.map((one) => ({ ...one, how: relayText(one.relay) }))}
    />
  );
}

/** The approved briefs whose approval was given under a delegation, in a panel of their own, apart from the ones an agent relayed. */
export function DelegatedPanel({ delegated }: { delegated: DelegatedBrief[] }) {
  const shown = shortAmong(delegated.flatMap((one) => one.reviewNumber ?? []));
  return (
    <ApprovedPanel
      title="Approved under a delegation"
      entries={delegated.map((one) => ({ ...one, how: delegationText(one, shown) }))}
    />
  );
}
