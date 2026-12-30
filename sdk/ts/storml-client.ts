/**
 * Zero-dependency TypeScript Engine Client for StorML (v0.2).
 *
 * Two drop-in modes sharing the same `StepResult` / `PushResult` contract:
 * 1. `StormlHttpClient` — connects to `storml serve --port 7878` during dev (supports hot-reload).
 * 2. `StormlBundleClient` — runs 100% offline in the browser from compiled `story.ir.json`
 *    (ideal for static builds like Mực Nôm on GitHub Pages).
 */

export type StormlValue = null | boolean | number | string | string[];

export interface RenderedLine {
  speaker_id: string | null;
  speaker_name: string | null;
  speaker_role: string | null;
  text: string;
  attrs: Record<string, string>;
  duration_ms: number;
}

export interface RenderedChoice {
  index: number;
  text: string;
  enabled: boolean;
  lock_reason: string | null;
  once: boolean;
  is_fallback: boolean;
}

export interface RollRecord {
  passive: boolean;
  skill: string;
  skill_label: string;
  dc: number;
  rolls: number[];
  chosen_die: number;
  bonus: number;
  total: number;
  advantage: number;
  outcome: "crit_success" | "success" | "failure" | "crit_failure";
}

export interface RollRequest {
  skill: string;
  skill_label: string;
  dc: number;
  bonus: number;
  advantage: number;
  dice_count: number;
  dice_sides: number;
}

export interface EmittedEvent {
  name: string;
  args: Record<string, StormlValue>;
}

export interface StepResult {
  status: "awaiting_choice" | "awaiting_roll" | "ended";
  node: string;
  lines: RenderedLine[];
  rolls: RollRecord[];
  events: EmittedEvent[];
  state_diff: Record<string, StormlValue>;
  choices: RenderedChoice[];
  pending_roll: RollRequest | null;
}

export interface PushResult {
  triggered: boolean;
  node: string;
  channel: string;
  priority: number;
  interrupt: boolean;
  frames: RenderedLine[];
  rolls: RollRecord[];
  events: EmittedEvent[];
  state_diff: Record<string, StormlValue>;
}

export interface StartOptions {
  session_id?: string;
  entry?: string;
  locale?: string;
  state?: Record<string, StormlValue>;
  game?: Record<string, StormlValue>;
  roll_mode?: "auto" | "manual";
  seed?: number;
}

/**
 * Live HTTP client talking to `storml serve <story-dir> --port 7878`.
 */
export class StormlHttpClient {
  public readonly baseUrl: string;
  private sessionId: string | null = null;
  constructor(baseUrl = "http://127.0.0.1:7878") {
    this.baseUrl = baseUrl;
  }

  private async post<T>(path: string, body: unknown = {}): Promise<T> {
    const res = await fetch(`${this.baseUrl}${path}`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });
    const data = await res.json();
    if (!res.ok) throw new Error(data.error ?? `HTTP ${res.status}`);
    return data as T;
  }

  info() {
    return this.post<Record<string, unknown>>("/api/v1/project/info");
  }

  reload() {
    return this.post<{ reloaded: boolean; nodes: number }>("/api/v1/project/reload");
  }

  async start(opts: StartOptions = {}): Promise<StepResult> {
    const r = await this.post<{ session_id: string; step: StepResult }>("/api/v1/session/start", opts);
    this.sessionId = r.session_id;
    return r.step;
  }

  async choose(choiceIndex: number, game?: Record<string, StormlValue>): Promise<StepResult> {
    const r = await this.post<{ step: StepResult }>("/api/v1/session/choose", {
      session_id: this.requireSession(),
      choice_index: choiceIndex,
      game,
    });
    return r.step;
  }

  async push(node: string, nowMs = Date.now(), game?: Record<string, StormlValue>): Promise<PushResult> {
    const r = await this.post<{ push: PushResult }>("/api/v1/session/push", {
      session_id: this.requireSession(),
      node,
      now_ms: nowMs,
      game,
    });
    return r.push;
  }

  async supplyRoll(rawDie: number): Promise<StepResult> {
    const r = await this.post<{ step: StepResult }>("/api/v1/session/roll", {
      session_id: this.requireSession(),
      raw_die: rawDie,
    });
    return r.step;
  }

  async state(patchState?: Record<string, StormlValue>, patchGame?: Record<string, StormlValue>) {
    return this.post<{ state: Record<string, StormlValue>; game: Record<string, StormlValue> }>(
      "/api/v1/session/state",
      { session_id: this.requireSession(), patch_state: patchState, patch_game: patchGame },
    );
  }

  async undo(): Promise<StepResult> {
    const r = await this.post<{ step: StepResult }>("/api/v1/session/undo", {
      session_id: this.requireSession(),
    });
    return r.step;
  }

  private requireSession(): string {
    if (!this.sessionId) throw new Error("Call start() before interacting with the session.");
    return this.sessionId;
  }
}

