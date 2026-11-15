import { useEffect, useState } from "react";
import { motion } from "motion/react";
import { Crown, UserPlus, Pencil, Check, X, Pause, Play, Ban, ShieldCheck } from "lucide-react";
import type { Agent, AgentBudget, Economy, Model, OrgProposal, PayWith, PlanWindow, ReasoningEffort, Tool } from "../lib/api";
import { PLAN_WINDOWS } from "../lib/api";
import { api } from "../lib/api";
import { Button } from "./ui/button";
import { Badge, Input } from "./ui/primitives";
import { Chip } from "./ui/controls";
import { cn } from "../lib/utils";
import { useT, useFormats } from "../lib/i18n";
import { FALLBACK_ICON, FUNCTION_ICONS } from "../lib/catalog";
import { OrgProposalPanel, TwoRoads } from "./OrgProposal";
import { openAccountsDialog } from "../lib/events";

export function OrgChart({
  agents,
  budgets,
  economy,
  payWith,
  onPayerChanged,
  planWindows,
  proposal,
  onChanged,
  onHireUnder,
  onTalkToCeo,
  models = [],
}: {
  agents: Agent[];
  budgets: AgentBudget[];
  /** How the server pays, so a cap is read as what it is (ADR-0030). */
  economy: Economy | null;
  /** Whether the person chose the plan (ADR-0037) — undone from here. */
  payWith: PayWith;
  onPayerChanged: () => void;
  /** Where each of the plan's windows stands, as last reported. */
  planWindows: Record<string, PlanWindow>;
  /** A team the CEO drew up and you have not answered yet (M15). */
  proposal: OrgProposal | null;
  onChanged: () => void;
  onHireUnder: (managerId: string | null) => void;
  onTalkToCeo: () => void;
  models?: Model[];
}) {
  const t = useT();
  const active = agents.filter((a) => a.status !== "terminated");
  // First run: the founding CEO and nobody else, nothing proposed yet.
  const ceo = active.find((a) => a.reports_to === null);
  const alone = active.length === 1 && !!ceo && !proposal;
  const childrenOf = (id: string | null) => active.filter((a) => (a.reports_to ?? null) === id);
  const budgetOf = (id: string) => budgets.find((b) => b.agent_id === id);

  return (
    <div className="flex-1 overflow-auto px-6 pb-8">
      <div className="mx-auto max-w-3xl">
        {alone && ceo && (
          <TwoRoads
            ceoName={ceo.name}
            onTalkToCeo={onTalkToCeo}
            onHire={() => onHireUnder(ceo.id)}
          />
        )}
        {proposal && <OrgProposalPanel proposal={proposal} onChanged={onChanged} />}

        {active.length > 0 && (
          <EconomyNote
            economy={economy}
            payWith={payWith}
            onPayerChanged={onPayerChanged}
            planWindows={planWindows}
          />
        )}

        {/* The human owner is the root of the chart. */}
        <div className="mb-2 flex items-center gap-3 rounded-lg border border-border bg-card p-3.5 shadow-soft">
          <span className="flex h-9 w-9 items-center justify-center rounded-md bg-primary text-primary-foreground">
            <Crown className="h-4.5 w-4.5" />
          </span>
          <div className="min-w-0">
            <p className="font-medium">{t("org.you")}</p>
            <p className="text-xs text-muted-foreground">{t("org.ownerLine")}</p>
          </div>
          <Button size="sm" variant="outline" className="ml-auto" onClick={() => onHireUnder(null)}>
            <UserPlus className="h-4 w-4" />
            {t("nav.hire")}
          </Button>
        </div>

        <Tree
          nodes={childrenOf(null)}
          childrenOf={childrenOf}
          agents={active}
          budgetOf={budgetOf}
          economy={economy}
          depth={0}
          onChanged={onChanged}
          onHireUnder={onHireUnder}
          models={models}
        />
        {active.length === 0 && (
          <p className="mt-6 text-center text-sm text-muted-foreground">{t("org.empty")}</p>
        )}
      </div>
    </div>
  );
}

