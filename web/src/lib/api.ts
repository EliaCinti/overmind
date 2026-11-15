// Typed client for the Overmind API (served under /api). One function per
// endpoint; every request body/response is typed so the UI can't drift from
// the server contract.

export type Autonomy = "propose_only" | "act_with_approval" | "act_within_budget";
export type ReviewStrictness = "lenient" | "standard" | "strict";

export type TaskStatus =
  "backlog" | "todo" | "in_progress" | "in_review" | "blocked" | "stalled" | "done" | "cancelled";

export type TaskPriority = "low" | "medium" | "high" | "urgent";
export type ReasoningEffort = "low" | "medium" | "high" | "max";

export interface AgentTraits {
  focus_areas: string[];
  permissions: string[];
  autonomy: Autonomy;
  review_strictness: ReviewStrictness;
  monthly_budget_cents: number;
  model: string;
  /** Characterized to work with visual material (ADR-0021). */
  multimodal: boolean;
  /** The tools this agent holds, by name from the operator's registry (ADR-0036).
   *  Absent on agents hired before it existed. */
  tools?: string[];
  /** Reasoning effort level for reasoning models. */
  reasoning_effort?: ReasoningEffort;
}

/** The *function* an agent performs (ADR-0021). */
export interface Archetype {
  id: string;
  slug: string;
  name: string;
  description: string;
  default_traits: AgentTraits;
}

/** The *field* it performs it in — the second axis (ADR-0021). */
export interface Domain {
  id: string;
  slug: string;
  name: string;
  description: string;
  traits_patch: {
    focus_areas: string[];
    permissions: string[];
    multimodal: boolean;
    context: string;
  };
}

/**
 * A model an agent may run on. The dialog used to offer three hand-written
 * strings that were not model identifiers at all; it now reads the server's
 * catalog, which is the only thing that knows what we actually ship.
 */
export interface Model {
  id: string;
  display_name: string;
  provider: "anthropic" | "openai" | "google" | string;
  vision: boolean;
}

/** A tool the operator declared and an agent may be granted (ADR-0036):
 *  an MCP server by name, with the command it runs and a one-line description. */
export interface Tool {
  name: string;
  command: string;
  description: string | null;
  /** Fits one hand at a time: the server refuses a second holder. */
  exclusive: boolean;
}

export type LanguageCode = "en" | "it";

/**
 * A credential this company issued to something outside Overmind — an editor
 * session, a script (ADR-0028). Never carries the secret: that is shown once,
 * when it is created, and never again.
 */
export interface CompanyToken {
  id: string;
  label: string;
  created_at: string;
  /** `null` until something uses it — which is how you tell a live connection
   *  from one you set up and forgot. */
  last_used_at: string | null;
  /** Withdrawn. The row stays so the audit events naming it still point at
   *  something. */
  revoked_at: string | null;
}

/** The one response that carries the secret. */
export interface IssuedToken {
  id: string;
  label: string;
  token: string;
  created_at: string;
}

/** Someone inside a company (M25). `role` is the instance role, not a
 *  per-company one -- there are none (ADR-0033). */
export interface Member {
  id: string;
  name: string;
  role: "owner" | "member";
  added_at: string;
}

export interface Company {
  id: string;
  name: string;
  /** The language the company works in — UI *and* what the agents write (M16). */
  language: LanguageCode;
  created_at: string;
  /** Whether this company's brain is switched on (ADR-0024). Off is the
   *  no-provider path: agents work, they just stop remembering. */
  brain_enabled: boolean;
}

export interface Agent {
  id: string;
  name: string;
  archetype: string;
  /** `null` for agents hired before ADR-0021. */
  domain: string | null;
  traits: AgentTraits;
  custom_brief: string | null;
  title: string | null;
  reports_to: string | null;
  requires_approval: boolean;
  status: string;
}

export interface Approval {
  id: string;
  type: string;
  status: "pending" | "approved" | "rejected";
  summary: string;
  decision_note: string | null;
  created_at: string;
  decided_at: string | null;
  /** Who decided, by name -- read off the audit chain (M25). Null while pending. */
  decided_by: string | null;
}

/** What the next run will reserve, and how much history it rests on (M26).
 *  `samples` below three means the flat default is standing in. */
export interface Estimate {
  cents: number;
  samples: number;
}

export interface AgentBudget {
  agent_id: string;
  name: string;
  budget_cents: number;
  spent_cents: number;
  reserved_cents: number;
  estimates?: { task: Estimate; turn: Estimate };
}