/* ---------- Offline Browser Runner for compiled `story.ir.json` ---------- */

export interface LocaleTable {
  name?: string | null;
  characters?: Record<string, { name?: string | null; role?: string | null }>;
  strings?: Record<string, any[]>;
}

export interface CompiledStory {
  ir_version: number;
  name: string;
  locale?: string;
  entry: string | null;
  rules: { dice_count: number; dice_sides: number; crit_success: number; crit_failure: number; lock_display: string };
  characters: Record<string, { name: string; role?: string | null; portrait?: string | null }>;
  skills: Record<string, { label: string; stat?: string | null }>;
  initial_state: Record<string, StormlValue>;
  game_mocks: Record<string, StormlValue>;
  extern_mocks: Record<string, StormlValue>;
  nodes: Record<string, { id: string; entry: boolean; hub: boolean; push: any; body: any[] }>;
  locales?: Record<string, LocaleTable>;
}

/**
 * Runs a compiled `story.ir.json` bundle directly in the browser (no server required).
 * Supports runtime locale switching (`setLocale("en")`) and custom `extern` query callbacks.
 */
export class StormlBundleClient {
  public readonly story: CompiledStory;
  public state: Record<string, StormlValue>;
  public game: Record<string, StormlValue>;
  public locale: string | null = null;
  private queries = new Map<string, (...args: StormlValue[]) => StormlValue>();
  private usedChoices = new Set<string>();
  private usedPush = new Set<string>();
  private pushLastMs = new Map<string, number>();
  private selectPos = new Map<string, number>();
  private stack: { node: string; stmts: any[]; pc: number }[] = [];
  private currentNode = "";
  private pendingChoices: { id: string; choice: any; rendered: RenderedChoice }[] = [];
  private rng = 0xcafebabe;

  constructor(story: CompiledStory, seed = 0xcafebabe) {
    this.story = story;
    this.state = structuredClone(story.initial_state);
    this.game = structuredClone(story.game_mocks);
    this.rng = seed || 0xcafebabe;
  }

  setLocale(locale: string | null) {
    this.locale = locale && locale !== "default" ? locale : null;
  }

  availableLocales(): string[] {
    return Object.keys(this.story.locales ?? {});
  }

  registerQuery(name: string, fn: (...args: StormlValue[]) => StormlValue) {
    this.queries.set(name, fn);
  }

  start(opts: StartOptions = {}): StepResult {
    if (opts.locale !== undefined) this.setLocale(opts.locale);
    if (opts.state) Object.assign(this.state, opts.state);
    if (opts.game) Object.assign(this.game, opts.game);
    const id = opts.entry ?? this.story.entry;
    if (!id || !this.story.nodes[id]) throw new Error(`Entry node "${id}" not found`);
    this.stack = [{ node: id, stmts: this.story.nodes[id].body, pc: 0 }];
    this.currentNode = id;
    this.pendingChoices = [];
    return this.run();
  }

  choose(choiceIndex: number, game?: Record<string, StormlValue>): StepResult {
    if (game) Object.assign(this.game, game);
    const item = this.pendingChoices.find((c) => c.rendered.index === choiceIndex);
    if (!item) throw new Error(`Choice ${choiceIndex} out of range`);
    if (!item.rendered.enabled) throw new Error(item.rendered.lock_reason ?? "Choice locked");
    if (!item.choice.sticky) this.usedChoices.add(item.id);
    this.pendingChoices = [];
    if (item.choice.body?.length) {
      this.stack.push({ node: this.currentNode, stmts: item.choice.body, pc: 0 });
    }
    if (item.choice.divert) this.applyDivert(item.choice.divert);
    return this.run();
  }