function Tree({
  nodes,
  childrenOf,
  agents,
  budgetOf,
  economy,
  depth,
  onChanged,
  onHireUnder,
  models = [],
}: {
  nodes: Agent[];
  childrenOf: (id: string) => Agent[];
  agents: Agent[];
  budgetOf: (id: string) => AgentBudget | undefined;
  economy: Economy | null;
  depth: number;
  onChanged: () => void;
  onHireUnder: (managerId: string | null) => void;
  models?: Model[];
}) {
  return (
    <div className={cn(depth > 0 && "ml-5 border-l border-border pl-4")}>
      {nodes.map((agent) => (
        <div key={agent.id} className="mt-2">
          <Node
            agent={agent}
            agents={agents}
            budget={budgetOf(agent.id)}
            economy={economy}
            onChanged={onChanged}
            onHireUnder={onHireUnder}
            models={models}
          />
          <Tree
            nodes={childrenOf(agent.id)}
            childrenOf={childrenOf}
            agents={agents}
            budgetOf={budgetOf}
            economy={economy}
            depth={depth + 1}
            onChanged={onChanged}
            onHireUnder={onHireUnder}
            models={models}
          />
        </div>
      ))}
    </div>
  );
}

function Node({
  agent,
  agents,
  budget,
  economy,
  onChanged,
  onHireUnder,
  models = [],
}: {
  agent: Agent;
  agents: Agent[];
  budget: AgentBudget | undefined;
  economy: Economy | null;
  onChanged: () => void;
  onHireUnder: (managerId: string | null) => void;
  models?: Model[];
}) {
  const t = useT();
  const [editing, setEditing] = useState(false);
  const Icon = FUNCTION_ICONS[agent.archetype] ?? FALLBACK_ICON;
  const paused = agent.status === "paused";

  // Valid managers = anyone except self (server also rejects cycles).
  const managerOptions = agents.filter((a) => a.id !== agent.id);

  return (
    <motion.div
      layout
      initial={{ opacity: 0, y: 4 }}
      animate={{ opacity: 1, y: 0 }}
      className={cn(
        "group rounded-lg border border-border bg-card p-3 transition hover:border-primary/40",
        paused && "opacity-70",
      )}
    >
      <div className="flex items-center gap-3">
        <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-md bg-primary/10 text-primary">
          <Icon className="h-4 w-4" />
        </span>
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <span className="font-medium">{agent.name}</span>
            {agent.title && <span className="text-sm text-muted-foreground">· {agent.title}</span>}
            {paused && (
              <Badge tone="var(--color-status-cancelled)">
                <Pause className="h-3 w-3" />
                {t("org.paused")}
              </Badge>
            )}
            {agent.requires_approval && (
              <Badge tone="var(--color-status-in_review)">
                <ShieldCheck className="h-3 w-3" />
                {t("org.approvalBadge")}
              </Badge>
            )}
          </div>
          <p className="text-xs text-muted-foreground">
            {agent.archetype} · {t(`autonomy.${agent.traits.autonomy}`)}
            {agent.traits.model && (
              <> · {models.find((m) => m.id === agent.traits.model)?.display_name ?? agent.traits.model}</>
            )}
            {agent.traits.reasoning_effort && (
              <> · {t(`effort.${agent.traits.reasoning_effort}`)}</>
            )}
            {(agent.traits.tools?.length ?? 0) > 0 && (
              <> · {t("org.holds", { tools: (agent.traits.tools ?? []).join(", ") })}</>
            )}
          </p>
        </div>
        <div className="flex items-center gap-1 opacity-0 transition group-hover:opacity-100">
          <Button
            size="icon"
            variant="ghost"
            onClick={() => setEditing((v) => !v)}
            title={t("org.edit")}
          >
            <Pencil className="h-4 w-4" />
          </Button>
          <Button
            size="icon"
            variant="ghost"
            onClick={() => onHireUnder(agent.id)}
            title={t("org.hireReport")}
          >
            <UserPlus className="h-4 w-4" />
          </Button>
        </div>
      </div>

      {budget && budget.budget_cents > 0 && <BudgetBar budget={budget} economy={economy} />}

      {editing && (
        <EditRow
          agent={agent}
          managerOptions={managerOptions}
          models={models}
          onDone={() => setEditing(false)}
          onChanged={onChanged}
        />
      )}
    </motion.div>
  );
}

