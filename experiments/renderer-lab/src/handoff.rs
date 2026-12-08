//! UI-RUN-902 fixture projection and anchored playback for the UX-900 test atlas.
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::LazyLock};

type Position = [i32; 2];

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq)]
#[serde(rename_all = "kebab-case")]
enum Clip {
    GiverIdle,
    ReceiverIdle,
    Walk,
    Face,
    Give,
    Receive,
    GiverSettle,
    ReceiverSettle,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Facing {
    East,
    West,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

#[derive(Deserialize)]
struct Frame {
    frame: Rect,
    duration: u32,
}

#[derive(Deserialize)]
struct Tag {
    name: Clip,
    from: usize,
    to: usize,
}

#[derive(Deserialize)]
struct AtlasMeta {
    #[serde(rename = "frameTags")]
    tags: Vec<Tag>,
}

#[derive(Deserialize)]
struct Atlas {
    frames: Vec<Frame>,
    meta: AtlasMeta,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Registration {
    foot_anchor: Position,
    facing: Facing,
}

#[derive(Deserialize)]
struct ClipSettings {
    #[serde(rename = "loop")]
    looping: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Walk {
    front_sole_x: i32,
    rear_sole_x: i32,
    passing_sole_x: i32,
    planted_rear_sole_x: i32,
    steps: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Alignment {
    giver_from_receiver: Position,
    giver_socket: Position,
    receiver_socket: Position,
}

#[derive(Deserialize)]
struct RegistrationManifest {
    frames: Vec<Registration>,
    clips: HashMap<Clip, ClipSettings>,
    walk: Walk,
    handoff: Alignment,
}

struct Assets {
    atlas: Atlas,
    registration: RegistrationManifest,
}

static ASSETS: LazyLock<Assets> = LazyLock::new(|| Assets {
    atlas: serde_json::from_str(include_str!("../assets/ux-900/test-atlas.json"))
        .expect("checked test atlas"),
    registration: serde_json::from_str(include_str!("../assets/ux-900/manifest.json"))
        .expect("checked test atlas registration"),
});

impl Assets {
    fn tag(&self, clip: Clip) -> &Tag {
        self.atlas
            .meta
            .tags
            .iter()
            .find(|tag| tag.name == clip)
            .unwrap()
    }

    fn duration(&self, clip: Clip) -> u32 {
        let tag = self.tag(clip);
        self.atlas.frames[tag.from..=tag.to]
            .iter()
            .map(|frame| frame.duration)
            .sum()
    }

    fn frame(&self, clip: Clip, elapsed_ms: u32) -> usize {
        let tag = self.tag(clip);
        let total = self.duration(clip);
        let mut time = if self.registration.clips[&clip].looping {
            elapsed_ms % total
        } else {
            elapsed_ms.min(total - 1)
        };
        for index in tag.from..=tag.to {
            let duration = self.atlas.frames[index].duration;
            if time < duration {
                return index;
            }
            time -= duration;
        }
        unreachable!("validated clip duration")
    }

    fn actor(
        &self,
        id: &'static str,
        position: Position,
        clip: Clip,
        elapsed_ms: u32,
        cue: ActorCue,
    ) -> ActorPose {
        let frame = self.frame(clip, elapsed_ms);
        let registration = &self.registration.frames[frame];
        ActorPose {
            id,
            position,
            frame,
            source: self.atlas.frames[frame].frame,
            foot_anchor: registration.foot_anchor,
            facing: registration.facing,
            cue,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub enum Status {
    Ready,
    Running,
    Succeeded,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Phase {
    Idle,
    Walk,
    Face,
    Handoff,
    Settle,
    Settled,
    Interrupted,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Paper {
    Giver,
    Receiver,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ActorCue {
    None,
    StaleContact,
    Cancelled,
    Superseded,
}

impl ActorCue {
    fn terminal_suffix(self) -> &'static str {
        match self {
            Self::None => "",
            Self::StaleContact => "?",
            Self::Cancelled => "x",
            Self::Superseded => "+",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::None => "",
            Self::StaleContact => "Contact unknown",
            Self::Cancelled => "Visit cancelled",
            Self::Superseded => "Visit superseded by a new report",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SceneMode {
    Replay,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Motion {
    Full,
    Reduced,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ActorPose {
    pub id: &'static str,
    pub position: Position,
    pub frame: usize,
    pub source: Rect,
    pub foot_anchor: Position,
    pub facing: Facing,
    pub cue: ActorCue,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Sample {
    pub time_ms: u32,
    pub mode: SceneMode,
    pub motion: Motion,
    pub phase: Phase,
    pub status: Status,
    pub owner_contact: bool,
    pub report: &'static str,
    pub paper: Paper,
    pub actors: [ActorPose; 2],
    pub contact: Option<[Position; 2]>,
}

#[derive(Clone, Copy)]
enum Visit {
    Keep,
    Start,
    Supersede,
}

#[derive(Clone, Copy)]
struct Observation {
    at: u32,
    status: Status,
    owner_contact: bool,
    report: &'static str,
    visit: Visit,
}

impl Observation {
    fn interrupts_visit(self) -> bool {
        !self.owner_contact
            || self.status == Status::Cancelled
            || matches!(self.visit, Visit::Supersede)
    }

    fn actor_cues(self) -> [ActorCue; 2] {
        let giver = match (self.status, self.visit) {
            (Status::Cancelled, _) => ActorCue::Cancelled,
            (_, Visit::Supersede) => ActorCue::Superseded,
            _ => ActorCue::None,
        };
        let owner = if self.owner_contact {
            ActorCue::None
        } else {
            ActorCue::StaleContact
        };
        [giver, owner]
    }
}

const READY: Observation = Observation {
    at: 0,
    status: Status::Ready,
    owner_contact: true,
    report: "Ready",
    visit: Visit::Keep,
};
const REPORTED: Observation = Observation {
    at: 240,
    status: Status::Running,
    report: "Paper handoff reported",
    visit: Visit::Start,
    ..READY
};
const COMPLETE: Observation = Observation {
    at: 520,
    status: Status::Succeeded,
    report: "Completion reported",
    visit: Visit::Keep,
    ..READY
};
const CANCEL: Observation = Observation {
    at: 1160,
    status: Status::Cancelled,
    report: "Cancellation observed",
    ..READY
};
const STALE: Observation = Observation {
    at: 520,
    status: Status::Running,
    owner_contact: false,
    report: "Owner contact lost",
    ..READY
};
const RECONNECT: Observation = Observation {
    at: 1900,
    status: Status::Running,
    report: "Owner contact restored",
    ..READY
};
const SUPERSEDE: Observation = Observation {
    at: 520,
    status: Status::Running,
    report: "Inspection supersedes the visit",
    visit: Visit::Supersede,
    ..READY
};

pub const DURATION_MS: u32 = 2200;

#[derive(Clone, Copy)]
pub enum Scenario {
    Normal,
    Stale,
    Cancelled,
    Superseded,
}

impl Scenario {
    fn observations(self) -> &'static [Observation] {
        match self {
            Self::Normal => &[READY, REPORTED, COMPLETE],
            Self::Stale => &[READY, REPORTED, STALE, RECONNECT],
            Self::Cancelled => &[READY, REPORTED, CANCEL],
            Self::Superseded => &[READY, REPORTED, SUPERSEDE],
        }
    }
}

const RECEIVER: Position = [152, 84];
fn offset([x, y]: Position, [dx, dy]: Position) -> Position {
    [x + dx, y + dy]
}

struct Layout {
    start: Position,
    target: Position,
    stride: i32,
    contact_to_passing: i32,
}

impl Layout {
    fn registered(assets: &Assets) -> Self {
        let walk = &assets.registration.walk;
        let target = offset(RECEIVER, assets.registration.handoff.giver_from_receiver);
        let stride = walk.front_sole_x - walk.rear_sole_x;
        let contact_to_passing = walk.front_sole_x - walk.passing_sole_x;
        // Preserve the last passing sole when switching to the planted face pose.
        let distance =
            stride * (walk.steps as i32 - 1) + walk.front_sole_x - walk.planted_rear_sole_x;
        Self {
            start: offset(target, [-distance, 0]),
            target,
            stride,
            contact_to_passing,
        }
    }
}

struct Choreography {
    phase: Phase,
    giver: Position,
    paper: Paper,
    clips: [Clip; 2],
    elapsed: u32,
    at_contact: bool,
}

impl Choreography {
    fn stationary(phase: Phase, giver: Position, paper: Paper) -> Self {
        let clips = match paper {
            Paper::Giver => [Clip::GiverIdle, Clip::ReceiverIdle],
            Paper::Receiver => [Clip::GiverSettle, Clip::ReceiverSettle],
        };
        Self {
            phase,
            giver,
            paper,
            clips,
            elapsed: 0,
            at_contact: false,
        }
    }
}

fn choreograph(assets: &Assets, layout: &Layout, time: u32, reduced: bool) -> Choreography {
    let mut time = time;
    let gait = assets.duration(Clip::Walk);
    let walk_time = gait * assets.registration.walk.steps;
    if reduced {
        return Choreography::stationary(Phase::Settled, layout.target, Paper::Receiver);
    }
    if time < walk_time {
        let passing = assets.frame(Clip::Walk, time) != assets.tag(Clip::Walk).from;
        // Step the root with pose changes so a held support boot does not slide.
        let travel =
            (time / gait) as i32 * layout.stride + i32::from(passing) * layout.contact_to_passing;
        return Choreography {
            phase: Phase::Walk,
            giver: offset(layout.start, [travel, 0]),
            paper: Paper::Giver,
            clips: [Clip::Walk, Clip::ReceiverIdle],
            elapsed: time,
            at_contact: false,
        };
    }
    time -= walk_time;
    let face = assets.duration(Clip::Face);
    if time < face {
        return Choreography {
            phase: Phase::Face,
            clips: [Clip::Face, Clip::ReceiverIdle],
            elapsed: time,
            ..Choreography::stationary(Phase::Face, layout.target, Paper::Giver)
        };
    }
    time -= face;
    let handoff = assets.duration(Clip::Give);
    if time < handoff {
        let beat = assets.frame(Clip::Give, time) - assets.tag(Clip::Give).from;
        return Choreography {
            clips: [Clip::Give, Clip::Receive],
            elapsed: time,
            at_contact: beat == 1,
            ..Choreography::stationary(
                Phase::Handoff,
                layout.target,
                if beat == 2 {
                    Paper::Receiver
                } else {
                    Paper::Giver
                },
            )
        };
    }
    let phase = if time - handoff < assets.duration(Clip::GiverSettle) {
        Phase::Settle
    } else {
        Phase::Settled
    };
    Choreography::stationary(phase, layout.target, Paper::Receiver)
}

pub fn sample(time_ms: u32, scenario: Scenario, reduced: bool) -> Sample {
    project(time_ms, scenario.observations(), reduced)
}

fn project(time_ms: u32, observations: &[Observation], reduced: bool) -> Sample {
    let assets = &ASSETS;
    let layout = Layout::registered(assets);
    let mut observed = READY;
    let mut visit_started = None;
    let mut rest = Choreography::stationary(Phase::Idle, layout.start, Paper::Giver);
    for record in observations
        .iter()
        .take_while(|record| record.at <= time_ms)
    {
        observed = *record;
        if record.interrupts_visit() {
            if let Some(start) = visit_started.take() {
                let at_interruption = choreograph(assets, &layout, record.at - start, reduced);
                rest = Choreography::stationary(
                    Phase::Interrupted,
                    at_interruption.giver,
                    at_interruption.paper,
                );
            }
        } else if matches!(record.visit, Visit::Start) {
            visit_started = Some(record.at);
        }
    }
    let pose = visit_started.map_or(rest, |start| {
        choreograph(assets, &layout, time_ms - start, reduced)
    });
    let alignment = &assets.registration.handoff;
    let [giver_cue, owner_cue] = observed.actor_cues();
    Sample {
        time_ms,
        mode: SceneMode::Replay,
        motion: if reduced {
            Motion::Reduced
        } else {
            Motion::Full
        },
        phase: pose.phase,
        status: observed.status,
        owner_contact: observed.owner_contact,
        report: observed.report,
        paper: pose.paper,
        actors: [
            assets.actor("w-02", pose.giver, pose.clips[0], pose.elapsed, giver_cue),
            assets.actor("s-01", RECEIVER, pose.clips[1], pose.elapsed, owner_cue),
        ],
        contact: pose.at_contact.then(|| {
            [
                offset(pose.giver, alignment.giver_socket),
                offset(RECEIVER, alignment.receiver_socket),
            ]
        }),
    }
}

impl Sample {
    pub fn terminal(&self) -> String {
        let [giver, owner] = self
            .actors
            .each_ref()
            .map(|actor| actor.cue.terminal_suffix());
        let cells = match self.phase {
            Phase::Idle => format!("W{giver}>      <S{owner}"),
            Phase::Walk => format!("    W{giver}>  <S{owner}"),
            Phase::Face => format!("      W{giver}><S{owner}"),
            Phase::Handoff => format!("      W{giver}= S{owner}"),
            Phase::Settle | Phase::Settled | Phase::Interrupted => {
                format!("      W{giver}  S{owner}")
            }
        };
        let mode = match self.mode {
            SceneMode::Replay => "[REPLAY]",
        };
        let motion = match self.motion {
            Motion::Full => "",
            Motion::Reduced => " [RM] Reduced motion",
        };
        let mut cues = String::new();
        for actor in &self.actors {
            if actor.cue != ActorCue::None {
                cues.push_str(&format!("\n{} · {}", actor.id, actor.cue.label()));
            }
        }
        format!(
            "{mode} {} ms{motion}\n{cells}\nw-02 / s-01 | {:?} | {:?} | contact {} | paper: {:?}\n{}{cues}",
            self.time_ms,
            self.phase,
            self.status,
            if self.owner_contact {
                "current"
            } else {
                "stale"
            },
            self.paper,
            self.report
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Phase::*;

    #[test]
    fn walk_uses_distinct_frames_and_keeps_the_support_sole_across_pose_changes() {
        let walk = &ASSETS.registration.walk;
        let run = |t| sample(REPORTED.at + t, Scenario::Normal, false).actors[0].clone();
        let gait = ASSETS.duration(Clip::Walk);
        let first_frame_ms = ASSETS.atlas.frames[ASSETS.tag(Clip::Walk).from].duration;
        for step in 0..walk.steps {
            let start = step * gait;
            let contact = run(start);
            let passing = run(start + first_frame_ms);
            assert_ne!(contact.frame, passing.frame);
            assert_eq!(run(start + first_frame_ms - 1), contact);
            assert_eq!(run(start + gait - 1), passing);
            assert_eq!(contact.position[1], RECEIVER[1]);
            assert_eq!(passing.position[1], RECEIVER[1]);
            assert_eq!(
                contact.position[0] + walk.front_sole_x,
                passing.position[0] + walk.passing_sole_x
            );
            let next_sole = if step + 1 == walk.steps {
                walk.planted_rear_sole_x
            } else {
                walk.rear_sole_x
            };
            assert_eq!(
                passing.position[0] + walk.passing_sole_x,
                run(start + gait).position[0] + next_sole
            );
        }
    }

    #[test]
    fn facing_contact_and_paper_transfer_share_one_clock() {
        let run = |t| sample(t, Scenario::Normal, false);
        for (time, phase, paper) in [
            (899, Walk, Paper::Giver),
            (900, Face, Paper::Giver),
            (999, Face, Paper::Giver),
            (1000, Handoff, Paper::Giver),
            (1119, Handoff, Paper::Giver),
            (1120, Handoff, Paper::Giver),
            (1219, Handoff, Paper::Giver),
            (1220, Handoff, Paper::Receiver),
            (1339, Handoff, Paper::Receiver),
            (1340, Settle, Paper::Receiver),
            (1499, Settle, Paper::Receiver),
            (1500, Settled, Paper::Receiver),
        ] {
            let scene = run(time);
            assert_eq!((scene.phase, scene.paper), (phase, paper), "at {time}ms");
            let [giver, receiver] = scene.actors;
            assert_eq!(giver.facing, Facing::East);
            assert_eq!(receiver.facing, Facing::West);
            assert_eq!(receiver.position, RECEIVER);
            if phase != Walk {
                assert_eq!(giver.position, Layout::registered(&ASSETS).target);
            }
            if (1120..1220).contains(&time) {
                let [giver_socket, receiver_socket] = scene.contact.unwrap();
                assert_eq!(giver_socket, receiver_socket);
            } else {
                assert_eq!(scene.contact, None);
            }
        }
    }

    #[test]
    fn seeks_and_interruptions_are_queue_free_and_recorded_status_is_immediate() {
        let run = |t| sample(t, Scenario::Normal, false);
        let contact = run(1140);
        assert_eq!(run(519).status, Status::Running);
        assert_eq!((run(520).status, run(520).phase), (Status::Succeeded, Walk));
        for (scenario, cut, status, owner_contact, cues) in [
            (
                Scenario::Stale,
                520,
                Status::Running,
                false,
                [ActorCue::None, ActorCue::StaleContact],
            ),
            (
                Scenario::Cancelled,
                1160,
                Status::Cancelled,
                true,
                [ActorCue::Cancelled, ActorCue::None],
            ),
            (
                Scenario::Superseded,
                520,
                Status::Running,
                true,
                [ActorCue::Superseded, ActorCue::None],
            ),
        ] {
            let before = sample(cut - 1, scenario, false);
            assert_ne!(before.phase, Interrupted);
            assert_eq!(
                before.actors.each_ref().map(|actor| actor.cue),
                [ActorCue::None; 2]
            );
            let stopped = sample(cut, scenario, false);
            assert_eq!(
                (stopped.phase, stopped.status, stopped.owner_contact),
                (Interrupted, status, owner_contact)
            );
            assert_ne!(before.report, stopped.report);
            assert_eq!(stopped.contact, None);
            assert_eq!(stopped.actors.each_ref().map(|actor| actor.cue), cues);
            let last = sample(DURATION_MS, scenario, false);
            assert_eq!(
                last.actors
                    .each_ref()
                    .map(|actor| (actor.frame, actor.position)),
                stopped
                    .actors
                    .each_ref()
                    .map(|actor| (actor.frame, actor.position))
            );
            assert_eq!(last.actors[0].cue, cues[0]);
            assert_eq!(sample(cut - 1, scenario, false), before);
        }
        assert_eq!(
            sample(1899, Scenario::Stale, false).actors[1].cue,
            ActorCue::StaleContact
        );
        let restored = sample(1900, Scenario::Stale, false);
        assert_eq!(restored.phase, Interrupted);
        assert!(restored.owner_contact);
        assert_eq!(restored.actors[1].cue, ActorCue::None);
        assert_eq!(run(1140), contact);
    }

    #[test]
    fn reduced_motion_is_static_and_uses_the_same_observations() {
        for scenario in [
            Scenario::Normal,
            Scenario::Stale,
            Scenario::Cancelled,
            Scenario::Superseded,
        ] {
            for t in 0..=DURATION_MS {
                let regular = sample(t, scenario, false);
                let reduced = sample(t, scenario, true);
                assert_eq!(
                    (regular.status, regular.owner_contact, regular.report),
                    (reduced.status, reduced.owner_contact, reduced.report)
                );
                assert_eq!(regular.mode, SceneMode::Replay);
                assert_eq!(reduced.mode, regular.mode);
                assert_eq!(regular.motion, Motion::Full);
                assert_eq!(reduced.motion, Motion::Reduced);
                assert_eq!(
                    reduced.actors.each_ref().map(|actor| actor.cue),
                    regular.actors.each_ref().map(|actor| actor.cue),
                );
                assert!(matches!(reduced.phase, Idle | Settled | Interrupted));
                assert_eq!(reduced.contact, None);
                if t >= REPORTED.at {
                    assert_eq!(
                        reduced.actors[0].position,
                        Layout::registered(&ASSETS).target
                    );
                    assert_eq!(reduced.paper, Paper::Receiver);
                }
            }
        }
    }

    #[test]
    fn terminal_pairs_cue_cells_with_text() {
        for (time, scenario, reduced, cell, text) in [
            (1140, Scenario::Stale, false, "S?", "s-01 · Contact unknown"),
            (
                1160,
                Scenario::Cancelled,
                false,
                "Wx",
                "w-02 · Visit cancelled",
            ),
            (
                1140,
                Scenario::Superseded,
                false,
                "W+",
                "w-02 · Visit superseded by a new report",
            ),
            (1140, Scenario::Normal, true, "[RM]", "Reduced motion"),
        ] {
            let terminal = sample(time, scenario, reduced).terminal();
            assert!(terminal.starts_with("[REPLAY]"));
            assert!(terminal.contains(cell));
            assert!(terminal.contains(text));
        }
    }

    #[cfg(feature = "native")]
    #[test]
    fn macroquad_accepts_registered_rectangles_and_external_frame_selection() {
        use macroquad::experimental::animation::{AnimatedSprite, Animation};

        let cell = ASSETS.atlas.frames[0].frame;
        let rows: Vec<_> = (0..4)
            .map(|row| Animation {
                name: row.to_string(),
                row,
                frames: 4,
                fps: 10,
            })
            .collect();
        let mut library = AnimatedSprite::new(cell.w, cell.h, &rows, false);
        for t in [1140, 380, 1499, 0, 900, 240, 1220, 1140] {
            for actor in sample(t, Scenario::Normal, false).actors {
                library.set_animation(actor.frame / 4);
                library.set_frame((actor.frame % 4) as u32);
                let rect = library.frame().source_rect;
                let source = actor.source;
                assert_eq!(
                    [rect.x, rect.y, rect.w, rect.h],
                    [source.x, source.y, source.w, source.h].map(|n| n as f32)
                );
            }
        }
    }
}
