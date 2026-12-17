import "./style.css";
import { boot } from "./boot";
import { loadSnapshot } from "./snapshot";
import { renderNav } from "./nav";
import { fetchSnapshotStatus } from "./status";
import { renderTrustMatrix } from "./panels/trust-matrix";
import { renderRoleMemory } from "./panels/role-memory";
import { renderFlywheelFunnel } from "./panels/flywheel-funnel";
import { renderReviewBurndown } from "./panels/review-burndown";
import { renderReviewRounds } from "./panels/review-rounds";
import { renderReviewTotals } from "./panels/review-totals";

void boot({
  renderNav,
  fetchSnapshotStatus,
  loadSnapshot,
  renderTrustMatrix,
  renderRoleMemory,
  renderFlywheelFunnel,
  renderReviewBurndown,
  renderReviewRounds,
  renderReviewTotals,
});