/**
 * Month-to-date spend (+ in-flight reservation) against the cap — and how much
 * of it is left, which is the number a person actually steers by.
 *
 * What it says depends on how the work is paid for (ADR-0030). Under an API key
 * these are charges and the cap is a ceiling in money. Under a subscription they
 * are equivalents nobody will be billed for, so the amounts wear a `≈` and the
 * remaining percentage is of *Overmind's own cap* — never of the plan, whose
 * quota is not visible from here. Presenting one as the other would be the lie
 * this milestone exists to avoid.
 */
function BudgetBar({ budget, economy }: { budget: AgentBudget; economy: Economy | null }) {
  const t = useT();
  const { formatCents } = useFormats();
  const used = budget.spent_cents + budget.reserved_cents;
  const pct = Math.min(100, (used / budget.budget_cents) * 100);
  const left = Math.max(0, 100 - Math.round(pct));
  const tone =
    pct >= 100
      ? "var(--color-status-blocked)"
      : pct >= 80
        ? "var(--color-status-in_review)"
        : "var(--color-status-done)";
  const equivalent = economy?.kind === "subscription";
  const amounts = t(equivalent ? "economy.approxOfCap" : "economy.ofCap", {
    used: formatCents(used),
    cap: formatCents(budget.budget_cents),
  });
  const est = budget.estimates;
  return (
    <div className="mt-2.5">
      <div className="flex items-center gap-2" title={amounts}>
        <div className="h-1.5 flex-1 overflow-hidden rounded-full bg-muted">
          <div
            className="h-full rounded-full transition-all"
            style={{ width: `${pct}%`, background: tone }}
          />
        </div>
        <span className="mono shrink-0 text-[11px] text-muted-foreground">
          {t("economy.left", { pct: left })}
        </span>
      </div>
      {/* What the next run will reserve, priced from this agent's own ledger
          (M26) -- and, in the tooltip, on how much history it rests. */}
      {est && (
        <p
          className="mt-1 text-[11px] text-muted-foreground/80"
          title={t("economy.nextRunFrom", { task: est.task.samples, turn: est.turn.samples })}
        >
          {t("economy.nextRun", {
            task: formatCents(est.task.cents),
            turn: formatCents(est.turn.cents),
          })}
        </p>
      )}
    </div>
  );
}

/**
 * Said once, above the chart, rather than on every agent card.
 *
 * The meaning of a cap is a property of the whole server, so repeating it beside
 * each bar would be noise — and leaving it out entirely is how a number gets
 * read as a promise nobody made.
 *
 * It is also where who pays is *changed*, in both directions (3 Sep 2026). The
 * notices at the top of the page are for the states where something is wrong;
 * a person who simply prefers their subscription is not in an error state, and
 * used to have nowhere to say so — a key with no login behind it satisfied
 * neither notice's condition, so Overmind billed the key in silence. The way
 * back lived here already; the way forward belongs beside it.
 */
function EconomyNote({
  economy,
  payWith,
  onPayerChanged,
  planWindows,
}: {
  economy: Economy | null;
  payWith: PayWith;
  onPayerChanged: () => void;
  planWindows: Record<string, PlanWindow>;
}) {
  const t = useT();
  const [undoing, setUndoing] = useState(false);

  if (!economy) return null;
  const undo = async () => {
    setUndoing(true);
    try {
      await api.payWith("detected");
    } finally {
      setUndoing(false);
      onPayerChanged();
    }
  };  const what =
    economy.kind === "key"
      ? t("economy.key")
      : economy.kind === "subscription"
        ? economy.plan
          ? t("economy.subscriptionWithPlan", { plan: economy.plan })
          : t("economy.subscription")
        : t("economy.unknown");
  const means =
    economy.kind === "key"
      ? t("economy.keyMeaning")
      : economy.kind === "subscription"
        ? t("economy.subscriptionMeaning")
        : t("economy.unknownMeaning");
  return (
    <div className="mb-2.5 space-y-1">
      <p className="text-[11px] text-muted-foreground">
        <span className="font-medium">{what}</span> · {means}
      </p>
      {economy.kind === "subscription" && <PlanLifeline windows={planWindows} />}
      {payWith === "plan" && (
        // The choice is named where the money is read, with its undo: a
        // setting that can be made from the product is undone from it too.
        <p className="text-[11px] text-muted-foreground">
          {t("economy.payerPlanChosen")}{" "}
          <button
            type="button"
            className="underline underline-offset-2 hover:text-foreground disabled:opacity-50"
            onClick={undo}
            disabled={undoing}
          >
            {t("economy.backToKey")}
          </button>
        </p>
      )}
      {economy.kind === "key" && (
        <div className="space-y-1">
          {economy.overrides_login ? (
            // Nothing is broken here, which is exactly why it goes unnoticed:
            // the work runs, the plan sits unused, and the bill arrives later.
            // The CLI warns in a log line; a log line is not being told.
            <p className="text-[11px] text-[var(--color-status-in_review)]">
              <span className="font-medium">{t("economy.keyOverridesLogin")}</span>{" "}
              {t("economy.keyOverridesLoginFix")}
            </p>
          ) : (
            <p className="text-[11px] text-muted-foreground">{t("economy.keyCanUsePlan")}</p>
          )}
          <p className="text-[11px] text-muted-foreground">
            <button
              type="button"
              className="underline underline-offset-2 hover:text-foreground"
              onClick={() => openAccountsDialog("anthropic")}
            >
              {t("economy.manageAccounts")}
            </button>
          </p>
        </div>
      )}
    </div>
  );
}