/** How the company reaches you (ADR-0020). Actionable when `approval_id` is set. */
export interface Notification {
  id: string;
  kind: string;
  /** Server-composed English. The fallback when `params` is absent (M16). */
  title: string;
  body: string;
  /** The values the sentence is made of, so we can word it in any language. */
  params: Record<string, string | number | null> | null;
  agent_id: string | null;
  subject_type: string | null;
  subject_id: string | null;
  approval_id: string | null;
  read_at: string | null;
  created_at: string;
}

/** The main surfaces of the app. */
export type View = "chat" | "board" | "meetings" | "org" | "memory";

/**
 * Why a memory page is empty (ADR-0025). Four situations that render
 * identically if you only check `items.length`, and that ask different things
 * of the reader: configure a provider, switch the brain back on, do some work,
 * or accept that this provider cannot be listed.
 */
export type MemoryState = "ok" | "no_provider" | "brain_off" | "not_browsable";

/** One row of what the organization remembers. Every field is optional
 *  because the provider contract is generic — we render what we recognize. */
export interface MemoryItem {
  id: string | null;
  title: string | null;
  content: string | null;
  category: string | null;
  project: string | null;
  created_at: string | null;
  /** The task or meeting that produced it, when Overmind recorded one. */
  subject: { type: "task" | "meeting"; id: string; title: string } | null;
}

export interface MemoryPage {
  state: MemoryState;
  items: MemoryItem[];
}

export type MeetingStatus = "requested" | "open" | "decided" | "declined" | "failed"
  /** Out of budget mid-deliberation; waiting to be resumed (ADR-0022). */
  | "paused"
  /** A participant dropped it mid-session (its decline_note says who and why). */
  | "dropped";

/** A meeting an agent asked for (or you convened). */
export interface Meeting {
  id: string;
  topic: string;
  reason: string;
  convener_agent_id: string | null;
  convener_name: string | null;
  turn_cap: number;
  status: MeetingStatus;
  decision: string | null;
  /** Why the room is waiting, when it is (ADR-0022). */
  paused_note?: string | null;
  approval_id: string | null;
  created_at: string;
  decided_at: string | null;
  /** The human who let it convene, or who declined it (M25). */
  decided_by?: string | null;
}

export interface MeetingTurn {
  id: string;
  agent_id: string;
  agent_name: string;
  ordinal: number;
  content: string;
  created_at: string;
}

export interface MeetingDetail {
  meeting: Meeting & { company_id: string };
  participants: { id: string; name: string; title: string | null }[];
  turns: MeetingTurn[];
}

export type OrgProposalStatus = "proposed" | "accepted" | "rejected";

/** One hire the CEO suggests. `reports_to` is another member's *name*. */
export interface OrgProposalMember {
  id: string;
  position: number;
  name: string;
  archetype: string;
  domain: string | null;
  title: string | null;
  reports_to: string | null;
  brief: string | null;
  rationale: string | null;
  excluded: boolean;
  hired_agent_id: string | null;
}

/** A team the CEO drew up (M15). Nobody is hired until you accept. */
export interface OrgProposal {
  id: string;
  summary: string;
  proposed_by_name: string | null;
  status: OrgProposalStatus;
  decline_note: string | null;
  approval_id: string | null;
  created_at: string;
  decided_at: string | null;
  members: OrgProposalMember[];
}

export interface Project {
  id: string;
  title: string;
  created_at: string;
}

export interface Workspace {
  id: string;
  name: string;
  cwd: string;
  default_ref: string | null;
  is_primary: boolean;
}

export interface ProjectDetail {
  id: string;
  title: string;
  created_at: string;
  goals: { id: string; title: string }[];
  workspaces: { id: string; name: string; cwd: string; is_primary: boolean }[];
}

export type ExecutionKind = "code" | "knowledge";

export interface Task {
  id: string;
  goal_id: string | null;
  title: string;
  status: TaskStatus;
  priority: TaskPriority;
  assignee_agent_id: string | null;
  execution_kind: ExecutionKind;
  updated_at: string;
  /** Why the loop stopped it (ADR-0050), present only while `stalled`. */
  stall?: TaskStall | null;
}

/** The `task.stalled` packet: the same failure reached the attempts cap, or
 *  the same refused start reached the repetition tolerance (`refused`). */
export interface TaskStall {
  cause: "timed_out" | "infra" | "agent_failure" | "empty_handed" | "refused";
  attempts: number;
  cap: number;
  reason: string;
  sessions: string[];
  /** Only for `refused`: why the start was refused, as data
   *  (`invalid`, `conflict`, `remediable:<kind>`). */
  refusal?: string;
  /** Only for `refused`: the agent that was refused. */
  agent_id?: string;
  /** Only for `refused`: what would unblock it. */
  remedies?: { kind: string; agent_id?: string }[];
}

