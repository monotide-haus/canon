// What the server's calls under `/web/api/` answer (crates/canon-server/src/web.rs): canon's own report of the
// operation, in its envelope. Only the fields the pages draw are named.

import type { Section } from "./briefs-render";

export interface Me {
  /** The listed name of an approver, else the person's sign-on id. */
  name: string;
  email: string | null;
  mayApprove: boolean;
  /** The listed names of those who may approve. */
  approvers: string[];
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
  openBlockers: number;
  openShouldFix: number;
}

export interface BriefList {
  complete: boolean;
  briefs: BriefRow[];
}

export interface SpecEntry {
  id?: string;
  path: string;
  kind: "feature";
  state: PartState;
  bytes?: number;
  sha256?: string;
}

export interface SpecList {
  complete: boolean;
  specs: SpecEntry[];
}

export interface SpecDetail {
  id: string;
  path: string;
  kind: "feature";
  bytes: number;
  sha256: string;
  body: string;
}

export interface SubjectSummary {
  id: string;
  title?: string;
  status: string;
  scenarios: number;
  excluded: number;
  evidenced: number;
  validated: number;
  divergent: number;
  reviewed: number;
  staleReviews: number;
  openBlockers: number;
  red?: boolean;
}

export interface ScenarioStep {
  keyword: string;
  text: string;
  inherited?: "background" | "rule";
}

export interface ScenarioItem {
  project_id: string;
  scenario_id: string;
  title: string;
  description?: string;
  source_digest?: string;
  lane?: string;
  case?: string;
  subject_id?: string;
  removed?: boolean;
  steps?: ScenarioStep[];
}

export interface ScenarioLedger {
  subjects: SubjectSummary[];
  unowned: string[];
  scenarios: ScenarioItem[];
}

export interface DailyWorkCount {
  date: string;
  opened: number;
  closed: number;
}

export interface WorkflowSkipSummary {
  repo?: string;
  change: string;
  workflow: string;
  step: string;
  actor: string;
  rationale?: string;
  at: string;
}

export interface BoardWait {
  event: string;
  kind: string;
  waitKind?: string;
  on: string;
  note?: string;
  until?: string;
}

export interface BoardWork {
  id: string;
  state: string;
  kind?: string;
  title?: string;
  askedBy?: string;
  receiver?: string;
  openedAt?: string;
  movedAt?: string;
  closedAt?: string;
  closedBy?: string;
  holder?: { actor: string; session: string; since: string; silent?: boolean };
  waits: BoardWait[];
  overdue: BoardWait[];
  openAsks: { to?: string; question: string; blocking: boolean }[];
  unverifiedLink: boolean;
  unknownActivity: boolean;
  emptyEvidenceClose: boolean;
  directiveBackrefMissing: boolean;
}

export interface BoardBlocker {
  repo?: string;
  source?: string;
  id?: string;
  kind?: string;
  summary?: string;
}

export interface BoardSummary {
  worksTotal: number;
  worksOpen: number;
  worksBlocked: number;
  worksClosed: number;
  milestonesTotal: number;
  milestonesDone: number;
  milestonesLate: number;
  milestonesUnknown?: number;
  milestonesOnTime?: number;
  milestonesOnTimeJudged?: number;
  milestonesMissingTarget?: number;
  milestonesRetroactiveTarget?: number;
  subjectsTotal: number;
  subjectsBlocked: number;
  blockersTotal: number;
  openAsks: number;
  overdueWaits: number;
  alerts?: {
    total: number;
    unverifiedLink: number;
    unknownActivity: number;
    emptyEvidenceClose: number;
    directiveBackrefMissing: number;
    unestimatedOpen?: number;
  };
}

export interface BoardBurnup {
  since: string;
  totalScope: number;
  completedBefore: number;
  completedInWindow: number;
  addedInWindow: number;
  droppedInWindow: number;
  remaining: number;
}

export interface DurationQuantiles {
  p25: number;
  p50: number;
  p75: number;
  p90: number;
}

export interface ReferenceClassCalibration {
  repository: string;
  workKind: string;
  status: "default_tenth" | "low_confidence" | "calibrated" | string;
  insufficientData: boolean;
  scaleFactor: number;
  shrinkageWeight: number;
  directCount: number;
  directPairedCount: number;
  prorataCount: number;
  noneCount: number;
  p50Ratio?: number;
  p85Ratio?: number;
  activeMin?: DurationQuantiles;
  elapsedMin?: DurationQuantiles;
  flowEfficiencyP50?: number;
  tokensTotalP50?: number;
  prorataRatioP50?: number;
}

export interface WorkCalibrateSummary {
  source: string;
  priorRatio: number;
  totalRows: number;
  directRows: number;
  directPairedRows: number;
  prorataRows: number;
  noneRows: number;
  classesTotal: number;
  classesCalibrated: number;
  classesInsufficient: number;
}

