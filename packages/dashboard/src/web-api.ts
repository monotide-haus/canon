// What the server's calls under `/web/api/` answer (crates/canon-server/src/web.rs): canon's own report of the
// operation, in its envelope. Only the fields the pages draw are named.

import type { Section } from "./briefs-render";

export interface Me {
  /** The listed name of an approver, else the person's sign-on id. */
  name: string;
  email: string | null;
  mayApprove: boolean;
  /** `owner/name`. */
  repositories: string[];
}

export type BriefStatus = "waiting" | "approved" | "edited" | "deferred" | "dropped" | "unreadable";

export interface BriefRow {
  change: string;
  title?: string;
  status: BriefStatus;
  approver?: string;
  at?: string;
  openFindings: number;
}

export interface BriefList {
  complete: boolean;
  briefs: BriefRow[];
}

export type PartState = "present" | "missing" | "unreadable";

export interface Part<T> {
  state: PartState;
  items: T[];
}

export interface Actor {
  agent_id: string;
}

export interface FindingRecord {
  at: string;
  actor: Actor;
  round: number;
  seq: number;
  severity: string;
  disposition: string;
  reviewer: string;
  summary: string;
  file_ref?: string;
}

export interface ReviewRecord {
  at: string;
  actor: Actor;
  reviewer: string;
  scenario_id?: string;
  change_id?: string;
  outcome?: string;
  plan?: { round: number; verdict: string; digest: string };
}

export interface EvidenceRecord {
  at: string;
  actor: Actor;
  scenario_id?: string;
  verification?: string;
  validation?: string;
  verdict?: string;
}

export interface RecordItem<R> {
  id: string;
  commit?: string;
  freshness?: "current" | "stale" | "unknown";
  record: R;
}

export interface Blocker {
  line: number;
  message: string;
}

export interface FileEntry {
  /** What `files.get` takes: the name with `/` written `~`. */
  id: string;
  name: string;
  state: PartState;
  bytes?: number;
}

export interface Link {
  url: string;
  kind: "pullRequest" | "branch" | "commit";
}

export interface ChangeView {
  change: string;
  title?: string;
  /** Where the brief stands, as the list shows it. */
  status: BriefStatus;
  /** False when any part is there and cannot be read: such a change is read again, not judged. */
  complete: boolean;
  links: Part<Link>;
  brief: {
    state: PartState;
    approvalDigest?: string;
    body?: string;
    blockers: Blocker[];
    sections: Section[];
  };
  approval: { state: PartState; approver?: string; at?: string; current: boolean };
  reviews: Part<RecordItem<ReviewRecord>>;
  findings: Part<RecordItem<FindingRecord>>;
  evidence: Part<RecordItem<EvidenceRecord>>;
  files: Part<FileEntry>;
}

interface Envelope<T> {
  data?: T;
  error?: { code: string; message: string };
}

/** A call the server refused. */
export class Refused extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
    message: string,
  ) {
    super(message);
  }
}

const RELOADED = "canon.signon-reload";

/**
 * An expired sign-on answers 401: the page is loaded again, which is how the sign-on in front of the server gets a new
 * token. Once: a 401 right after that is shown.
 */
function reloadForSignOn(): boolean {
  const last = Number(sessionStorage.getItem(RELOADED) ?? 0);
  if (Date.now() - last < 30_000) return false;
  sessionStorage.setItem(RELOADED, String(Date.now()));
  window.location.reload();
  return true;
}

async function call<T>(path: string, init?: RequestInit): Promise<T> {
  const response = await fetch(path, {
    ...init,
    headers: { accept: "application/json", ...init?.headers },
  });
  if (response.status === 401) {
    // the page is going away: nothing more is drawn
    if (reloadForSignOn()) return new Promise<T>(() => {});
    throw new Refused(401, "AUTHENTICATION_REQUIRED", "Sign in again to go on.");
  }
  const answer = (await response.json().catch(() => ({}))) as Envelope<T>;
  if (!response.ok || answer.data === undefined)
    throw new Refused(
      response.status,
      answer.error?.code ?? "UNKNOWN",
      answer.error?.message ?? `The server answered ${response.status}.`,
    );
  return answer.data;
}

const repositoryPath = (repository: string) =>
  `/web/api/repos/${repository.split("/").map(encodeURIComponent).join("/")}`;

const changePath = (repository: string, change: string) =>
  `${repositoryPath(repository)}/changes/${encodeURIComponent(change)}`;

export const readMe = () => call<Me>("/web/api/me");

export const readBriefs = (repository: string) =>
  call<BriefList>(`${repositoryPath(repository)}/briefs`);

export const readChange = (repository: string, change: string) =>
  call<ChangeView>(changePath(repository, change));

export const fileHref = (repository: string, change: string, id: string) =>
  `${changePath(repository, change)}/files/${encodeURIComponent(id)}`;

/** Approve the brief the page shows: `digest` is the one it was read with. */
export const approveBrief = (repository: string, change: string, digest: string) =>
  call<unknown>(`${changePath(repository, change)}/approve`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ digest }),
  });
