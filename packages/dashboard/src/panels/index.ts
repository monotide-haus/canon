import type { Panel } from "../render-table";
import { FLYWHEEL_FUNNEL } from "./flywheel-funnel";
import { REVIEW_BURNDOWN } from "./review-burndown";
import { REVIEW_ROUNDS } from "./review-rounds";
import { REVIEW_TOTALS } from "./review-totals";
import { ROLE_MEMORY } from "./role-memory";
import { TRUST_MATRIX } from "./trust-matrix";

/** The six panels, in the order the page shows them. */
export const PANELS: readonly Panel[] = [
  TRUST_MATRIX,
  ROLE_MEMORY,
  FLYWHEEL_FUNNEL,
  REVIEW_BURNDOWN,
  REVIEW_ROUNDS,
  REVIEW_TOTALS,
];