export interface WorkCalibrateReport {
  summary: WorkCalibrateSummary;
  classes: ReferenceClassCalibration[];
}

/** A section of the design that does not go together with what is built. */
export interface BoardDesignSection {
  id: string;
  title: string;
  path?: string;
  progress: "built" | "partly_built" | "in_work" | "text_first" | "unchecked";
  /** What says that its text is newer than what is built. */
  textAhead?: { kind: "work" | "line"; id: string }[];
  /** The files it was found built by that changed since, while its text did not. */
  codeChanged?: string[];
}

/** How the design and what is built of it stand, over its sections that are to be built. */
export interface BoardDesign {
  sections: number;
  /** Those of `textChangedSince` and `codeChangedSince` among them. */
  built: number;
  partlyBuilt: number;
  inWork: number;
  textFirst: number;
  unchecked: number;
  textChangedSince: number;
  codeChangedSince: number;
  outOfStep: BoardDesignSection[];
}

export interface RepoBoard {
  asOf: string;
  repository: string;
  health: "ok" | "degraded" | "blocked" | string;
  summary: BoardSummary;
  works: BoardWork[];
  blockers: BoardBlocker[];
  burnup?: BoardBurnup;
  calibration?: WorkCalibrateReport;
  hotSheet?: {
    completed: string;
    atRiskOrBlocked: string;
    needsDecision: string;
  };
  daily?: DailyWorkCount[];
  workflowSkips?: WorkflowSkipSummary[];
  /** Absent without a section of the design that is to be built. */
  design?: BoardDesign;
}

export interface PortfolioRepo {
  repo: string;
  health: string;
  summary: Partial<BoardSummary>;
  blockers: BoardBlocker[];
  burnup?: BoardBurnup;
  calibration?: WorkCalibrateReport;
  daily?: DailyWorkCount[];
  workflowSkips?: WorkflowSkipSummary[];
}

export interface PortfolioBoard {
  asOf: string;
  since?: string;
  repos: PortfolioRepo[];
  errors: { repo: string; error: string }[];
  omittedRepos: number;
  summary: {
    reposTotal: number;
    reposHealthy: number;
    worksOpen: number;
    worksBlocked: number;
    milestonesTotal: number;
    milestonesDone: number;
    milestonesUnknown?: number;
    milestonesAtRisk: number;
    milestonesLate: number;
    milestonesOnTime?: number;
    milestonesOnTimeJudged?: number;
    milestonesMissingTarget?: number;
    milestonesRetroactiveTarget?: number;
    waitingOnOperator: number;
  };
  waitingOnOperator: {
    repo?: string;
    workId?: string;
    title?: string;
    question?: string;
    summary?: string;
  }[];
  hotSheet: {
    completed: { repo?: string; id?: string; kind?: string; summary?: string }[];
    atRiskOrBlocked: {
      repo?: string;
      id?: string;
      source?: string;
      summary?: string;
      title?: string;
    }[];
    needsDecision: { repo?: string; workId?: string; question?: string; summary?: string }[];
  };
  daily?: DailyWorkCount[];
  workflowSkips?: WorkflowSkipSummary[];
}

export interface VaultResearchItem {
  id: string;
  title: string;
  kind?: string;
  status?: string;
  updatedAt?: string;
  path?: string;
  tags?: string[];
}