/**
 * The plan's own life-line: **both** windows, side by side (ADR-0030).
 *
 * A plan limits on two clocks at once — five hours and seven days — and they
 * run out at different moments, so collapsing them into "the plan" hides the
 * thing you are about to hit. Each is learned separately, because a run reports
 * whichever is governing it right then; one nobody has reported yet says so
 * rather than borrowing the other's state.
 *
 * No percentage, and that is not an oversight: `used_percentage` exists only in
 * the status line, which a headless run never invokes. What a run does report is
 * the window, when it resets, and whether we are still allowed inside it —
 * which is what a person waiting on it is actually asking.
 */
function PlanLifeline({ windows }: { windows: Record<string, PlanWindow> }) {
  const t = useT();
  const { timeUntil } = useFormats();
  const name = (w: string) =>
    w === "five_hour"
      ? t("economy.windowFiveHour")
      : w === "seven_day"
        ? t("economy.windowSevenDay")
        : t("economy.windowOther");
  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-[11px]">
      <span className="text-muted-foreground">{t("economy.planLifeline")}</span>
      {PLAN_WINDOWS.map((key) => {
        const w = windows[key];
        if (!w) {
          return (
            <span key={key} className="text-muted-foreground/60">
              {name(key)} · {t("economy.windowUnreported")}
            </span>
          );
        }
        const tone =
          w.health === "exhausted"
            ? "font-medium text-[var(--color-status-blocked)]"
            : w.health === "warning"
              ? "text-[var(--color-status-in_review)]"
              : "text-muted-foreground";
        const state =
          w.health === "exhausted"
            ? t("economy.planExhausted")
            : w.health === "warning"
              ? t("economy.planWarning")
              : t("economy.planAllowed");
        return (
          <span key={key} className={tone}>
            <span className="font-medium">{name(key)}</span> · {state} ·{" "}
            {t("economy.windowResets", { when: timeUntil(w.resets_at) })}
          </span>
        );
      })}
    </div>
  );
}