  push(nodeId: string, nowMs = Date.now(), game?: Record<string, StormlValue>): PushResult {
    if (game) Object.assign(this.game, game);
    const node = this.story.nodes[nodeId];
    if (!node) throw new Error(`Push node "${nodeId}" not found`);
    const cfg = node.push ?? { channel: "bubble", priority: 0, interrupt: false, cooldown_ms: 0, once: false };
    if ((cfg.once && this.usedPush.has(nodeId)) || (cfg.cooldown_ms > 0 && nowMs - (this.pushLastMs.get(nodeId) ?? -1e9) < cfg.cooldown_ms)) {
      return { triggered: false, node: nodeId, channel: cfg.channel, priority: cfg.priority, interrupt: cfg.interrupt, frames: [], rolls: [], events: [], state_diff: {} };
    }
    const saved = { stack: this.stack, node: this.currentNode, choices: this.pendingChoices };
    this.stack = [{ node: nodeId, stmts: node.body, pc: 0 }];
    this.currentNode = nodeId;
    this.pendingChoices = [];
    const step = this.run();
    this.stack = saved.stack;
    this.currentNode = saved.node;
    this.pendingChoices = saved.choices;
    const triggered = step.lines.length > 0 || step.events.length > 0;
    if (triggered) {
      if (cfg.once) this.usedPush.add(nodeId);
      this.pushLastMs.set(nodeId, nowMs);
    }
    return { triggered, node: nodeId, channel: cfg.channel, priority: cfg.priority, interrupt: cfg.interrupt, frames: step.lines, rolls: step.rolls, events: step.events, state_diff: step.state_diff };
  }

  private run(): StepResult {
    const lines: RenderedLine[] = [];
    const rolls: RollRecord[] = [];
    const events: EmittedEvent[] = [];
    const state_diff: Record<string, StormlValue> = {};
    const collected: { id: string; choice: any; rendered: RenderedChoice }[] = [];

    for (let steps = 0; this.stack.length > 0 && steps < 10_000; steps++) {
      const frame = this.stack[this.stack.length - 1];
      if (frame.pc >= frame.stmts.length) {
        this.stack.pop();
        continue;
      }
      const stmt = frame.stmts[frame.pc++];
      this.currentNode = frame.node;
      const key = Object.keys(stmt)[0];
      const payload = stmt[key];
      if (collected.length > 0 && key !== "choice") {
        frame.pc--;
        break;
      }
      if (key === "line") {
        const segs = (payload.key && this.localizedSegs(payload.key)) || payload.text;
        const text = this.renderSegs(segs);
        const sp = payload.speaker ? this.localizedSpeaker(payload.speaker) : { name: null, role: null };
        const attrs: Record<string, string> = Object.fromEntries(payload.attrs ?? []);
        const waitSec = parseFloat((attrs.wait ?? attrs.duration ?? "").replace(/s$/, ""));
        lines.push({
          speaker_id: payload.speaker ?? null,
          speaker_name: sp.name,
          speaker_role: sp.role,
          text,
          attrs,
          duration_ms: Number.isFinite(waitSec) ? Math.round(waitSec * 1000) : Math.max(1800, text.length * 60),
        });
      } else if (key === "choice") {
        const cid = `${frame.node}:${frame.pc}`;
        if (!payload.sticky && this.usedChoices.has(cid)) continue;
        if (payload.cond && !this.truthy(this.eval(payload.cond))) continue;
        const enabled = payload.require ? this.truthy(this.eval(payload.require)) : true;
        if (!enabled && this.story.rules.lock_display === "hidden") continue;
        const segs = (payload.key && this.localizedSegs(payload.key)) || payload.text;
        const reasonSegs = payload.key && !enabled ? this.localizedSegs(`${payload.key}.reason`) : null;
        collected.push({
          id: cid,
          choice: payload,
          rendered: {
            index: collected.length,
            text: this.renderSegs(segs),
            enabled,
            lock_reason: enabled ? null : (reasonSegs ? this.renderSegs(reasonSegs) : (payload.reason ?? null)),
            once: !payload.sticky,
            is_fallback: Boolean(payload.fallback),
          },
        });
      } else if (key === "divert") {
        this.applyDivert(payload);
      } else if (key === "if") {
        const hit = (payload.branches as [any, any[]][]).find(([c]) => this.truthy(this.eval(c)));
        const body = hit ? hit[1] : payload.otherwise;
        if (body?.length) this.stack.push({ node: frame.node, stmts: body, pc: 0 });
      } else if (key === "set") {
        const val = this.eval(payload.value);
        const next = this.applySet(payload.path, payload.op, val);
        state_diff[payload.path] = next;
      } else if (key === "emit") {
        const args: Record<string, StormlValue> = {};
        (payload.args ?? []).forEach((a: any, i: number) => {
          args[a.name ?? `arg${i}`] = this.eval(a.value);
        });
        events.push({ name: payload.name, args });
      } else if (key === "roll" || key === "passive") {
        const isPassive = key === "passive";
        const rec = this.doRoll(payload, isPassive);
        rolls.push(rec);
        const body = isPassive
          ? (rec.outcome === "success" || rec.outcome === "crit_success" ? payload.success : payload.failure)
          : this.pickRollBranch(payload.branches, rec.outcome);
        if (body?.length) this.stack.push({ node: frame.node, stmts: body, pc: 0 });
      } else if (key === "interject") {
        const best = (payload.cases as any[])
          .filter((w) => this.truthy(this.eval(w.cond)))
          .sort((a, b) => b.priority - a.priority)[0];
        if (best?.body?.length) this.stack.push({ node: frame.node, stmts: best.body, pc: 0 });
      } else if (key === "select") {
        const eligible = (payload.cases as any[]).filter((c) => !c.cond || this.truthy(this.eval(c.cond)));
        let body: any[] | null = null;
        if (!eligible.length) body = payload.default ?? null;
        else if (payload.mode === "priority") body = eligible[0].body;
        else if (payload.mode === "random" || payload.mode === "shuffle") body = eligible[this.nextRand() % eligible.length].body;
        else {
          const skey = `${frame.node}:sel:${frame.pc}`;
          const pos = this.selectPos.get(skey) ?? 0;
          this.selectPos.set(skey, pos + 1);
          const idx = payload.mode === "cycle" ? pos % eligible.length : Math.min(pos, eligible.length - 1);
          body = eligible[idx].body;
        }
        if (body?.length) this.stack.push({ node: frame.node, stmts: body, pc: 0 });
      }
    }

    if (collected.length > 0) {
      this.pendingChoices = collected;
      return { status: "awaiting_choice", node: this.currentNode, lines, rolls, events, state_diff, choices: collected.map((c) => c.rendered), pending_roll: null };
    }
    return { status: "ended", node: this.currentNode, lines, rolls, events, state_diff, choices: [], pending_roll: null };
  }