export interface VaultResearchResponse {
  configured: boolean;
  total: number;
  items: VaultResearchItem[];
  error?: string;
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

/** A file a record names: its bytes are the server's by their hash. */
export interface Attached {
  path: string;
  sha256: string;
}

export interface ReviewRecord {
  at: string;
  actor: Actor;
  reviewer: string;
  scenario_id?: string;
  change_id?: string;
  outcome?: string;
  plan?: { round: number; verdict: string; digest: string };
  artifacts?: Attached[];
}

export interface EvidenceRecord {
  at: string;
  actor: Actor;
  scenario_id?: string;
  verification?: string;
  validation?: string;
  verdict?: string;
  attachments?: Attached[];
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
  /** Of an approved brief: what `policy get` says of the policy's approval. */
  policy?: "none" | "approved" | "unapproved" | "changed" | "unreadable";
  reviews: Part<RecordItem<ReviewRecord>>;
  findings: Part<RecordItem<FindingRecord>>;
  evidence: Part<RecordItem<EvidenceRecord>>;
  files: Part<FileEntry>;
}

interface Envelope<T> {
  data?: T;
  error?: { code: string; message: string };
}

/** Why a call brought nothing to draw. */
export type Failure =
  /** The sign-on ran out: the server said so, or the sign-on in front of it sent the call elsewhere. */
  | "signed-out"
  /** No answer of the server's came back, so what the call did is not known. */
  | "unanswered"
  /** The server refused the call: nothing was done. */
  | "refused";

export class Failed extends Error {
  constructor(
    readonly kind: Failure,
    readonly status: number,
    readonly code: string,
    message: string,
  ) {
    super(message);
  }
}

const RELOADED = "canon.signon-reload";

/**
 * Loads the page again, crossing into it as from page to page. Not `reload()`, which a browser never crosses: the page
 * would be gone in one frame.
 */
export function openAgain(): void {
  window.location.replace(window.location.pathname + window.location.search);
}

/**
 * A read that finds the sign-on expired loads the page again, which is how the sign-on in front of the server gets a
 * new token. Once: when that happens again right after, it is shown.
 */
function reloadForSignOn(): boolean {
  const last = Number(sessionStorage.getItem(RELOADED) ?? 0);
  if (Date.now() - last < 30_000) return false;
  sessionStorage.setItem(RELOADED, String(Date.now()));
  openAgain();
  return true;
}

/** How long a call waits for its answer. */
const ANSWER_MS = 30_000;

const NO_ANSWER = "The server did not answer.";

/** `reloads`: whether an expired sign-on loads the page again by itself; never for a call a person made. */
async function call<T>(path: string, init?: RequestInit, reloads = !init): Promise<T> {
  let response: Response;
  try {
    response = await fetch(path, {
      ...init,
      headers: { accept: "application/json", ...init?.headers },
      // the sign-on in front of the server may answer with a redirect to its own page: a call must not follow it
      redirect: "manual",
      signal: AbortSignal.timeout(ANSWER_MS),
    });
  } catch {
    throw new Failed("unanswered", 0, "NO_ANSWER", NO_ANSWER);
  }
  if (response.type === "opaqueredirect" || response.status === 401) {
    // the page is going away: nothing more is drawn
    if (reloads && reloadForSignOn()) return new Promise<T>(() => {});
    throw new Failed("signed-out", 401, "AUTHENTICATION_REQUIRED", "Sign in again to go on.");
  }
  const answer = (await response.json().catch(() => ({}))) as Envelope<T>;
  if (response.ok && answer.data !== undefined) return answer.data;
  // a 4xx is the server's refusal; a fault or an answer that is not its own leaves the outcome unknown
  throw new Failed(
    response.status >= 400 && response.status < 500 ? "refused" : "unanswered",
    response.status,
    answer.error?.code ?? "UNKNOWN",
    answer.error?.message ?? NO_ANSWER,
  );
}

const repositoryPath = (repository: string) =>
  `/web/api/repos/${repository.split("/").map(encodeURIComponent).join("/")}`;

const changePath = (repository: string, change: string) =>
  `${repositoryPath(repository)}/changes/${encodeURIComponent(change)}`;

export const readMe = () => call<Me>("/web/api/me");

export const readBriefs = (repository: string) =>
  call<BriefList>(`${repositoryPath(repository)}/briefs`);

export const readSpecs = (repository: string) =>
  call<SpecList>(`${repositoryPath(repository)}/specs`);

export const readSpec = (repository: string, id: string) =>
  call<SpecDetail>(`${repositoryPath(repository)}/specs/${encodeURIComponent(id)}`);

export const readScenarios = (repository: string) =>
  call<ScenarioLedger>(`${repositoryPath(repository)}/scenarios`);

export const readPortfolioBoard = (since?: string) =>
  call<PortfolioBoard>(
    since ? `/web/api/board?since=${encodeURIComponent(since)}` : "/web/api/board",
  );

export const readRepoBoard = (repository: string, since?: string) =>
  call<RepoBoard>(
    since
      ? `${repositoryPath(repository)}/board?since=${encodeURIComponent(since)}`
      : `${repositoryPath(repository)}/board`,
  );

export const readVaultResearch = (query = "", limit = 20) => {
  const params = new URLSearchParams();
  if (query.trim()) params.set("q", query.trim());
  params.set("limit", String(limit));
  return call<VaultResearchResponse>(`/web/api/vault/research?${params.toString()}`);
};

/** `reloads` as in every read; a re-read after a press does not load the page away from its answer. */
export const readChange = (repository: string, change: string, reloads = true) =>
  call<ChangeView>(changePath(repository, change), undefined, reloads);

export const fileHref = (repository: string, change: string, id: string) =>
  `${changePath(repository, change)}/files/${encodeURIComponent(id)}`;

/** The file a record names; the server tells its kind from `name`. */
export const attachedHref = (repository: string, sha256: string, name: string) =>
  `${repositoryPath(repository)}/attachments/${sha256}/${encodeURIComponent(name)}`;

/** Approve the brief the page shows: `digest` is the one it was read with. */
export const approveBrief = (repository: string, change: string, digest: string) =>
  call<unknown>(`${changePath(repository, change)}/approve`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ digest }),
  });