function EditRow({
  agent,
  managerOptions,
  models = [],
  onDone,
  onChanged,
}: {
  agent: Agent;
  managerOptions: Agent[];
  models?: Model[];
  onDone: () => void;
  onChanged: () => void;
}) {
  const t = useT();
  const [title, setTitle] = useState(agent.title ?? "");
  const [manager, setManager] = useState(agent.reports_to ?? "");
  // The monthly cap, editable where the money is read (ADR-0012). The
  // budget-exhausted notice says "raise its cap" — this is the control it
  // pointed at, missing until the first agent actually hit its cap.
  const [budget, setBudget] = useState(String(agent.traits.monthly_budget_cents / 100));

  const currentModel = models.find((m) => m.id === agent.traits.model);
  const initialProvider =
    currentModel?.provider ??
    (agent.traits.model?.startsWith("gemini")
      ? "google"
      : agent.traits.model?.startsWith("gpt") || agent.traits.model?.startsWith("o")
        ? "openai"
        : "anthropic");
  const [provider, setProvider] = useState<string>(initialProvider);
  const [selectedModel, setSelectedModel] = useState<string>(agent.traits.model ?? "");
  const [effort, setEffort] = useState<ReasoningEffort>(agent.traits.reasoning_effort ?? "medium");

  const PROVIDER_OPTIONS = [
    { id: "anthropic", label: "Anthropic" },
    { id: "openai", label: "OpenAI" },
    { id: "google", label: "Google" },
  ] as const;

  const handleProviderChange = (newProvider: string) => {
    setProvider(newProvider);
    const available = models.filter((m) => m.provider === newProvider);
    if (available.length > 0 && !available.some((m) => m.id === selectedModel)) {
      setSelectedModel(available[0].id);
    }
  };

  const modelsForProvider = models.filter((m) => m.provider === provider);

  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Tools (ADR-0036): what the operator declared, granted to this agent after
  // the fact — the CEO hires the team, the person hands Blender to the one
  // modeler. Absent when nothing is declared, like in the hire dialog.
  const [registry, setRegistry] = useState<Tool[]>([]);
  const [held, setHeld] = useState<string[]>(agent.traits.tools ?? []);
  const [toolsNote, setToolsNote] = useState<string | null>(null);
  useEffect(() => {
    api
      .listTools()
      .then(setRegistry)
      .catch(() => setRegistry([]));
  }, []);
  const toggleTool = async (name: string) => {
    const next = held.includes(name) ? held.filter((x) => x !== name) : [...held, name];
    setToolsNote(null);
    setBusy(true);
    setError(null);
    try {
      const r = await api.setAgentTools(agent.id, next);
      setHeld(r.traits.tools ?? next);
      setToolsNote(t("org.toolsSaved"));
      onChanged();
    } catch (e) {
      setError(e instanceof Error ? e.message : t("common.failed"));
    } finally {
      setBusy(false);
    }
  };

  // Run a governance action, then refresh; keeps the panel open so several
  // actions can be taken in a row.
  const run = async (p: Promise<unknown>) => {
    setBusy(true);
    setError(null);
    try {
      const res = await p;
      onChanged();
      return res;
    } catch (e) {
      setError(e instanceof Error ? e.message : t("common.failed"));
      throw e;
    } finally {
      setBusy(false);
    }
  };

  const save = async () => {
    try {
      const cents = Math.round(parseFloat(budget.replace(",", ".")) * 100);
      if (
        Number.isFinite(cents) &&
        cents >= 0 &&
        cents !== agent.traits.monthly_budget_cents
      ) {
        await run(api.setAgentBudget(agent.id, cents));
      }
      const modelChanged = selectedModel && selectedModel !== agent.traits.model;
      const effortChanged = effort && effort !== (agent.traits.reasoning_effort ?? "medium");
      if (modelChanged || effortChanged) {
        await run(
          api.patchAgentTraits(agent.id, {
            model: selectedModel,
            reasoning_effort: effort,
          }),
        );
      }
      await run(
        api.reassignAgent(agent.id, {
          reports_to: manager === "" ? null : manager,
          title,
        }),
      );
      onDone();
    } catch {
      /* Keep panel open if validation or network error occurred */
    }
  };

  return (
    <motion.div
      initial={{ opacity: 0, height: 0 }}
      animate={{ opacity: 1, height: "auto" }}
      className="mt-3 flex flex-col gap-2 border-t border-border pt-3"
    >
      <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
        <label className="flex flex-col gap-1 text-xs text-muted-foreground">
          {t("org.title")}
          <Input
            value={title}
            onChange={(e) => setTitle(e.target.value)}
            placeholder={t("org.titlePlaceholder")}
            className="h-9"
          />
        </label>
        <label className="flex flex-col gap-1 text-xs text-muted-foreground">
          {t("org.monthlyCap")}
          <Input
            value={budget}
            onChange={(e) => setBudget(e.target.value)}
            inputMode="decimal"
            className="h-9"
          />
        </label>
        <label className="flex flex-col gap-1 text-xs text-muted-foreground">
          {t("org.reportsTo")}
          <select
            value={manager}
            onChange={(e) => setManager(e.target.value)}
            className="h-9 rounded-md border border-input bg-background px-2.5 text-sm text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          >
            <option value="">{t("org.youOwner")}</option>
            {managerOptions.map((m) => (
              <option key={m.id} value={m.id}>
                {m.name}
              </option>
            ))}
          </select>
        </label>
        <label className="flex flex-col gap-1 text-xs text-muted-foreground">
          {t("org.providerFamily")}
          <select
            value={provider}
            onChange={(e) => handleProviderChange(e.target.value)}
            className="h-9 rounded-md border border-input bg-background px-2.5 text-sm text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          >
            {PROVIDER_OPTIONS.map((p) => (
              <option key={p.id} value={p.id}>
                {p.label}
              </option>
            ))}
          </select>
        </label>
        <label className="flex flex-col gap-1 text-xs text-muted-foreground">
          {t("org.model")}
          <select
            value={selectedModel}
            onChange={(e) => setSelectedModel(e.target.value)}
            className="h-9 rounded-md border border-input bg-background px-2.5 text-sm text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          >
            {modelsForProvider.map((m) => (
              <option key={m.id} value={m.id}>
                {m.display_name} ({m.id})
              </option>
            ))}
          </select>
        </label>
        <label className="flex flex-col gap-1 text-xs text-muted-foreground">
          {t("org.effort")}
          <select
            value={effort}
            onChange={(e) => setEffort(e.target.value as ReasoningEffort)}
            className="h-9 rounded-md border border-input bg-background px-2.5 text-sm text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          >
            <option value="low">{t("effort.low")}</option>
            <option value="medium">{t("effort.medium")}</option>
            <option value="high">{t("effort.high")}</option>
            <option value="max">{t("effort.max")}</option>
          </select>
        </label>
      </div>
      {registry.length > 0 && (
        <div className="flex flex-col gap-1 text-xs text-muted-foreground">
          <span>
            {t("org.tools")}
            <span className="ml-1.5 text-[11px] text-muted-foreground/70">{t("org.toolsHint")}</span>
          </span>
          <div className="flex flex-wrap items-center gap-2">
            {registry.map((tool) => (
              <Chip
                key={tool.name}
                active={held.includes(tool.name)}
                onClick={() => !busy && toggleTool(tool.name)}
              >
                <span title={tool.description ?? tool.command}>{tool.name}</span>
              </Chip>
            ))}
            {toolsNote && <span className="text-[11px] text-primary">{toolsNote}</span>}
          </div>
        </div>
      )}
      {error && <p className="text-xs text-destructive">{error}</p>}

      {/* Governance actions */}
      <div className="flex flex-wrap items-center gap-2 border-t border-border pt-3">
        <span className="text-xs font-medium text-muted-foreground">{t("org.governance")}</span>
        <Button
          size="sm"
          variant="outline"
          disabled={busy}
          onClick={() =>
            run(agent.status === "paused" ? api.resumeAgent(agent.id) : api.pauseAgent(agent.id)).catch(() => {})
          }
        >
          {agent.status === "paused" ? (
            <>
              <Play className="h-4 w-4" /> {t("org.resume")}
            </>
          ) : (
            <>
              <Pause className="h-4 w-4" /> {t("org.pause")}
            </>
          )}
        </Button>
        <Button
          size="sm"
          variant="outline"
          disabled={busy}
          onClick={() => run(api.setApprovalGate(agent.id, !agent.requires_approval)).catch(() => {})}
        >
          <ShieldCheck className="h-4 w-4" />
          {agent.requires_approval ? t("org.dropApproval") : t("org.requireApproval")}
        </Button>
        <Button
          size="sm"
          variant="destructive"
          disabled={busy}
          onClick={() => {
            if (confirm(t("org.terminateConfirm", { name: agent.name })))
              run(api.terminateAgent(agent.id)).catch(() => {});
          }}
        >
          <Ban className="h-4 w-4" />
          {t("org.terminate")}
        </Button>
      </div>

      <div className="flex justify-end gap-2">
        <Button size="sm" variant="ghost" onClick={onDone}>
          <X className="h-4 w-4" />
          {t("common.cancel")}
        </Button>
        <Button size="sm" variant="primary" onClick={save} disabled={busy}>
          <Check className="h-4 w-4" />
          {t("org.saveEdits")}
        </Button>
      </div>
    </motion.div>
  );
}
