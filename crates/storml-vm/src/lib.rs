//! StorML dialogue runtime (docs/design.md §3, §7):
//! - Modal sessions with sticky (`*`) / once-only (`+`) / `#require` / `@fallback` choices
//! - Active `#roll` (auto PRNG or forced/manual die), `#passive`, `#interject`, `#select`
//! - Two-way `state.*` (returning `state_diff`), read-only `game.*` context, `extern fn` mocks
//! - `=>` subroutine calls + `-> RETURN`, undo history, and non-blocking `trigger_push` for `@bubble`/`@push`

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use storml_ir::Story;
use storml_syntax::{
    BinOp, Choice, Divert, Expr, Outcome, Roll, Seg, SelectMode, SetOp, Stmt, Target, UnOp, Value,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RollMode {
    Auto,
    Manual,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RenderedLine {
    pub speaker_id: Option<String>,
    pub speaker_name: Option<String>,
    pub speaker_role: Option<String>,
    pub text: String,
    pub attrs: BTreeMap<String, String>,
    pub duration_ms: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RenderedChoice {
    pub index: usize,
    pub text: String,
    pub enabled: bool,
    pub lock_reason: Option<String>,
    pub once: bool,
    pub is_fallback: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RollRecord {
    pub passive: bool,
    pub skill: String,
    pub skill_label: String,
    pub dc: i64,
    pub rolls: Vec<i64>,
    pub chosen_die: i64,
    pub bonus: i64,
    pub total: i64,
    pub advantage: i8, // -1 disadv, 0 normal, +1 adv
    pub outcome: Outcome,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RollRequest {
    pub skill: String,
    pub skill_label: String,
    pub dc: i64,
    pub bonus: i64,
    pub advantage: i8,
    pub dice_count: u32,
    pub dice_sides: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EmittedEvent {
    pub name: String,
    pub args: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    AwaitingChoice,
    AwaitingRoll,
    Ended,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StepResult {
    pub status: Status,
    pub node: String,
    pub lines: Vec<RenderedLine>,
    pub rolls: Vec<RollRecord>,
    pub events: Vec<EmittedEvent>,
    pub state_diff: BTreeMap<String, Value>,
    pub choices: Vec<RenderedChoice>,
    pub pending_roll: Option<RollRequest>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PushResult {
    pub triggered: bool,
    pub node: String,
    pub channel: String,
    pub priority: i64,
    pub interrupt: bool,
    pub frames: Vec<RenderedLine>,
    pub rolls: Vec<RollRecord>,
    pub events: Vec<EmittedEvent>,
    pub state_diff: BTreeMap<String, Value>,
}

#[derive(Clone, Debug)]
struct Frame {
    node: String,
    stmts: Vec<Stmt>,
    pc: usize,
}

#[derive(Clone, Debug)]
struct PendingChoice {
    id: String,
    choice: Choice,
    rendered: RenderedChoice,
}

#[derive(Clone, Debug)]
struct PendingRoll {
    roll: Roll,
    req: RollRequest,
}

#[derive(Clone, Debug)]
struct Snapshot {
    state: BTreeMap<String, Value>,
    used_choices: BTreeSet<String>,
    select_pos: BTreeMap<String, usize>,
    stack: Vec<Frame>,
    current_node: String,
    pending_choices: Vec<PendingChoice>,
    pending_roll: Option<PendingRoll>,
    rng: u64,
}

pub struct Session {
    pub story: Story,
    pub state: BTreeMap<String, Value>,
    pub game: BTreeMap<String, Value>,
    /// Active localization code (e.g. `Some("en")`). `None` uses original source text.
    pub locale: Option<String>,
    pub roll_mode: RollMode,
    /// Optional forced raw die roll for CLI testing (`/roll 20`). Consumed on next roll.
    pub forced_roll: Option<i64>,
    used_choices: BTreeSet<String>,
    used_push: BTreeSet<String>,
    push_last_ms: BTreeMap<String, u64>,
    select_pos: BTreeMap<String, usize>,
    stack: Vec<Frame>,
    current_node: String,
    pending_choices: Vec<PendingChoice>,
    pending_roll: Option<PendingRoll>,
    history: Vec<Snapshot>,
    rng: u64,
}

impl Session {
    pub fn new(story: Story, seed: u64) -> Self {
        let state = story.initial_state.clone();
        let game = story.game_mocks.clone();
        Self {
            story,
            state,
            game,
            locale: None,
            roll_mode: RollMode::Auto,
            forced_roll: None,
            used_choices: BTreeSet::new(),
            used_push: BTreeSet::new(),
            push_last_ms: BTreeMap::new(),
            select_pos: BTreeMap::new(),
            stack: Vec::new(),
            current_node: String::new(),
            pending_choices: Vec::new(),
            pending_roll: None,
            history: Vec::new(),
            rng: if seed == 0 { 0x5707_1A1E_u64 } else { seed },
        }
    }

    pub fn start(&mut self, node: Option<&str>) -> Result<StepResult, String> {
        let target = node
            .map(str::to_string)
            .or_else(|| self.story.entry.clone())
            .ok_or_else(|| "no entry node found in story".to_string())?;
        let compiled = self
            .story
            .nodes
            .get(&target)
            .ok_or_else(|| format!("node `{target}` not found"))?
            .clone();
        self.stack.clear();
        self.pending_choices.clear();
        self.pending_roll = None;
        self.current_node = target.clone();
        self.stack.push(Frame { node: target, stmts: compiled.body, pc: 0 });
        Ok(self.run())
    }

    pub fn choose(&mut self, index: usize) -> Result<StepResult, String> {
        let chosen = self
            .pending_choices
            .iter()
            .find(|c| c.rendered.index == index)
            .cloned()
            .ok_or_else(|| format!("choice {index} is out of range"))?;
        if !chosen.rendered.enabled {
            return Err(chosen
                .rendered
                .lock_reason
                .unwrap_or_else(|| "that choice is currently locked".into()));
        }
        self.push_snapshot();
        if !chosen.choice.sticky {
            self.used_choices.insert(chosen.id.clone());
        }
        self.pending_choices.clear();

        if !chosen.choice.body.is_empty() {
            self.stack.push(Frame {
                node: self.current_node.clone(),
                stmts: chosen.choice.body,
                pc: 0,
            });
        }
        if let Some(div) = chosen.choice.divert {
            self.apply_divert(&div);
        }
        Ok(self.run())
    }

    /// Provides a manual die value when `status == Status::AwaitingRoll`.
    pub fn supply_roll(&mut self, raw_die: i64) -> Result<StepResult, String> {
        let pending = self
            .pending_roll
            .take()
            .ok_or_else(|| "no roll is currently awaiting input".to_string())?;
        let outcome = self.classify_roll(raw_die, pending.req.bonus, pending.req.dc);
        let rec = RollRecord {
            passive: false,
            skill: pending.req.skill,
            skill_label: pending.req.skill_label,
            dc: pending.req.dc,
            rolls: vec![raw_die],
            chosen_die: raw_die,
            bonus: pending.req.bonus,
            total: raw_die + pending.req.bonus,
            advantage: pending.req.advantage,
            outcome,
        };
        if let Some(body) = pick_roll_branch(&pending.roll, outcome) {
            self.stack.push(Frame { node: self.current_node.clone(), stmts: body, pc: 0 });
        }
        let mut res = self.run();
        res.rolls.insert(0, rec);
        Ok(res)
    }

    /// Rewinds to the state right before the previous choice.
    pub fn undo(&mut self) -> Result<StepResult, String> {
        let snap = self.history.pop().ok_or_else(|| "nothing to undo".to_string())?;
        self.state = snap.state;
        self.used_choices = snap.used_choices;
        self.select_pos = snap.select_pos;
        self.stack = snap.stack;
        self.current_node = snap.current_node;
        self.pending_choices = snap.pending_choices;
        self.pending_roll = snap.pending_roll;
        self.rng = snap.rng;
        Ok(StepResult {
            status: if self.pending_roll.is_some() {
                Status::AwaitingRoll
            } else if !self.pending_choices.is_empty() {
                Status::AwaitingChoice
            } else {
                Status::Ended
            },
            node: self.current_node.clone(),
            lines: Vec::new(),
            rolls: Vec::new(),
            events: Vec::new(),
            state_diff: BTreeMap::new(),
            choices: self.pending_choices.iter().map(|c| c.rendered.clone()).collect(),
            pending_roll: self.pending_roll.as_ref().map(|p| p.req.clone()),
        })
    }

    /// Triggers a `@bubble` / `@push` node without disturbing any active modal session.
    pub fn trigger_push(&mut self, node_id: &str, now_ms: u64) -> Result<PushResult, String> {
        let compiled = self
            .story
            .nodes
            .get(node_id)
            .ok_or_else(|| format!("push node `{node_id}` not found"))?
            .clone();
        let cfg = compiled.push.clone().unwrap_or(storml_ir::PushConfig {
            channel: "bubble".into(),
            priority: 0,
            interrupt: false,
            cooldown_ms: 0,
            once: false,
            duration_ms: None,
        });
        if cfg.once && self.used_push.contains(node_id) {
            return Ok(empty_push(node_id, &cfg));
        }
        if cfg.cooldown_ms > 0 {
            if let Some(&last) = self.push_last_ms.get(node_id) {
                if now_ms.saturating_sub(last) < cfg.cooldown_ms {
                    return Ok(empty_push(node_id, &cfg));
                }
            }
        }
        // Save modal stack while executing the push node so modal state is untouched.
        let saved_stack = std::mem::take(&mut self.stack);
        let saved_node = std::mem::replace(&mut self.current_node, node_id.to_string());
        let saved_choices = std::mem::take(&mut self.pending_choices);
        let saved_roll = self.pending_roll.take();

        self.stack.push(Frame { node: node_id.to_string(), stmts: compiled.body, pc: 0 });
        let step = self.run();

        self.stack = saved_stack;
        self.current_node = saved_node;
        self.pending_choices = saved_choices;
        self.pending_roll = saved_roll;

        let triggered = !step.lines.is_empty() || !step.events.is_empty();
        if triggered {
            if cfg.once {
                self.used_push.insert(node_id.to_string());
            }
            self.push_last_ms.insert(node_id.to_string(), now_ms);
        }
        let mut frames = step.lines;
        if let Some(d) = cfg.duration_ms {
            for f in &mut frames {
                if !f.attrs.contains_key("wait") && !f.attrs.contains_key("duration") {
                    f.duration_ms = d;
                }
            }
        }
        Ok(PushResult {
            triggered,
            node: node_id.to_string(),
            channel: cfg.channel,
            priority: cfg.priority,
            interrupt: cfg.interrupt,
            frames,
            rolls: step.rolls,
            events: step.events,
            state_diff: step.state_diff,
        })
    }

    pub fn set_locale(&mut self, locale: Option<String>) {
        self.locale = locale.filter(|s| !s.is_empty() && s != "default");
    }

    pub fn hot_reload(&mut self, story: Story) {
        self.story = story;
    }

    fn push_snapshot(&mut self) {
        self.history.push(Snapshot {
            state: self.state.clone(),
            used_choices: self.used_choices.clone(),
            select_pos: self.select_pos.clone(),
            stack: self.stack.clone(),
            current_node: self.current_node.clone(),
            pending_choices: self.pending_choices.clone(),
            pending_roll: self.pending_roll.clone(),
            rng: self.rng,
        });
        if self.history.len() > 64 {
            self.history.remove(0);
        }
    }

    fn run(&mut self) -> StepResult {
        let mut lines = Vec::new();
        let mut rolls = Vec::new();
        let mut events = Vec::new();
        let mut diff = BTreeMap::new();
        let mut collected: Vec<PendingChoice> = Vec::new();
        let mut steps = 0usize;

        while let Some(mut frame) = self.stack.pop() {
            steps += 1;
            if steps > 10_000 {
                break; // guard against infinite divert loops
            }
            if frame.pc >= frame.stmts.len() {
                continue;
            }
            let stmt = frame.stmts[frame.pc].clone();
            frame.pc += 1;
            let frame_node = frame.node.clone();
            let choice_pc = frame.pc;
            self.current_node = frame_node.clone();

            // If we already collected choices and hit a non-choice statement, stop and present choices.
            if !collected.is_empty() && !matches!(stmt, Stmt::Choice(_)) {
                frame.pc -= 1;
                self.stack.push(frame);
                break;
            }
            self.stack.push(frame);

            match stmt {
                Stmt::Line(l) => {
                    let segs = l
                        .key
                        .as_deref()
                        .and_then(|k| self.localized_segs(k))
                        .unwrap_or(&l.text);
                    let text = self.render_segs(segs);
                    let (speaker_name, speaker_role) = match &l.speaker {
                        Some(id) => self.localized_speaker(id),
                        None => (None, None),
                    };
                    let attrs: BTreeMap<String, String> = l.attrs.into_iter().collect();
                    let duration_ms = parse_duration_attr(&attrs).unwrap_or_else(|| estimate_duration_ms(&text));
                    lines.push(RenderedLine {
                        speaker_id: l.speaker,
                        speaker_name,
                        speaker_role,
                        text,
                        attrs,
                        duration_ms,
                    });
                }
                Stmt::Choice(c) => {
                    let cid = format!("{frame_node}:{choice_pc}");
                    if !c.sticky && self.used_choices.contains(&cid) {
                        continue;
                    }
                    if let Some(cond) = &c.cond {
                        if !self.eval(cond).truthy() {
                            continue;
                        }
                    }
                    let enabled = c.require.as_ref().map_or(true, |r| self.eval(r).truthy());
                    if !enabled && self.story.rules.lock_display == "hidden" {
                        continue;
                    }
                    let segs = c
                        .key
                        .as_deref()
                        .and_then(|k| self.localized_segs(k))
                        .unwrap_or(&c.text);
                    let lock_reason = if enabled {
                        None
                    } else {
                        c.key
                            .as_deref()
                            .and_then(|k| self.localized_segs(&format!("{k}.reason")))
                            .map(|s| self.render_segs(s))
                            .or_else(|| c.reason.clone())
                    };
                    let rendered = RenderedChoice {
                        index: collected.len(),
                        text: self.render_segs(segs),
                        enabled,
                        lock_reason,
                        once: !c.sticky,
                        is_fallback: c.fallback,
                    };
                    collected.push(PendingChoice { id: cid, choice: c, rendered });
                }
                Stmt::Divert(d) => {
                    self.apply_divert(&d);
                }
                Stmt::If(i) => {
                    let mut chosen_body = None;
                    for (cond, body) in i.branches {
                        if self.eval(&cond).truthy() {
                            chosen_body = Some(body);
                            break;
                        }
                    }
                    let body = chosen_body.or(i.otherwise);
                    if let Some(b) = body {
                        self.stack.push(Frame { node: frame_node, stmts: b, pc: 0 });
                    }
                }
                Stmt::Set(set) => {
                    let val = self.eval(&set.value);
                    let new_val = self.apply_set(&set.path, set.op, val);
                    diff.insert(set.path, new_val);
                }
                Stmt::Emit(em) => {
                    let mut args = BTreeMap::new();
                    for (idx, a) in em.args.into_iter().enumerate() {
                        let k = a.name.unwrap_or_else(|| format!("arg{idx}"));
                        args.insert(k, self.eval(&a.value));
                    }
                    events.push(EmittedEvent { name: em.name, args });
                }
                Stmt::Roll(r) => {
                    let req = self.build_roll_request(&r.skill, &r.dc, r.advantage.as_ref(), r.disadvantage.as_ref(), r.bonus.as_ref());
                    if self.roll_mode == RollMode::Manual && self.forced_roll.is_none() {
                        self.pending_roll = Some(PendingRoll { roll: r, req: req.clone() });
                        return StepResult {
                            status: Status::AwaitingRoll,
                            node: self.current_node.clone(),
                            lines,
                            rolls,
                            events,
                            state_diff: diff,
                            choices: Vec::new(),
                            pending_roll: Some(req),
                        };
                    }
                    let rec = self.perform_roll(&req, false);
                    let outcome = rec.outcome;
                    rolls.push(rec);
                    if let Some(body) = pick_roll_branch(&r, outcome) {
                        self.stack.push(Frame { node: frame_node, stmts: body, pc: 0 });
                    }
                }
                Stmt::Passive(p) => {
                    let req = self.build_roll_request(&p.skill, &p.dc, None, None, p.bonus.as_ref());
                    let rec = self.perform_roll(&req, true);
                    let passed = rec.outcome.is_success();
                    rolls.push(rec);
                    let body = if passed { p.success } else { p.failure };
                    if !body.is_empty() {
                        self.stack.push(Frame { node: frame_node, stmts: body, pc: 0 });
                    }
                }
                Stmt::Interject(ij) => {
                    let best = ij
                        .cases
                        .into_iter()
                        .filter(|w| self.eval(&w.cond).truthy())
                        .max_by_key(|w| w.priority);
                    if let Some(w) = best {
                        self.stack.push(Frame { node: frame_node, stmts: w.body, pc: 0 });
                    }
                }
                Stmt::Select(sel) => {
                    let key = format!("{frame_node}:sel:{choice_pc}");
                    let eligible: Vec<Vec<Stmt>> = sel
                        .cases
                        .into_iter()
                        .filter(|c| c.cond.as_ref().map_or(true, |e| self.eval(e).truthy()))
                        .map(|c| c.body)
                        .collect();
                    let picked = if eligible.is_empty() {
                        sel.default
                    } else {
                        match sel.mode {
                            SelectMode::Priority => Some(eligible[0].clone()),
                            SelectMode::Sequence => {
                                let i = self.select_pos.entry(key).or_insert(0);
                                let idx = (*i).min(eligible.len() - 1);
                                *i += 1;
                                Some(eligible[idx].clone())
                            }
                            SelectMode::Cycle => {
                                let i = self.select_pos.entry(key).or_insert(0);
                                let idx = *i % eligible.len();
                                *i += 1;
                                Some(eligible[idx].clone())
                            }
                            SelectMode::Random | SelectMode::Shuffle => {
                                let idx = (self.next_rand() as usize) % eligible.len();
                                Some(eligible[idx].clone())
                            }
                        }
                    };
                    if let Some(b) = picked {
                        self.stack.push(Frame { node: frame_node, stmts: b, pc: 0 });
                    }
                }
            }
        }

        if !collected.is_empty() {
            let rendered: Vec<RenderedChoice> = collected.iter().map(|c| c.rendered.clone()).collect();
            self.pending_choices = collected;
            return StepResult {
                status: Status::AwaitingChoice,
                node: self.current_node.clone(),
                lines,
                rolls,
                events,
                state_diff: diff,
                choices: rendered,
                pending_roll: None,
            };
        }

        StepResult {
            status: Status::Ended,
            node: self.current_node.clone(),
            lines,
            rolls,
            events,
            state_diff: diff,
            choices: Vec::new(),
            pending_roll: None,
        }
    }

    fn apply_divert(&mut self, d: &Divert) {
        match &d.target {
            Target::End => self.stack.clear(),
            Target::Return => {
                // Pop frames until we leave the current called node.
                let cur = self.current_node.clone();
                while let Some(top) = self.stack.last() {
                    if top.node == cur {
                        self.stack.pop();
                    } else {
                        break;
                    }
                }
            }
            Target::Node(id) => {
                if !d.call {
                    self.stack.clear();
                }
                if let Some(node) = self.story.nodes.get(id).cloned() {
                    self.current_node = id.clone();
                    self.stack.push(Frame { node: id.clone(), stmts: node.body, pc: 0 });
                }
            }
        }
    }

    fn apply_set(&mut self, path: &str, op: SetOp, rhs: Value) -> Value {
        let cur = self.state.get(path).cloned().unwrap_or(Value::Null);
        let next = match op {
            SetOp::Assign => rhs,
            SetOp::Add => match (cur, rhs) {
                (Value::Int(a), Value::Int(b)) => Value::Int(a + b),
                (Value::Float(a), b) => Value::Float(a + b.as_f64().unwrap_or(0.0)),
                (Value::Int(a), Value::Float(b)) => Value::Float(a as f64 + b),
                (Value::Set(mut s), Value::Str(item)) => {
                    s.insert(item);
                    Value::Set(s)
                }
                (Value::Null, Value::Str(item)) => {
                    let mut s = BTreeSet::new();
                    s.insert(item);
                    Value::Set(s)
                }
                (Value::Null, Value::Int(n)) => Value::Int(n),
                (Value::Str(a), Value::Str(b)) => Value::Str(a + &b),
                (_, v) => v,
            },
            SetOp::Sub => match (cur, rhs) {
                (Value::Int(a), Value::Int(b)) => Value::Int(a - b),
                (Value::Float(a), b) => Value::Float(a - b.as_f64().unwrap_or(0.0)),
                (Value::Int(a), Value::Float(b)) => Value::Float(a as f64 - b),
                (Value::Set(mut s), Value::Str(item)) => {
                    s.remove(&item);
                    Value::Set(s)
                }
                (Value::Null, Value::Int(n)) => Value::Int(-n),
                (c, _) => c,
            },
        };
        self.state.insert(path.to_string(), next.clone());
        next
    }

    fn build_roll_request(
        &self,
        skill: &str,
        dc: &Expr,
        adv: Option<&Expr>,
        dis: Option<&Expr>,
        bonus: Option<&Expr>,
    ) -> RollRequest {
        let dc_val = self.eval(dc).as_i64().unwrap_or(10);
        let has_adv = adv.is_some_and(|e| self.eval(e).truthy());
        let has_dis = dis.is_some_and(|e| self.eval(e).truthy());
        let advantage = i8::from(has_adv) - i8::from(has_dis);
        let mut total_bonus = bonus.and_then(|e| self.eval(e).as_i64()).unwrap_or(0);
        let skill_label = if let Some(info) = self.story.skills.get(skill) {
            if bonus.is_none() {
                if let Some(stat) = &info.stat {
                    let key = format!("stats.{stat}_mod");
                    total_bonus += self.state.get(&key).and_then(|v| v.as_i64()).unwrap_or(0);
                }
            }
            info.label.clone()
        } else {
            skill.to_string()
        };
        RollRequest {
            skill: skill.to_string(),
            skill_label,
            dc: dc_val,
            bonus: total_bonus,
            advantage,
            dice_count: self.story.rules.dice_count,
            dice_sides: self.story.rules.dice_sides,
        }
    }

    fn perform_roll(&mut self, req: &RollRequest, passive: bool) -> RollRecord {
        let (rolls, chosen_die) = if let Some(forced) = self.forced_roll.take() {
            (vec![forced], forced)
        } else if req.advantage != 0 {
            let a = self.roll_dice(req.dice_count, req.dice_sides);
            let b = self.roll_dice(req.dice_count, req.dice_sides);
            let pick = if req.advantage > 0 { a.max(b) } else { a.min(b) };
            (vec![a, b], pick)
        } else {
            let a = self.roll_dice(req.dice_count, req.dice_sides);
            (vec![a], a)
        };
        let outcome = self.classify_roll(chosen_die, req.bonus, req.dc);
        RollRecord {
            passive,
            skill: req.skill.clone(),
            skill_label: req.skill_label.clone(),
            dc: req.dc,
            rolls,
            chosen_die,
            bonus: req.bonus,
            total: chosen_die + req.bonus,
            advantage: req.advantage,
            outcome,
        }
    }

    fn classify_roll(&self, raw: i64, bonus: i64, dc: i64) -> Outcome {
        if raw >= self.story.rules.crit_success {
            Outcome::CritSuccess
        } else if raw <= self.story.rules.crit_failure {
            Outcome::CritFailure
        } else if raw + bonus >= dc {
            Outcome::Success
        } else {
            Outcome::Failure
        }
    }

    fn roll_dice(&mut self, count: u32, sides: u32) -> i64 {
        let mut sum = 0i64;
        for _ in 0..count {
            sum += (self.next_rand() % u64::from(sides)) as i64 + 1;
        }
        sum
    }

    fn next_rand(&mut self) -> u64 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        x
    }

    fn localized_segs(&self, key: &str) -> Option<&[Seg]> {
        let loc = self.locale.as_deref()?;
        self.story.locales.get(loc)?.strings.get(key).map(Vec::as_slice)
    }

    fn localized_speaker(&self, id: &str) -> (Option<String>, Option<String>) {
        let base = self.story.characters.get(id);
        let loc = self
            .locale
            .as_deref()
            .and_then(|l| self.story.locales.get(l))
            .and_then(|t| t.characters.get(id));
        let name = loc
            .and_then(|c| c.name.clone())
            .or_else(|| base.map(|c| c.name.clone()))
            .or_else(|| Some(id.to_string()));
        let role = loc
            .and_then(|c| c.role.clone())
            .or_else(|| base.and_then(|c| c.role.clone()));
        (name, role)
    }

    fn render_segs(&self, segs: &[Seg]) -> String {
        let mut out = String::new();
        for seg in segs {
            match seg {
                Seg::Text(t) => out.push_str(t),
                Seg::Expr(e) => out.push_str(&self.eval(e).to_string()),
            }
        }
        out
    }

    pub fn eval(&self, expr: &Expr) -> Value {
        match expr {
            Expr::Lit { value } => value.clone(),
            Expr::Path { name, .. } => {
                if let Some(g) = name.strip_prefix("game.") {
                    self.game.get(g).cloned().unwrap_or(Value::Null)
                } else {
                    self.state.get(name).cloned().unwrap_or(Value::Null)
                }
            }
            Expr::Unary { op, expr } => {
                let v = self.eval(expr);
                match op {
                    UnOp::Not => Value::Bool(!v.truthy()),
                    UnOp::Neg => match v {
                        Value::Int(n) => Value::Int(-n),
                        Value::Float(x) => Value::Float(-x),
                        _ => Value::Int(0),
                    },
                }
            }
            Expr::Binary { op, lhs, rhs } => match op {
                BinOp::And => Value::Bool(self.eval(lhs).truthy() && self.eval(rhs).truthy()),
                BinOp::Or => Value::Bool(self.eval(lhs).truthy() || self.eval(rhs).truthy()),
                _ => {
                    let l = self.eval(lhs);
                    let r = self.eval(rhs);
                    eval_bin(*op, l, r)
                }
            },
            Expr::Call { name, args, .. } => {
                let vals: Vec<Value> = args.iter().map(|a| self.eval(a)).collect();
                match name.as_str() {
                    "len" => Value::Int(match vals.first() {
                        Some(Value::Set(s)) => s.len() as i64,
                        Some(Value::Str(s)) => s.chars().count() as i64,
                        _ => 0,
                    }),
                    "has" => Value::Bool(match (vals.first(), vals.get(1)) {
                        (Some(Value::Set(s)), Some(Value::Str(item))) => s.contains(item),
                        _ => false,
                    }),
                    "min" => match (vals.first().and_then(Value::as_f64), vals.get(1).and_then(Value::as_f64)) {
                        (Some(a), Some(b)) => Value::Float(a.min(b)),
                        _ => Value::Int(0),
                    },
                    "max" => match (vals.first().and_then(Value::as_f64), vals.get(1).and_then(Value::as_f64)) {
                        (Some(a), Some(b)) => Value::Float(a.max(b)),
                        _ => Value::Int(0),
                    },
                    "ruby" => match (vals.first(), vals.get(1)) {
                        (Some(base), Some(gloss)) => Value::Str(format!("{base} ({gloss})")),
                        (Some(base), None) => base.clone(),
                        _ => Value::Str(String::new()),
                    },
                    other => self.story.extern_mocks.get(other).cloned().unwrap_or(Value::Null),
                }
            }
            Expr::List { items } => Value::Set(items.iter().map(|e| self.eval(e).to_string()).collect()),
        }
    }
}

fn eval_bin(op: BinOp, l: Value, r: Value) -> Value {
    match op {
        BinOp::Eq => Value::Bool(l == r),
        BinOp::Ne => Value::Bool(l != r),
        BinOp::In => Value::Bool(match (l, r) {
            (Value::Str(item), Value::Set(set)) => set.contains(&item),
            (Value::Str(sub), Value::Str(hay)) => hay.contains(&sub),
            _ => false,
        }),
        BinOp::Lt => Value::Bool(l.as_f64().unwrap_or(0.0) < r.as_f64().unwrap_or(0.0)),
        BinOp::Le => Value::Bool(l.as_f64().unwrap_or(0.0) <= r.as_f64().unwrap_or(0.0)),
        BinOp::Gt => Value::Bool(l.as_f64().unwrap_or(0.0) > r.as_f64().unwrap_or(0.0)),
        BinOp::Ge => Value::Bool(l.as_f64().unwrap_or(0.0) >= r.as_f64().unwrap_or(0.0)),
        BinOp::Add => match (l, r) {
            (Value::Int(a), Value::Int(b)) => Value::Int(a + b),
            (Value::Str(a), b) => Value::Str(format!("{a}{b}")),
            (a, b) => Value::Float(a.as_f64().unwrap_or(0.0) + b.as_f64().unwrap_or(0.0)),
        },
        BinOp::Sub => match (l, r) {
            (Value::Int(a), Value::Int(b)) => Value::Int(a - b),
            (a, b) => Value::Float(a.as_f64().unwrap_or(0.0) - b.as_f64().unwrap_or(0.0)),
        },
        BinOp::Mul => match (l, r) {
            (Value::Int(a), Value::Int(b)) => Value::Int(a * b),
            (a, b) => Value::Float(a.as_f64().unwrap_or(0.0) * b.as_f64().unwrap_or(0.0)),
        },
        BinOp::Div => {
            let d = r.as_f64().unwrap_or(1.0);
            if d == 0.0 { Value::Float(0.0) } else { Value::Float(l.as_f64().unwrap_or(0.0) / d) }
        }
        BinOp::Rem => {
            let d = r.as_i64().unwrap_or(1);
            if d == 0 { Value::Int(0) } else { Value::Int(l.as_i64().unwrap_or(0) % d) }
        }
        BinOp::And | BinOp::Or => unreachable!(),
    }
}

fn pick_roll_branch(roll: &Roll, outcome: Outcome) -> Option<Vec<Stmt>> {
    let find = |o| roll.branches.iter().find(|b| b.outcome == o).map(|b| b.body.clone());
    find(outcome).or_else(|| match outcome {
        Outcome::CritSuccess => find(Outcome::Success),
        Outcome::CritFailure => find(Outcome::Failure),
        _ => None,
    })
}

fn parse_duration_attr(attrs: &BTreeMap<String, String>) -> Option<u64> {
    let raw = attrs.get("wait").or_else(|| attrs.get("duration"))?;
    let trimmed = raw.trim().trim_end_matches('s');
    let secs: f64 = trimmed.parse().ok()?;
    Some((secs * 1000.0).max(0.0) as u64)
}

fn estimate_duration_ms(text: &str) -> u64 {
    ((text.chars().count() as u64) * 60).max(1800)
}

fn empty_push(node_id: &str, cfg: &storml_ir::PushConfig) -> PushResult {
    PushResult {
        triggered: false,
        node: node_id.to_string(),
        channel: cfg.channel.clone(),
        priority: cfg.priority,
        interrupt: cfg.interrupt,
        frames: Vec::new(),
        rolls: Vec::new(),
        events: Vec::new(),
        state_diff: BTreeMap::new(),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use storml_ir::compile;
    use storml_world::Project;
    use super::*;

    #[test]
    fn runs_choices_rolls_and_push() {
        let src = r#"
# start
@entry
@hub
moi: Xin chào {ruby("火", "hỏa")}!
+ [Thuyết phục] -> .persuade
* [Xong] @fallback -> END

## persuade
#roll skill: persuasion, dc: 12
#on crit_success
  moi: Tuyệt vời!
  #set flags.won = true
  -> start
#on success
  moi: Được thôi.
  -> start
#on failure
  moi: Không được.
  -> start
#end

# bark_hit
@bubble(priority: 5, cooldown: 5)
moi: Ái chà!
"#;
        let proj = Project::from_sources(PathBuf::new(), None, vec![("s.storml".into(), PathBuf::from("s.storml"), src.into())]);
        let mut s = Session::new(compile(&proj), 42);
        let r1 = s.start(None).unwrap();
        assert_eq!(r1.status, Status::AwaitingChoice);
        assert_eq!(r1.lines[0].text, "Xin chào 火 (hỏa)!");
        assert_eq!(r1.choices.len(), 2);

        s.forced_roll = Some(20);
        let r2 = s.choose(0).unwrap();
        assert_eq!(r2.rolls[0].outcome, Outcome::CritSuccess);
        assert_eq!(r2.state_diff.get("flags.won"), Some(&Value::Bool(true)));
        // Once-only choice is now gone, only sticky exit remains.
        assert_eq!(r2.choices.len(), 1);

        // Push dialogue respects cooldown without disturbing modal session.
        let p1 = s.trigger_push("bark_hit", 1000).unwrap();
        assert!(p1.triggered && p1.frames[0].text == "Ái chà!");
        let p2 = s.trigger_push("bark_hit", 3000).unwrap();
        assert!(!p2.triggered);
        let p3 = s.trigger_push("bark_hit", 7000).unwrap();
        assert!(p3.triggered);
    }

    #[test]
    fn evaluates_python_chained_comparisons() {
        let src = r#"
# check_time
@entry
#if 12 <= game.hour < 14
  moi: Đúng giờ trưa!
#else
  moi: Không phải giờ trưa.
#end
-> END
"#;
        let proj = Project::from_sources(
            PathBuf::new(),
            None,
            vec![("t.storml".into(), PathBuf::from("t.storml"), src.into())],
        );
        let story = compile(&proj);

        let mut s1 = Session::new(story.clone(), 1);
        s1.game.insert("hour".into(), Value::Int(13));
        assert_eq!(s1.start(None).unwrap().lines[0].text, "Đúng giờ trưa!");

        let mut s2 = Session::new(story, 1);
        s2.game.insert("hour".into(), Value::Int(15));
        assert_eq!(s2.start(None).unwrap().lines[0].text, "Không phải giờ trưa.");
    }

    #[test]
    fn switches_locale_and_falls_back() {
        let src = r#"
# intro
@entry
moi: Xin chào {game.name}!
+ [Bắt đầu] -> END
* [Khóa] #require(flags.key, reason: "Cần chìa") -> END
"#;
        let proj = Project::from_sources(
            PathBuf::new(),
            None,
            vec![("l.storml".into(), PathBuf::from("l.storml"), src.into())],
        );
        let mut story = compile(&proj);
        let loc_toml = r#"
[characters.moi]
name = "Spirit Moi"
role = "Guide"

[strings]
"intro.l0" = "Hello {game.name}!"
"intro.c0" = "Start"
"intro.c1.reason" = "Key required"
"#;
        story.locales.insert("en".into(), storml_ir::parse_locale_toml(loc_toml).unwrap());

        let mut s = Session::new(story, 1);
        s.game.insert("name".into(), Value::Str("Minh".into()));
        s.set_locale(Some("en".into()));
        let r = s.start(None).unwrap();
        assert_eq!(r.lines[0].speaker_name.as_deref(), Some("Spirit Moi"));
        assert_eq!(r.lines[0].speaker_role.as_deref(), Some("Guide"));
        assert_eq!(r.lines[0].text, "Hello Minh!");
        assert_eq!(r.choices[0].text, "Start");
        // Missing key falls back to source text, while lock_reason uses localized key.
        assert_eq!(r.choices[1].text, "Khóa");
        assert_eq!(r.choices[1].lock_reason.as_deref(), Some("Key required"));
    }
}