/** A knowledge run's deliverable (ADR-0017): a document, table, or research note. */
export interface Artifact {
  id: string;
  session_id: string;
  kind: string;
  /** Path relative to the run's deliverable root — `research/sources.csv`. */
  title: string;
  mime: string;
  /** Inline text, when the artifact is text and small enough to preview. */
  content: string | null;
  /** Whether bytes can be fetched from `artifactUrl` (M17). */
  downloadable: boolean;
  size_bytes: number;
  relative_path: string | null;
  created_at: string;
}

/** A turn in the CEO conversation (M12 / ADR-0018). */
/**
 * `system` is Overmind's own voice; `escalation` is an agent's, routed to the
 * leader's thread. They are separate roles on purpose — an agent that can write
 * a `system` message can tell you the system said something it did not
 * (ADR-0023, M10 slice 4).
 */
export type MessageRole = "user" | "ceo" | "system" | "escalation";

/** A file/image attached to a message. */
export interface Attachment {
  id: string;
  filename: string;
  mime: string;
  size_bytes: number;
}

export interface Message {
  id: string;
  role: MessageRole;
  content: string;
  created_at: string;
  attachments?: Attachment[];
}

export interface Conversation {
  id: string;
  agent_id: string;
  title: string;
  created_at: string;
}

/** What a run is doing right now (ADR-0039): a tool in use, or a first line
 *  of what the agent is saying. Structured — the interface words it. */
export type Activity =
  | { kind: "tool"; tool: string; server?: string }
  | { kind: "text"; preview: string }
  /** The reply as it streams: readable text so far, plan syntax stripped. */
  | { kind: "draft"; text: string };

export interface Session {
  id: string;
  task_id: string;
  agent_id: string;
  status: string;
  /** Present while running, when the agent narrated (ADR-0039). */
  activity?: Activity | null;
  branch: string;
  workspace_path: string;
  base_sha: string | null;
  output: string | null;
  /** The agent's own words, unwrapped from the adapter's envelope. */
  said: string | null;
  exit_code: number | null;
  last_error: string | null;
  cost_cents: number;
  created_at: string;
  started_at: string | null;
  finished_at: string | null;
}

export interface TaskSessionRef {
  id: string;
  agent_id: string;
  status: string;
  exit_code: number | null;
  last_error: string | null;
  created_at: string;
}

export interface AuditEvent {
  seq: number;
  company_id: string | null;
  task_id: string | null;
  kind: string;
  payload: unknown;
  created_at: string;
  hash: string;
  /** The actor resolved to a name, beside the payload the hash covers (M25). */
  actor_name: string | null;
}

/** A machine-readable repair riding on a refusal (ADR-0038 addendum): the
 *  interface offers it as a button; the user approves; Overmind acts. */
export type Remedy =
  | { kind: "grant_multimodal"; agent_id: string }
  | { kind: "connect_account"; provider: string }
  | { kind: string; [key: string]: unknown };

export class ApiError extends Error {
  status: number;
  /** Present when the server knows the repair. */
  remedy?: Remedy;
  constructor(status: number, message: string, remedy?: Remedy) {
    super(message);
    this.status = status;
    this.remedy = remedy;
  }
}

async function req<T>(method: string, path: string, body?: unknown): Promise<T> {
  const res = await fetch(`/api${path}`, {
    method,
    headers: body ? { "content-type": "application/json" } : undefined,
    body: body ? JSON.stringify(body) : undefined,
  });
  if (!res.ok) {
    if (res.status === 401 && !path.startsWith("/auth")) {
      // The door: a session died under the app (M24). One event, one
      // listener, no per-call handling.
      window.dispatchEvent(new Event("overmind:unauthorized"));
    }
    let message = res.statusText;
    let remedy: Remedy | undefined;
    try {
      const data = await res.json();
      if (data?.error) message = data.error;
      if (data?.remedy?.kind) remedy = data.remedy as Remedy;
    } catch {
      // keep statusText
    }
    throw new ApiError(res.status, message, remedy);
  }
  const text = await res.text();
  return (text ? JSON.parse(text) : null) as T;
}

export interface HireAgentBody {
  name: string;
  archetype: string;
  domain?: string | null;
  traits?: Partial<AgentTraits>;
  custom_brief?: string | null;
  title?: string | null;
  reports_to?: string | null;
}