  private applyDivert(d: any) {
    if (d.target === "end") {
      this.stack = [];
    } else if (d.target === "return") {
      const cur = this.currentNode;
      while (this.stack.length && this.stack[this.stack.length - 1].node === cur) this.stack.pop();
    } else if (d.target?.node) {
      if (!d.call) this.stack = [];
      const n = this.story.nodes[d.target.node];
      if (n) {
        this.currentNode = n.id;
        this.stack.push({ node: n.id, stmts: n.body, pc: 0 });
      }
    }
  }

  private applySet(path: string, op: string, rhs: StormlValue): StormlValue {
    const cur = this.state[path] ?? null;
    let next: StormlValue = rhs;
    if (op === "add") {
      if (Array.isArray(cur) && typeof rhs === "string") next = Array.from(new Set([...cur, rhs]));
      else if (typeof cur === "number" && typeof rhs === "number") next = cur + rhs;
      else if (typeof cur === "string") next = `${cur}${rhs}`;
    } else if (op === "sub") {
      if (Array.isArray(cur) && typeof rhs === "string") next = cur.filter((x) => x !== rhs);
      else if (typeof cur === "number" && typeof rhs === "number") next = cur - rhs;
    }
    this.state[path] = next;
    return next;
  }

  private doRoll(p: any, passive: boolean): RollRecord {
    const dc = Number(this.eval(p.dc) ?? 10);
    const adv = (p.advantage && this.truthy(this.eval(p.advantage)) ? 1 : 0) - (p.disadvantage && this.truthy(this.eval(p.disadvantage)) ? 1 : 0);
    const sk = this.story.skills[p.skill];
    let bonus = p.bonus ? Number(this.eval(p.bonus) ?? 0) : 0;
    if (!p.bonus && sk?.stat) bonus += Number(this.state[`stats.${sk.stat}_mod`] ?? 0);
    const rollOne = () => {
      let s = 0;
      for (let i = 0; i < this.story.rules.dice_count; i++) s += (this.nextRand() % this.story.rules.dice_sides) + 1;
      return s;
    };
    const rolls = adv !== 0 ? [rollOne(), rollOne()] : [rollOne()];
    const chosen = adv > 0 ? Math.max(...rolls) : adv < 0 ? Math.min(...rolls) : rolls[0];
    const outcome = chosen >= this.story.rules.crit_success ? "crit_success" : chosen <= this.story.rules.crit_failure ? "crit_failure" : chosen + bonus >= dc ? "success" : "failure";
    return { passive, skill: p.skill, skill_label: sk?.label ?? p.skill, dc, rolls, chosen_die: chosen, bonus, total: chosen + bonus, advantage: adv, outcome };
  }