/**
 * How this Overmind pays for the work it does (ADR-0030).
 *
 * A property of the *server*, not of a company: two companies on one machine
 * cannot be paying different ways. `metered` is the one the interface acts on —
 * it is the difference between a cap that is a ceiling in real money and a cap
 * that is an equivalent nobody will ever be charged.
 */
/**
 * Where a subscription stands in the window governing it (ADR-0030).
 *
 * Learned from the adapter's own `rate_limit_event`, so it is as fresh as the
 * last run and absent until one has happened. Never present under an API key,
 * where plan windows do not apply at all.
 */
/** The window names a plan has, in the order they bite. Mirrors `economy::PLAN_WINDOWS`. */
export const PLAN_WINDOWS = ["five_hour", "seven_day"] as const;

export interface PlanWindow {
  /** `five_hour` or `seven_day` — which limit is doing the limiting. */
  window: string;
  /** Unix epoch seconds. */
  resets_at: number;
  health: "allowed" | "warning" | "exhausted";
}

/** Who the person asked to pay (ADR-0037). */
export type PayWith = "plan" | "detected";

export type Economy =
  | {
      kind: "key";
      metered: true;
      /** A claude.ai login exists and the key is winning — the state where
       *  somebody believes their plan is paying and it is not. */
      overrides_login: boolean;
    }
  | { kind: "subscription"; metered: false; plan: string | null }
  | {
      kind: "unknown";
      metered: false;
      reason: string;
      /** Why it is unknown, machine-readable (M22): only `not_signed_in`
       *  carries a remedy the interface should offer; `custom_adapter` is
       *  deliberate and stays quiet. */
      unknown_kind: "not_signed_in" | "custom_adapter" | "unreadable";
    };

/** One archive in the folder (ADR-0044). */
export interface Archive {
  name: string;
  bytes: number;
  created_at: string | null;
}

/** What an export answered. */
export interface ExportedArchive {
  name: string;
  bytes: number;
  scope: string;
  sealed_token: boolean;
}

/** What a restore staged, before the restart that swaps it in. */
export interface StagedRestore {
  scope: string;
  entries: number;
  /** `restored`, `skipped`, or `none` — what became of the sign-in. */
  token: "restored" | "skipped" | "none";
  restarting: boolean;
}

/** How an account pays (ADR-0051). */
export type AccountKind = "subscription" | "key";

/** Where the secret lives. */
export type AccountSource = "stored" | "environment";

/** One account, as anybody but an agent may see it. */
export interface Account {
  id: string;
  provider: string;
  kind: AccountKind;
  source: AccountSource;
  /** What the provider's own probe says the account is, or "unknown". */
  label: string;
  active: boolean;
  /** The last four characters of a key, or null for a subscription. */
  last_four: string | null;
  created_at: string;
}

export type SignInShape = "paste_back" | "key" | "unavailable";

export interface ProviderKindInfo {
  shape: SignInShape;
  reason?: string;
}

export interface ProviderInfo {
  provider: string;
  kinds: {
    subscription: ProviderKindInfo;
    key: ProviderKindInfo;
    [kind: string]: ProviderKindInfo;
  };
}

export interface AccountsResponse {
  accounts: Account[];
  providers: ProviderInfo[];
}

export interface DisconnectAccountResponse {
  disconnected: string;
  /** A subscription's token stays valid until revoked at the provider's site. */
  still_valid_at_provider: boolean;
}

export interface BeginSignInResponse {
  shape: "paste_back" | "key";
}

export type SignInFlowState =
  | "idle"
  | "starting"
  | "url_ready"
  | "exchanging"
  | "code_rejected"
  | "restarting"
  | "done"
  | "failed";

export type SignInStatus =
  | { state: "idle" }
  | { state: "starting"; seconds?: number; tail?: string }
  | { state: "exchanging"; tail?: string }
  | { state: "url_ready"; url: string; tail?: string; rejected?: string | null }
  | { state: "code_rejected"; tail?: string; url?: string | null }
  | { state: "restarting"; tail?: string }
  | { state: "done"; account?: Account; economy?: Economy }
  | { state: "failed"; tail: string };

export type SignInStatusResponse = SignInStatus & {
  provider?: string;
  clock_skew_secs?: number | null;
};