  private pickRollBranch(branches: any[], outcome: string): any[] | null {
    const find = (o: string) => branches.find((b) => b.outcome === o)?.body ?? null;
    return find(outcome) ?? (outcome === "crit_success" ? find("success") : outcome === "crit_failure" ? find("failure") : null);
  }

  private localizedSegs(key: string): any[] | null {
    if (!this.locale) return null;
    return this.story.locales?.[this.locale]?.strings?.[key] ?? null;
  }

  private localizedSpeaker(id: string): { name: string | null; role: string | null } {
    const base = this.story.characters[id];
    const loc = this.locale ? this.story.locales?.[this.locale]?.characters?.[id] : undefined;
    return {
      name: loc?.name ?? base?.name ?? id,
      role: loc?.role ?? base?.role ?? null,
    };
  }

  private renderSegs(segs: any[]): string {
    return (segs ?? []).map((s) => ("text" in s ? s.text : String(this.eval(s.expr) ?? ""))).join("");
  }

  private truthy(v: StormlValue): boolean {
    if (Array.isArray(v)) return v.length > 0;
    return Boolean(v);
  }

  private eval(e: any): StormlValue {
    if (!e) return null;
    switch (e.kind) {
      case "lit": return e.value;
      case "path": return e.name.startsWith("game.") ? (this.game[e.name.slice(5)] ?? null) : (this.state[e.name] ?? null);
      case "unary": return e.op === "not" ? !this.truthy(this.eval(e.expr)) : -Number(this.eval(e.expr) ?? 0);
      case "binary": {
        if (e.op === "and") return this.truthy(this.eval(e.lhs)) && this.truthy(this.eval(e.rhs));
        if (e.op === "or") return this.truthy(this.eval(e.lhs)) || this.truthy(this.eval(e.rhs));
        const l = this.eval(e.lhs), r = this.eval(e.rhs);
        switch (e.op) {
          case "eq": return l === r;
          case "ne": return l !== r;
          case "in": return Array.isArray(r) ? r.includes(String(l)) : typeof r === "string" && r.includes(String(l));
          case "lt": return Number(l) < Number(r);
          case "le": return Number(l) <= Number(r);
          case "gt": return Number(l) > Number(r);
          case "ge": return Number(l) >= Number(r);
          case "add": return typeof l === "string" ? `${l}${r}` : Number(l) + Number(r);
          case "sub": return Number(l) - Number(r);
          case "mul": return Number(l) * Number(r);
          case "div": return Number(r) ? Number(l) / Number(r) : 0;
          case "rem": return Number(r) ? Number(l) % Number(r) : 0;
        }
        return null;
      }
      case "call": {
        const args = (e.args ?? []).map((a: any) => this.eval(a));
        if (e.name === "len") return Array.isArray(args[0]) || typeof args[0] === "string" ? args[0].length : 0;
        if (e.name === "has") return Array.isArray(args[0]) && args[0].includes(String(args[1]));
        if (e.name === "min") return Math.min(Number(args[0]), Number(args[1]));
        if (e.name === "max") return Math.max(Number(args[0]), Number(args[1]));
        if (e.name === "ruby") return args[1] != null ? `${args[0]} (${args[1]})` : String(args[0] ?? "");
        const cb = this.queries.get(e.name);
        return cb ? cb(...args) : (this.story.extern_mocks[e.name] ?? null);
      }
      case "list": return (e.items ?? []).map((i: any) => String(this.eval(i)));
      default: return null;
    }
  }

  private nextRand(): number {
    let x = this.rng | 0;
    x ^= x << 13;
    x ^= x >>> 17;
    x ^= x << 5;
    this.rng = x >>> 0;
    return this.rng;
  }
}