export const api = {
  /** Server identity, and how it pays. */
  /** Backup and restore (M31, ADR-0044): the owner's verbs, both ways. */
  backups: () =>
    req<{ archives: Archive[]; sign_in_travels: boolean }>("GET", "/backups"),
  backupCreate: (passphrase?: string) =>
    req<ExportedArchive>("POST", "/backup", passphrase ? { passphrase } : {}),
  backupDelete: (name: string) =>
    req<{ deleted: string }>("DELETE", `/backup/${encodeURIComponent(name)}`),
  /** A link, not a fetch: the browser saves the file itself. */
  backupHref: (name: string) => `/api/backup/${encodeURIComponent(name)}`,
  /** Hand an archive back to an empty instance. Multipart, because the
   *  archive is a file and the server streams it to disk rather than holding
   *  it in memory. */
  restore: async (archive: File, setup: string, passphrase?: string, skipToken?: boolean) => {
    const form = new FormData();
    // Before the archive, always: the server checks the code as the `archive`
    // field opens, so that a stranger cannot make it write a file the size of
    // somebody's whole instance (ADR-0045).
    form.append("setup", setup);
    if (passphrase) form.append("passphrase", passphrase);
    if (skipToken) form.append("skip_token", "true");
    form.append("archive", archive, archive.name || "overmind.tar.gz");
    const res = await fetch("/api/restore", { method: "POST", body: form });
    if (!res.ok) {
      let message = res.statusText;
      try {
        const data = await res.json();
        if (data?.error) message = data.error;
      } catch {
        // keep statusText
      }
      throw new ApiError(res.status, message);
    }
    return (await res.json()) as StagedRestore;
  },
  /** The door (M24): where it stands, and the three ways through it. */
  authState: () =>
    req<{
      state: "unclaimed" | "locked" | "in";
      name?: string;
      role?: "owner" | "member";
      /** Where this person left off, remembered by the server (M23). */
      last_company_id?: string | null;
    }>("GET", "/auth"),
  /** Tell the server where you are working now, so a fresh browser lands there. */
  authRememberCompany: (companyId: string) =>
    req<unknown>("POST", "/auth/last-company", { company_id: companyId }),
  authSignup: (name: string, password: string, invite?: string) =>
    req<{ state: "in"; name: string; role: "owner" | "member" }>("POST", "/auth/signup", {
      name,
      password,
      invite: invite || undefined,
    }),
  authMintInvite: () => req<{ invite: string; expires_days: number }>("POST", "/auth/invites"),
  /** Who is inside a company, founder first (M25). */
  listMembers: (companyId: string) =>
    req<{ members: Member[] }>("GET", `/companies/${companyId}/members`).then((r) => r.members),
  /** Bring a registered colleague in by name -- any member's verb (ADR-0033). */
  addMember: (companyId: string, name: string) =>
    req<unknown>("POST", `/companies/${companyId}/members`, { name }),
  /**
   * Claim an instance nobody owns yet -- which costs the setup code the server
   * minted at first boot and printed to its log and `<data>/setup-code`
   * (ADR-0045). Until then the door signed the first person up instead, which
   * handed ownership to whoever reached the port first.
   */
  authClaim: (name: string, password: string, setup: string) =>
    req<{ state: "in"; name: string }>("POST", "/auth/claim", { name, password, setup }),
  authLogin: (name: string, password: string) =>
    req<{ state: "in"; name: string }>("POST", "/auth/login", { name, password }),
  authLogout: () => req<{ state: "locked" }>("POST", "/auth/logout"),

  /** The accounts Overmind holds (ADR-0051). Owner-only throughout. */
  listAccounts: () => req<AccountsResponse>("GET", "/accounts"),
  connectAccount: (provider: string, key: string) =>
    req<Account>("POST", "/accounts", { provider, kind: "key", key }),
  activateAccount: (id: string) =>
    req<Account>("POST", `/accounts/${encodeURIComponent(id)}/activate`),
  disconnectAccount: (id: string) =>
    req<DisconnectAccountResponse>("DELETE", `/accounts/${encodeURIComponent(id)}`),

  /** Begin connecting an account in the shape its provider says (ADR-0051). */
  signInBegin: (provider: string, kind: AccountKind) =>
    req<BeginSignInResponse>("POST", "/accounts/sign-in", { provider, kind }),
  signInStatus: () => req<SignInStatusResponse>("GET", "/accounts/sign-in"),
  signInCode: (code: string) =>
    req<void>("POST", "/accounts/sign-in/code", { code }),

  /** The subscription sign-in flow, orchestrated by the server (M23). */
  claudeAuthStart: () => req<void>("POST", "/claude-auth/start"),
  claudeAuthStatus: () =>
    req<
      (
        | { state: "idle" }
        | { state: "starting"; tail?: string }
        | { state: "exchanging"; tail?: string }
        /** `rejected` rides along when this URL replaced one whose code the CLI refused. */
        | { state: "url_ready"; url: string; tail?: string; rejected?: string | null }
        /** The CLI rejected the pasted code and is prompting again. */
        | { state: "code_rejected"; tail?: string; url?: string | null }
        /** An OAuth error made the CLI restart its flow; a fresh URL is coming. */
        | { state: "restarting"; tail?: string }
        | { state: "done"; economy: Economy }
        | { state: "failed"; tail: string }
      ) & {
        /**
         * Seconds this machine's clock differs from the world's (UTC vs UTC —
         * a timezone cannot fake it). Minutes of skew doom every OAuth code
         * before it is pasted; the card says so instead of a mute 400.
         */
        clock_skew_secs?: number | null;
      }
    >("GET", "/claude-auth"),
  claudeAuthCode: (code: string) => req<void>("POST", "/claude-auth/code", { code }),

  /** Let the plan pay, or go back to whatever the probe finds (ADR-0037).
   *  Refused (409) when the key would still pay — it lives outside the
   *  environment Overmind controls — so a choice never disagrees with the bill. */
  payWith: (with_: PayWith) =>
    req<{ economy: Economy; pay_with: PayWith }>("POST", "/economy/pay-with", { with: with_ }),

  health: () =>
    req<{
      status: string;
      version: string;
      economy: Economy;
      /** `plan` when the person chose the plan (ADR-0037), `detected` otherwise. */
      pay_with: PayWith;
      /** Keyed by window name (`five_hour`, `seven_day`); a window nobody has
       *  reported yet is simply absent. */
      plan_windows: Record<string, PlanWindow>;
    }>("GET", "/health"),

  listCompanies: () => req<{ companies: Company[] }>("GET", "/companies").then((r) => r.companies),
  createCompany: (name: string, language: LanguageCode) =>
    req<Company>("POST", "/companies", { name, language }),
  /** Bodyless on purpose: the CSRF belt inspects bodied writes, and the
   *  server wants nothing from us but the id in the path (ADR-0034). */
  deleteCompany: (companyId: string) => req<unknown>("DELETE", `/companies/${companyId}`),
  listTokens: (companyId: string) =>
    req<{ tokens: CompanyToken[] }>("GET", `/companies/${companyId}/tokens`).then((r) => r.tokens),
  createToken: (companyId: string, label: string) =>
    req<IssuedToken>("POST", `/companies/${companyId}/tokens`, { label }),
  revokeToken: (tokenId: string) =>
    req<{ id: string; revoked_at: string }>("POST", `/tokens/${tokenId}/revoke`),

  setCompanyLanguage: (companyId: string, language: LanguageCode) =>
    req<{ id: string; language: LanguageCode }>("POST", `/companies/${companyId}/language`, {
      language,
    }),

  listArchetypes: () =>
    req<{ archetypes: Archetype[] }>("GET", "/archetypes").then((r) => r.archetypes),
  listDomains: () => req<{ domains: Domain[] }>("GET", "/domains").then((r) => r.domains),
  listModels: () => req<{ models: Model[] }>("GET", "/models").then((r) => r.models),
  /** The operator's tool registry (ADR-0036). Empty is the ordinary case. */
  listTools: () => req<{ tools: Tool[] }>("GET", "/tools").then((r) => r.tools),

  listAgents: (companyId: string) =>
    req<{ agents: Agent[] }>("GET", `/companies/${companyId}/agents`).then((r) => r.agents),
  hireAgent: (companyId: string, body: HireAgentBody) =>
    req<Agent>("POST", `/companies/${companyId}/agents`, body),
  /** Raise (or lower) an agent's monthly cap — what unblocks a paused room. */
  setAgentBudget: (agentId: string, monthlyBudgetCents: number) =>
    req<{ id: string; monthly_budget_cents: number }>("POST", `/agents/${agentId}/budget`, {
      monthly_budget_cents: monthlyBudgetCents,
    }),
  resumeMeeting: (companyId: string, meetingId: string) =>
    req<{ id: string }>("POST", `/companies/${companyId}/meetings/${meetingId}/resume`, {}),
  /** The whole hand of an agent already hired (ADR-0036): validated against
   *  the registry, recorded as a config revision, held from the next run on. */
  /** Edit characterization after hire — the hire's own TraitsPatch, validated
   *  and revisioned (ADR-0038 addendum). Also how a remedy is applied. */
  patchAgentTraits: (agentId: string, patch: Partial<AgentTraits>) =>
    req<{ id: string; traits: AgentTraits }>("POST", `/agents/${agentId}/traits`, patch),
  setAgentTools: (agentId: string, tools: string[]) =>
    req<{ id: string; traits: AgentTraits }>("POST", `/agents/${agentId}/tools`, { tools }),
  reassignAgent: (agentId: string, body: { reports_to?: string | null; title?: string }) =>
    req<{ id: string }>("POST", `/agents/${agentId}/reassign`, body),
  pauseAgent: (agentId: string) => req<unknown>("POST", `/agents/${agentId}/pause`),
  resumeAgent: (agentId: string) => req<unknown>("POST", `/agents/${agentId}/resume`),
  terminateAgent: (agentId: string) => req<unknown>("POST", `/agents/${agentId}/terminate`),
  setApprovalGate: (agentId: string, requires_approval: boolean) =>
    req<unknown>("POST", `/agents/${agentId}/approval-gate`, { requires_approval }),

  listApprovals: (companyId: string) =>
    req<{ approvals: Approval[] }>("GET", `/companies/${companyId}/approvals`).then(
      (r) => r.approvals,
    ),
  decideApproval: (approvalId: string, decision: "approve" | "reject", note?: string) =>
    req<{ id: string; status: string }>("POST", `/approvals/${approvalId}/decision`, {
      decision,
      note,
    }),

  listNotifications: (companyId: string) =>
    req<{ notifications: Notification[]; unread: number }>(
      "GET",
      `/companies/${companyId}/notifications`,
    ),
  readNotification: (id: string) => req<unknown>("POST", `/notifications/${id}/read`),
  readAllNotifications: (companyId: string) =>
    req<{ read: number }>("POST", `/companies/${companyId}/notifications/read`),

  listOrgProposals: (companyId: string) =>
    req<{ proposals: OrgProposal[] }>("GET", `/companies/${companyId}/org-proposals`).then(
      (r) => r.proposals,
    ),
  setProposalMemberExcluded: (proposalId: string, memberId: string, excluded: boolean) =>
    req<{ id: string; excluded: boolean }>(
      "POST",
      `/org-proposals/${proposalId}/members/${memberId}`,
      { excluded },
    ),

  listMeetings: (companyId: string) =>
    req<{ meetings: Meeting[] }>("GET", `/companies/${companyId}/meetings`).then((r) => r.meetings),
  getMeeting: (meetingId: string) => req<MeetingDetail>("GET", `/meetings/${meetingId}`),

  budgetSummary: (companyId: string) =>
    req<{ budgets: AgentBudget[]; window_start: string }>(
      "GET",
      `/companies/${companyId}/budget`,
    ).then((r) => r.budgets),

  listProjects: (companyId: string) =>
    req<{ projects: ProjectDetail[] }>("GET", `/companies/${companyId}/projects`).then(
      (r) => r.projects,
    ),
  createProject: (companyId: string, title: string) =>
    req<Project>("POST", `/companies/${companyId}/projects`, { title }),
  createGoal: (projectId: string, title: string) =>
    req<{ id: string }>("POST", `/projects/${projectId}/goals`, { title }),
  createWorkspace: (projectId: string, name: string, cwd: string, default_ref?: string) =>
    req<Workspace>("POST", `/projects/${projectId}/workspaces`, { name, cwd, default_ref }),
  listWorkspaces: (projectId: string) =>
    req<{ workspaces: Workspace[] }>("GET", `/projects/${projectId}/workspaces`).then(
      (r) => r.workspaces,
    ),

  listTasks: (companyId: string) =>
    req<{ tasks: Task[] }>("GET", `/companies/${companyId}/tasks`).then((r) => r.tasks),
  createTask: (
    companyId: string,
    body: {
      title: string;
      description?: string;
      goal_id?: string;
      priority?: TaskPriority;
      execution_kind?: ExecutionKind;
    },
  ) => req<Task>("POST", `/companies/${companyId}/tasks`, body),
  transitionTask: (taskId: string, to: TaskStatus, agent_id?: string) =>
    req<{ id: string; status: TaskStatus }>("POST", `/tasks/${taskId}/transition`, {
      to,
      agent_id,
    }),
  startTask: (taskId: string, agentId: string) =>
    req<{ session_id: string; branch: string; workspace_path: string }>(
      "POST",
      `/tasks/${taskId}/start`,
      { agent_id: agentId },
    ),

  getSession: (id: string) => req<Session>("GET", `/sessions/${id}`),
  getSessionDiff: (id: string) =>
    fetch(`/api/sessions/${id}/diff`).then((r) => (r.ok ? r.text() : "")),
  listTaskSessions: (taskId: string) =>
    req<{ sessions: TaskSessionRef[] }>("GET", `/tasks/${taskId}/sessions`).then((r) => r.sessions),
  listTaskArtifacts: (taskId: string) =>
    req<{ artifacts: Artifact[] }>("GET", `/tasks/${taskId}/artifacts`).then((r) => r.artifacts),

  requestWakeup: (agentId: string, reason?: string) =>
    req<{ id: string }>("POST", `/agents/${agentId}/wakeup`, { reason }),

  auditEvents: (companyId: string) =>
    req<{ events: AuditEvent[] }>("GET", `/audit/events?company_id=${companyId}`).then(
      (r) => r.events,
    ),
  auditVerify: () =>
    req<{ valid: boolean; events_checked: number; first_invalid_seq: number | null }>(
      "GET",
      "/audit/verify",
    ),

  memoryStatus: () => req<{ enabled: boolean; managed: boolean }>("GET", "/memory/status"),

  /** This company's own brain: is there a provider, is it on, where does it
   *  live (ADR-0024). `brain_dir` is null unless brains are managed. */
  brainStatus: (companyId: string) =>
    req<{ provider_configured: boolean; managed: boolean; enabled: boolean; brain_dir: string | null }>(
      "GET",
      `/companies/${companyId}/brain`,
    ),

  setBrainEnabled: (companyId: string, enabled: boolean) =>
    req<{ id: string; enabled: boolean }>("POST", `/companies/${companyId}/brain`, { enabled }),

  /** Browse what the company remembers. A `query` searches by meaning
   *  (`recall`); without one the brain is enumerated (ADR-0025). */
  browseMemory: (companyId: string, kind: "memories" | "decisions", query?: string) =>
    req<MemoryPage>(
      "GET",
      `/companies/${companyId}/memory/${kind}` +
        (query ? `?q=${encodeURIComponent(query)}` : ""),
    ),

  // Conversation with an agent — the CEO is the org leader (ADR-0019).
  getConversation: (companyId: string, agentId: string) =>
    req<{
      conversation: Conversation | null;
      messages: Message[];
      /** A turn is in flight (ADR-0038 addendum): show the dots. */
      answering: boolean;
      /** What the turn is doing right now, when it said (ADR-0039). */
      activity?: Activity | null;
    }>("GET", `/companies/${companyId}/agents/${agentId}/conversation`),
  postMessage: (companyId: string, agentId: string, content: string, attachmentIds?: string[]) =>
    req<{ conversation_id: string }>(
      "POST",
      `/companies/${companyId}/agents/${agentId}/conversation/messages`,
      { content, attachment_ids: attachmentIds ?? [] },
    ),
  clearConversation: (companyId: string, agentId: string) =>
    req<{ cleared: boolean; messages_deleted: number }>(
      "DELETE",
      `/companies/${companyId}/agents/${agentId}/conversation/messages`,
    ),
  /** Upload a file/image to an agent's thread; returns its attachment metadata. */
  uploadAttachment: (companyId: string, agentId: string, file: File): Promise<Attachment> =>
    postFile(`/api/companies/${companyId}/agents/${agentId}/conversation/attachments`, file),

  /** URL that serves an attachment's bytes (for <img> / download links). */
  attachmentUrl: (companyId: string, attachmentId: string) =>
    `/api/companies/${companyId}/conversation/attachments/${attachmentId}`,

  // --- Files on a task (M17): what an agent picking it up will be handed.
  uploadTaskAttachment: (taskId: string, file: File): Promise<Attachment> =>
    postFile(`/api/tasks/${taskId}/attachments`, file),
  listTaskAttachments: (taskId: string) =>
    req<{ attachments: Attachment[] }>("GET", `/tasks/${taskId}/attachments`).then(
      (r) => r.attachments,
    ),
  removeTaskAttachment: (taskId: string, attachmentId: string) =>
    req<unknown>("DELETE", `/tasks/${taskId}/attachments/${attachmentId}`),

  /** URL that serves an artifact's bytes — images render from it, everything
   *  else downloads from it (M17). */
  artifactUrl: (artifactId: string) => `/api/artifacts/${artifactId}/download`,
};

/** Multipart upload of a single file. `fetch` directly: `req` sends JSON. */
function postFile(url: string, file: File): Promise<Attachment> {
  const form = new FormData();
  form.append("file", file);
  return fetch(url, { method: "POST", body: form }).then(async (res) => {
    if (!res.ok) {
      let message = res.statusText;
      try {
        const data = await res.json();
        if (data?.error) message = data.error;
      } catch {
        // keep statusText
      }
      throw new ApiError(res.status, message);
    }
    return (await res.json()) as Attachment;
  });
}
