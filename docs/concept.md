# DungeonMaster — Concept

> **Founding commitment (2026-12-16):** The statement in `README.md` governs what Enedi builds. Creative work stays with the author. AI may support play inside rules and direction the author has already set, and a game can be created, run, and played without AI. Passages below that treat a model as the author of narrative, mechanics, or sheets are earlier exploration, not the current commitment.
>
> **Status:** Personal / side / new-company project (outside GameDataCore’s product roadmap).
> Studio and engine; architecture and commercial bets are still being proven in the build.
>
> Running decisions and open items are tracked in `decision-log.md` and `open-questions.md`.
> The first concrete test is in `experiment-a.md`. The verifiable core is in `../engine`; authoring lives in `../studio`.

---

## The opportunity

This concept started as a different use of GameDataCore-adjacent technology and audience-understanding ideas:
a tabletop role-playing platform that can run
adventures with either a fully AI Dungeon Master or a human GM.

The starting insight comes from a real experience: while on holiday at Christmas, Justin's brother and
brother-in-law tried to play a D&D session using ChatGPT. It was intriguing, but context was lost, players had
to remind the AI what they had rolled, and combat and other mechanics felt overly simplistic. The experience
did not deliver the continuity or immersion of a compelling DM.

## Product vision

Players can gather around a table with an AI or human GM, or play solo with an AI DM. In AI-led play, the DM
runs the adventure, remembers the world and the players' actions, handles rules and dice, and performs the
narrator and characters in distinctive voices. Each player can use a phone to manage their character,
inventory, dice and other interactions. The AI adapts scenarios and pacing using player choices and,
initially, signals inferred from their words.

**Core promise to test:** Play solo or together without a human DM—and without having to remind the system what
happened or how the game works.

**Potential differentiation:** Reliable game state and mechanics make the game playable; expressive voice,
character performance and adaptive storytelling could make it memorable. These are hypotheses, not demonstrated
advantages.

## Experience principles

- **In-person and solo:** Support people playing together in the same physical room and a person playing alone.
  Remote group play is a later possibility, not the initial focus. The sequencing of solo and in-person
  development remains to be decided.
- **Conversation first:** Players speak naturally to the DM and to each other; the interface should not make
  the game feel like filling in a form.
- **Phones support the table:** Each phone can show the player's character sheet, abilities, inventory, health
  and rolls, and can act as a microphone. A shared screen or speaker is an optional design to test, not a
  settled requirement.
- **Immersive performance:** The DM narrates scenes and gives NPCs distinct, consistent voices and
  personalities. Voice acting should support pacing rather than interrupt it.
- **Continuity players can trust:** The system records rolls and their consequences, character status,
  inventory, locations, NPC relationships, plot developments and other relevant world state. Players can resume
  a campaign later.
- **Player control:** Players can pause, correct the DM, set boundaries and influence the experience. Decide
  whether players roll on their phones, the system rolls automatically, or both options are supported.

## Longer-term vision: beyond tabletop RPGs

The platform could eventually support a broader range of social games, with AI acting as a host or facilitator—
not only as an RPG Dungeon Master. Possible future formats include card-driven games, mysteries, narrative
board games and new game formats. These are exploration ideas, not part of the first product commitment; the
immediate focus remains a compelling AI-led RPG experience.

### Phones as private game spaces

Sunderfolk is a useful interaction-design reference: its phone app gives each player a controller, hand of
cards, rulebook and inventory while the group plays together. For this platform, phones could similarly provide
private hands, character information, choices and controls, while players interact naturally around the table.
A shared display for maps or other common information is an option to test, not a requirement. The reference
informs the interface; it does not imply the products offer the same experience.

### Design for future game formats

Avoid unnecessarily hard-wiring the underlying platform to RPG-specific concepts such as character sheets, dice
and combat. Over time, reusable building blocks could include cards and decks, shared and player-specific state,
hidden information and controlled reveals, different turn structures and game-specific rules. The host would
coordinate authoritative state and rule outcomes; player devices should receive only the information they are
allowed to see. How to enforce private information and prevent accidental disclosure needs explicit design and
testing.

The scenario editor could later evolve to author and configure experiences using these building blocks. The
team could also explore licensing games and content from publishers beyond tabletop RPGs. Game mechanics, names,
artwork, settings and other content may involve different rights; assess and agree appropriate permissions for
each partnership. Broader format support, commercial demand and the cost of a general-purpose engine remain
hypotheses to validate after the initial RPG experience.

## AI-assisted scenario creation

Players can create **custom scenarios with the help of an AI**, then play them solo or with a group using the AI
DM. A creator might describe a premise, tone, setting and desired style of play, then work with the AI to
develop locations, NPCs, encounters, objectives and possible story developments. The creator retains control and
can review and revise the result before playing.

### Scenario editor: possible capabilities

The ambition is a **powerful editor**, not just a prompt that produces a one-shot adventure. AI assistance
should complement direct, fine-grained creator control.

- **World and lore:** Create locations, factions, histories, secrets and relationships; link them so the DM can
  use a coherent setting.
- **Characters and performance:** Define NPC personalities, motivations, knowledge, relationships and voice
  direction; keep those traits consistent during play.
- **Encounters and rules:** Configure challenges, enemies, rewards, clues and mechanics against a chosen
  ruleset, with checks for missing or incompatible details.
- **Flexible narrative:** Set up situations, triggers and consequences without requiring players to follow a
  single path. Distinguish what the DM knows from what players have discovered.
- **AI-assisted co-creation:** Brainstorm, generate alternatives, expand or revise specific elements, and ask
  the AI to check for inconsistencies. Creators can accept, reject or edit suggestions.
- **Playtesting and iteration:** Preview and playtest a scenario, revise it and track versions. Decide how
  changes interact with an already active campaign.
- **Presentation:** Explore tools for maps, images, handouts, sound and character voices, subject to technical
  and content rights constraints.

These are proposed capabilities to prioritise and validate, not a commitment to ship them all in the first
version. Scenario sharing, sales and creator rights remain open decisions.

The scenario should be saved in a form the game engine and DM can use: selected ruleset, starting situation,
characters, world details and encounter information. During play, the DM responds to player choices rather than
forcing a fixed script, while the engine maintains authoritative state. Validate the scenario for missing
information and rules compatibility before starting.

**Open questions:** How much guidance versus direct editing should creation offer? Can a custom scenario be
paused, edited and resumed safely? Will creators be able to share or sell scenarios, and on what terms? How
should ruleset and setting rights apply? Determine whether creation can run on the same local host and what
device resources it needs; local operation remains the aim.

## Two ways to run a scenario

The platform should support both **a human-led session** and **a fully AI-led session**. The same scenario
editor could create adventures for either mode, subject to testing and any ruleset or content constraints.

- **Human GM:** The GM runs the session, controls the story and makes rulings. The platform can give them a
  private view of scenario material, NPCs, secrets, encounters and game state, alongside player-facing phone
  controls. AI assistance is optional; its role and which suggestions the GM accepts remain under the GM's
  control.
- **AI GM:** The AI runs the session, performs the characters and responds to player choices, supported by
  persistent state and the rules engine. Players can play solo or together in the same room; remote group play
  is a later possibility.

**Design questions:** What should be visible only to a human GM, and what should each player see? How can a GM
override rules, rolls or the recorded state? Can the same scenario be switched between modes or adapted without
exposing secrets? Which AI, voice and automation features should be optional? Test these decisions with actual
GMs and players.

## Proposed architecture

### 1. Player phones: input and individual controls

Each player joins a local session on their own phone. Their device provides personal UI and, with permission,
captures audio and runs speech recognition locally. It sends recognised text and the necessary timing/device
information to the host; keeping raw audio on-device is a design goal to validate. Players can mute or disable
their microphone.

Multiple phones may provide a useful proximity signal: the device that hears a voice most clearly may belong to
the speaker. This is probabilistic, not proof. Phones may hear the same person, pick up the AI DM's speaker, or
capture overlapping voices. Speaker attribution, duplicate detection, echo cancellation and turn-taking require
testing; players should be able to correct mistakes.

### 2. Host device: AI DM and game engine

The AI DM should run on **a player's own mobile device or computer at home**, ideally avoiding per-session cloud
inference costs. Phone-hosted and computer-hosted experiences are both candidates; the minimum supported
hardware is unresolved.

The host would coordinate the session and run:

- **An authoritative game engine and persistent state:** resolves or records rules, dice, combat, character and
  world changes independently of the language model's conversational memory.
- **The AI DM:** interprets player intent, consults game state and rules, proposes actions and narrates
  consequences. State-changing actions must pass through the game engine rather than silently relying on model
  memory.
- **Voice generation and playback:** performs the narrator and characters, ideally with consistent voices
  across sessions.
- **Session coordination:** receives player inputs, reconciles speech events and returns updates to the phones.

Where the emotion model runs, the exact network design, and whether a shared speaker or screen is required
remain to be determined. Fully local operation is the aim; model downloads, updates or any optional online
features need separate decisions.

### Game state and memory: graph-first approach

**Leading candidate for evaluation: Mnestic**, an independently maintained fork of CozoDB. This is a proposed
technology, not a committed production choice. Mnestic combines relational data, graph queries and vector
search in an embedded transactional engine using Datalog. Its Rust crate supports SQLite-backed local storage; a
separate graph server is not required for the embedded architecture.

A graph-oriented world model could represent characters, locations, objects, factions, events, quests, knowledge
and secrets as entities and relationships. For example, a guard's reaction to a player could be informed by
links between the guard, their sister and a past rescue. The rules engine must still validate actions and
determine authoritative outcomes; a graph database does not enforce the game's rules or prevent the AI from
inventing facts by itself.

**Potential uses to validate:**

- **Campaign state and history:** record rolls, decisions, item ownership, NPC relationships and consequences;
  resume consistently after a restart.
- **AI GM recall:** combine graph relationships, keyword search and semantic retrieval to find relevant
  campaign context. Mnestic describes fused retrieval and bounded traversal; measure whether they help on our
  devices and workloads.
- **Knowledge and visibility:** distinguish world truth from what individual characters, players and the GM
  know. Enforce permissions during retrieval and presentation so player-facing outputs do not reveal GM-only
  secrets.
- **Scenario editor:** use the same world model to define and inspect locations, factions, characters, clues,
  triggers and relationships, while keeping scenario definitions and active campaign changes distinct.
- **Historical reasoning:** Mnestic documents bitemporal facts—valid time and transaction time. Explore how
  these support past beliefs, corrections and changing relationships; represent in-world time and character
  knowledge explicitly rather than assuming database timestamps solve them automatically.
- **Provenance:** explore whether Mnestic's derivation and evidence features help explain why the GM retrieved
  a particular fact or conclusion.

**Mobile support is not yet established.** Mnestic's repository says the fork currently ships a Rust crate and
Python binding; the iOS, Android and other binding matrix is inherited from upstream CozoDB for reference.
Build and test the fork's Rust integration and bindings on target iOS and Android devices rather than assuming
upstream support carries across. Verify persistent storage, background/resume behaviour and any
platform-specific packaging constraints.

**Evaluation plan:** Build a small campaign on an iPhone and Android device. Record a dice roll and its
consequences in a transaction; create and traverse NPC relationships; enforce GM/player knowledge boundaries;
restart and recover; and test history, version upgrades, backups and restoration. Measure graph-query latency,
memory, startup time and energy alongside the local AI workload. Compare with an equivalent SQLite-backed graph
model where useful. Vendor benchmarks are encouraging but do not establish performance on our phones or campaign
workload.

Before production, review Mnestic's MPL-2.0 licence and dependencies, project stewardship and release cadence,
security, mobile compatibility, migration and API stability. Its published performance and correctness claims
should be independently tested. Sources: Mnestic project · repository and binding status · fork rationale.

### 3. Speech recognition candidate: Parakeet Unified English

NVIDIA Parakeet Unified English 0.6B is a candidate for local speech-to-text on each player's phone. It
supports English transcription in both streaming and offline modes. Its model card describes streaming
configurations with audio context as low as 160 ms; that is **not** a guarantee of phone-level or end-to-end
conversational latency. It is a 600M-parameter model, and NVIDIA's listed test environment is Linux with NVIDIA
hardware, not phones.

Validate iOS and Android runtime support, streaming conversion, memory, battery, heat, latency and accuracy on
representative devices. In particular, the available sherpa-onnx unified model conversion is documented as
non-streaming only. Test fantasy names, varied accents, overlap and the DM's audio in the room. The model card
permits commercial use under the NVIDIA Open Model License; review its terms before release.

Speech recognition transcribes words. It does not by itself identify the speaker or determine emotion.

## Adaptive experience and GameDataCore technology

The initial concept uses **GameDataCore's existing emotion model on transcribed words**. It may surface
tentative emotional or motivational signals alongside observable player choices; the DM could use those signals
to vary pacing, NPC responses, encounter types or narrative emphasis. For example, if a party consistently
negotiates rather than fights, the adventure might offer more meaningful diplomatic choices without eliminating
combat.

The existing analysis was developed around player feedback, so its transfer to live roleplay must be validated.
Words spoken in character do not necessarily describe the player's real emotional state: "I'm terrified" can be
a performance, enjoyment of tension or actual discomfort. Do not treat an inferred emotion as a diagnosis or as
certain knowledge. Explicit preferences and player controls take precedence over model inference.

### Later research: voice and vocal expression

A separate model to interpret how players sound is a longer-term R&D idea, not a day-one requirement. It will
require a purpose-built training dataset and validation in the intended setting. Define the practical use and
target labels first; collect consented, representative recordings covering varied devices, accents, noise,
overlap, room conditions and acted character voices. Evaluate performance across conditions and distinguish
in-character performance from player experience where possible. Treat predictions as uncertain, provide
opt-out and correction, and establish retention and deletion rules before collecting data.

## Data science and adaptive play

The opportunity is to turn table conversation and game actions into useful evidence for the GM: what happened,
what it may mean, what the game could do next, and whether that change improved the experience. The techniques
below are ideas to explore, not established capabilities. The first experiment prioritises listening and
scenario adaptation with a text-only GM; generated character voices and vocal-expression analysis remain later
work.

### Capture the table: multi-person speech fusion

Use voice activity detection, speech recognition, timestamps and tentative speaker attribution to build a shared
conversation from participating phones. Compare events heard by multiple devices to identify duplicates;
relative microphone levels may be one proximity signal, not proof of identity. Detect or explicitly flag
overlapping speech. When the system is uncertain, retain an unknown speaker or ask for correction rather than
guessing. The participant reading the GM's text aloud must not be mistaken for a new player action.

Measure missed and duplicated speech, transcription quality, attribution errors, overlap handling, end-to-end
latency and device performance in real rooms. Test multiple devices, accents, background noise and
interruptions, with permission from everyone involved. Distant, overlapping speech is a known research
challenge; see the CHiME-8 distant meeting transcription task.

### Understand what was meant

Distinguish, where possible, in-character dialogue, a proposed player action, a rules question, out-of-character
discussion and an explicit preference or boundary. Keep an "unclear" option. "I'm terrified" may describe a
character's performance, not a player's actual discomfort. An explicit player request or boundary takes
precedence over inference.

Adapt GameDataCore's existing snippet segmentation, topic and emotion analysis for evaluation on live roleplay
rather than assuming it transfers from written game feedback. Compare interpretations against participants' own
feedback and maintain model version, evidence and uncertainty. Text-based analysis is the initial focus; a
purpose-trained model for how players sound is separate, later R&D.

### Convert conversation into validated game events

Use entity linking and action extraction to connect references such as "the guard", "he" and a named NPC;
identify the actor, intended action, target and relevant game objects. Distinguish discussion of a possible
action from a commitment to act. For example, "I give the guard the ring and ask for passage" can propose an
item transfer and negotiation; the engine checks possession, resolves any required roll and records the outcome.
Ask for clarification when the action is ambiguous. The GM narrates the engine's result rather than inventing
changes to authoritative state.

### Maintain a living world graph

Represent characters, objects, places, factions, events and relationships so the GM can retrieve relevant
context. For example, a guard might react differently to the party because they previously rescued the guard's
sister. Keep distinct:

- **Established game facts:** what actually happened, including validated rolls and item transfers.
- **Character knowledge:** what a particular NPC or player character knows, including secrets and incorrect
  beliefs.
- **Uncertain interpretations:** tentative signals about interests or experience, which are not authoritative
  facts about people.

Mnestic remains a candidate to evaluate for graph retrieval and history; it does not by itself enforce game
rules or information permissions.

### NPCs that pay attention

NPCs could respond in real time to what player characters are wearing, what they say, how they behave and what
has happened before. A guard might recognise a faction emblem on a cloak, a merchant might react to repeated
bargaining, or a rescued NPC might address the character who helped them. Reactions should reflect each NPC's
own personality, knowledge, relationships and goals: the same emblem might impress one person and alarm
another.

Initially, character appearance comes from the character sheet or established game state, not a camera. "How
they talk" initially means their words and conversational style; interpreting vocal expression requires later
research. NPCs should not be presented as knowing facts they have not learned.

### Interests, preferences and group dynamics

Maintain tentative, revisable evidence about what players and the group choose to do—for example, asking about
ruins in the current scene or repeatedly choosing negotiation over combat. Start with simple counts and time
decay; later explore Bayesian updates and calibrated uncertainty if supported by data. One choice should not
permanently label a person. Use these signals to offer possibilities, not eliminate alternatives, surprise or
player agency. Explicit preferences always take priority.

The GM could also notice when a character has had fewer opportunities to act and create an invitation: "The
symbol on the door resembles something from your past. What do you make of it?" If someone is unsure what to do,
the GM might offer a few possibilities while allowing an entirely different response. Quietness does not
necessarily mean disengagement, and the system should not judge whether someone is "creative enough". Give
players control over spotlight and prompting, including the ability to decline or disable them; test whether
invitations feel welcome or intrusive.

### Narrative pacing and drama management

Explore a narrative planner that tracks open questions, unresolved clues, NPC goals, relationships, tension,
relief and available story opportunities. Given the current state, it could offer a time-sensitive complication
after a long investigation or a quieter character moment after a difficult encounter. It should respect
established facts, creator constraints and player choices rather than forcing a predetermined plot. Research on
planning-based experience managers provides an area to study, not proof that a particular approach will work for
this game.

### Evaluate whether adaptation helps

With participants' consent and agreed retention, record the relevant evidence, interpretation, proposed or
applied adaptation, subsequent player choice and player feedback. For example: the group repeatedly discusses
the guard; the system infers possible interest in negotiation; the GM offers a bargain; players decide whether
to pursue it; afterwards they say whether the change helped.

Compare a baseline that responds to actions without preference-based adaptation, a choice-based approach, and an
approach that also uses text-emotion or motivation signals. Begin with qualitative observations and player
corrections; use controlled comparisons when enough appropriate data is available. Measure enjoyment, agency and
willingness to return rather than assuming longer sessions, more speech or apparent excitement equal a better
experience.

### Scenario editor and playtesting

Later, use graph and rules checks to find disconnected locations, unresolved clues, missing abilities or items
and scenario paths with no prepared response. Simulate combat under explicit rules to explore difficulty ranges,
and compare playtests to find recurring points where groups stall, improvise or bypass content. Simulated
players are not a substitute for real players; creators remain in control of changes.

### Longer-term adaptive learning

A contextual bandit could eventually choose among a small set of permitted interventions—such as a clue, social
opportunity or complication—and learn from appropriately collected player feedback. Defer this until there is
sufficient consented data, an appropriate outcome measure, safety constraints and a sound evaluation design; it
can otherwise optimise the wrong behaviour. Do not infer causal improvement from uncontrolled observation.

### First experiment: practical priorities

1. Capture what the group says, with timestamps and uncertainty about the speaker.
2. Separate in-character dialogue, actual choices and out-of-character discussion where possible.
3. Give the text-only GM character clothing, background and relevant NPC relationships; have a participant read
   its output aloud.
4. Observe whether NPC reactions and scenario adjustments fit the conversation and established state, and
   whether invitations to quieter players feel helpful.
5. Compare the model's interpretations and adaptations with player feedback; record errors, corrections and
   response times under an agreed consent and retention policy.

Participation in a session does not itself grant permission to retain audio or use it for model training. Seek
explicit, separate consent for recording and training; minimise collected data, provide microphone and
participation controls, and support correction and deletion.

## Proposed build approach: first playable slice

**Goal:** First test whether the system can pick up what everyone at the table says and use it to adjust the
scenario in a way players find appropriate and enjoyable. Initially the AI GM responds in text, which a
participant reads aloud; generated GM and NPC voices remain a later goal. Treat this as the discovery plan
for the independent project — sequencing can change as Studio and play tests dictate.

### 1. One small adventure

Create a small original scenario for an initial in-person test with two or three players. Include a clear
situation, a few NPCs and meaningful choices that let the system react to what participants say. The AI GM
outputs text and a participant reads it aloud. Start with a short, practical test and refine the duration after
observing a session.

For the later first playable slice, aim for a 30–45 minute adventure with a mystery or objective and a combat
encounter, playable solo or by two or three people together. Track dice rolls, health, inventory and
consequences; save, close and resume without losing the game state. Adapt encounter balance and pacing for solo
and group play.

Use a small, clearly defined rules scope rather than attempting all of D&D. Decide whether to use an
appropriately licensed ruleset or a simple original one after reviewing the relevant rights. Define acceptance
tests for rolls, combat and save/resume before building.

### 2. Build a thin end-to-end slice

- **Local host:** Start with a player's computer running the session, model, game engine and state, with text
  output read aloud by a participant. Phone hosting remains an explicit goal to investigate; initial computer
  hosting here is a development choice, not a launch decision.
- **Game engine and state:** Own rolls, health, inventory, rules and persistent consequences. The AI requests
  actions; the engine validates and records the results. The AI narrates the game but does not silently own its
  state.
- **AI GM:** Interpret player intent, query relevant state, request game actions and produce written narration
  and NPC dialogue for a participant to read aloud. Generated voices are a later goal.
- **Player phone interface:** Join the local session and show each player a basic sheet, inventory and rolls.
  Start with a lightweight interface before committing to native apps; validate what local-device capabilities it
  can actually support.

Evaluate Mnestic as the leading game-state candidate against a simple SQLite implementation using the engine's
real workload. Compare integration effort, reliability, memory and latency on target devices rather than
relying on unrelated vendor benchmarks.

### 3. Initial experiment: listen and adapt

With informed permission, have two or three people speak naturally around a table, using phones as candidate
microphones and a local host to coordinate. Test whether speech is captured and transcribed, which participant
the system attributes it to, and whether the scenario responds to relevant choices and conversational cues. A
participant reads the AI GM's text aloud instead of generating speech. Test how to distinguish that read-aloud
from new player input, and measure duplicate capture, overlapping speech, background noise and attribution
errors. The exact microphone and speech-recognition setup is a hypothesis to test; players can mute or opt out.

Compare scenario changes against the actual conversation and player feedback. Start with observable choices and
test the text-emotion model's interpretations as tentative signals, not facts. Keep a record of what the system
heard, what it inferred, what changed and where participants had to correct it, subject to consent and agreed
retention. Push-to-talk and typed input are useful comparison or fallback controls, not the primary initial
experiment. Expressive generated GM and NPC voices remain part of the longer-term vision.

### 4. Local feasibility spikes in parallel

- **Local GM and scenario response:** On representative home computers, test whether the model can interpret the
  captured conversation, adjust the scenario, follow the small ruleset and call tools reliably. Measure time
  from the end of player speech to a readable response, along with hardware specifications, memory and response
  quality. Test generated voice separately later.
- **Phone speech recognition:** Test Parakeet Unified English or an alternative on target iOS and Android
  phones. Measure end-to-end latency, transcription accuracy, battery use, heat and platform integration; test
  accents, fantasy terms and room noise.
- **Benchmark alternatives:** Try existing products, including Open Game Master, to understand the experience
  and local hardware trade-offs. Its documented local-model setup calls for a gaming PC with at least 16 GB of
  graphics memory; verify current requirements and performance firsthand.

If local performance is insufficient, a cloud-model comparison can temporarily separate the question "is the
experience fun?" from "can target hardware run it?". This is a research fallback, not a decision to abandon
local-first operation; measure any cloud costs and consent implications separately.

### 5. Test GameDataCore's emotion model

Include the existing text-emotion model in the initial listening-and-adaptation experiment. Compare its
interpretations with player feedback, especially where characters' words differ from the players' actual
feelings. Test a small number of scenario adaptations, such as offering more investigation after repeated
investigative choices; compare changes driven by observable choices with those using inferred signals. Treat
inferences as uncertain and keep them inspectable, not authoritative. Provide an opt-out; explicit player
preferences take precedence. The later vocal-expression model is not required for the first test.

### 6. Discovery sequence and decision gate

A rough six-to-eight-week discovery sprint is a planning starting point only; duration depends on team capacity
and reusable technology.

1. **Define:** Agree the small scenario, target devices, consent and success criteria for listening and
   adaptation. Try competitors where useful.
2. **Listen and adapt:** Test multi-person speech capture and scenario adjustments in the room, with the AI GM's
   written output read aloud by a participant. Run local AI and phone speech feasibility work in parallel.
3. **Build and play:** Extend the experiment into a stateful session with basic phone controls and reliable
   rolls, then test solo and in-person group play.
4. **Evaluate:** Observe people outside the team without coaching. Ask whether they want another session and
   what they would expect to pay; compare the local and any temporary cloud configurations. Consider generated
   GM and NPC voices in a later iteration.

Agree thresholds before testing. Track missed or duplicated speech, attribution mistakes, whether scenario
changes reflect what players said, player corrections, time from speech ending to readable GM response, and
setup failures. As the game engine is added, track state and rules errors; also ask how many participants want
to continue or book another session. Record device specifications and costs. A handful of positive tests is a
reason to keep learning, not proof of a market.

### Defer without losing the vision

For the first slice, the team can author the scenario in a simple structured file. Postpone generated GM and
NPC voices, the full AI-assisted scenario editor, marketplace, subscriptions, licensed multiple systems, remote
play and non-RPG formats until the initial experience has been tested. Keep boundaries flexible enough to
support these later without building a general-purpose platform prematurely.

**Immediate team decisions:** Confirm available game-engineering, mobile and ML capacity; identify owners for
the scenario, speech capture and adaptation work; select representative host and phone devices; agree consent
and measurement practices; and schedule the first in-person listening-and-adaptation test.

## Suggested first validation

### Experiment A: local multi-phone speech

Use two or three phones and a host in a real room, with a participant reading the text GM's output aloud. Test
local transcription, timing, overlapping speech, duplicate suppression, attribution and distinguishing read-aloud
GM text from new player input. Observe whether the scenario adjusts appropriately to what participants say.
Compare actual supported phone and computer configurations. Record response delay, transcription and
attribution errors, quality of adaptations, battery/thermal behaviour and setup friction; define acceptable
thresholds before deciding whether the approach is viable.

### Experiment B: a short playable adventure

After the listening-and-adaptation experiment, create one short adventure with memorable NPCs, exploration, a
consequential combat encounter, tracked rolls, and enough durable state to resume later. Initially the GM writes
its output for a participant to read aloud. Test it with two or three people together and with a solo player,
adapting encounter balance and pacing to each mode. The engine is the source of truth; the DM reads and acts
through it. Start with the smallest rules scope that permits a satisfying session.

Observe whether players can follow and trust the game, whether they need to correct the DM's state, and whether
the group wants to continue. Evaluate generated character voices in a later iteration. Compare phone-hosted and
computer-hosted setups where feasible. Record costs and performance rather than assuming local inference makes
operation free: players still bear hardware, battery and electricity costs, and the business bears distribution
and support costs.

### Experiment C: adaptation from text

Include the text-emotion model in the initial listening-and-adaptation test. Compare its interpretations of
live-session language with player feedback and observe whether adaptations improve the experience or misread
roleplay. Keep explicit player preferences and safety controls available. Do not require the future
vocal-expression model for the first test.

## Commercial model and tabletop partnerships

The proposed platform could combine recurring access with individual purchases:

- **Monthly subscription:** access to a rotating selection of playable scenarios. The size of the selection,
  rotation cadence and what happens to an in-progress campaign when a scenario rotates out are open decisions.
- **One-off scenario purchases:** buy individual adventures outside the rotating selection. Define the access
  period, offline entitlement checks and whether purchased adventures remain playable after a subscription ends.
- **Licensed tabletop systems:** explore agreements to use mechanics, rules and settings from a variety of
  tabletop RPGs beyond D&D, including *Blades in the Dark* and *MÖRK BORG*. Confirm editions, rights holders
  and licence terms before approaching partners or describing supported games.

A system-agnostic game engine could potentially support multiple rulesets, while scenario content and settings
are packaged separately. This is an architectural hypothesis, not an established capability. Each system would
need rules implementation, content integration, testing and a suitable rights assessment. Rules, trademarks,
artwork, settings and specific written content may have different protections or licensing terms; do not assume
one licence covers them all.

### Commercial questions to validate

- Will groups pay a recurring fee for changing adventures, purchase individual scenarios, or prefer another
  model? Is the customer an individual, a household or the whole group?
- Can the team produce or license a sustainable flow of scenarios with sufficient quality, margin and repeat
  play?
- What value and commercial terms would publishers and creators need to participate, including payment,
  attribution, approvals and support?
- Does a broader selection of rulesets attract new players without diluting the first playable experience?
- How can the product honour purchased content and campaign continuity while remaining usable locally and, where
  intended, offline?

The broader consumer market and investment potential are working hypotheses. Compare the realistically
reachable, paying audience and the cost of acquiring and retaining players with the existing business before
treating either claim as established.

## Key risks and open decisions

- **On-device feasibility:** Can the host run the DM and expressive voices responsively while player phones
  handle local transcription? Which iOS/Android devices and computers are supported?
- **Room audio:** Can proximity, echo suppression and turn-taking work reliably enough in a noisy shared room
  without intrusive setup?
- **Consistency and rules:** How are dice, state changes, combat and corrections validated? Which rules and
  content are in scope for the first test?
- **Adaptation quality:** Does the existing text model generalise from feedback to roleplay? Do adaptations
  improve play without undermining agency or creative surprise?
- **Privacy and safety:** What is stored, where, for how long, and under whose control? What happens when a
  player opts out or requests deletion?
- **Commercial viability:** Who pays, for what, and how often? Would groups choose this over existing ways to
  play? Willingness to pay and repeat use are not yet established.
- **Rights and licensing:** Review applicable tabletop rules, game content, trademarks, voice/model licences
  and distribution terms before commercial release; do not assume a D&D-branded product or all rules content can
  be used without permission.
- **Product scope:** Is phone hosting mandatory at launch, or can computer hosting come first? Are rolls
  player-triggered, automatic or both? What shared display, if any, is needed?
- **Future remote play:** How will authentication, synchronisation and privacy change when players are not on
  the same local network?

## Possible next step

Agree the target devices, small scenario and test criteria, then run an in-person experiment to see whether the
system can capture everyone's speech and adapt the scenario. Have a participant read the AI GM's text aloud
initially. Build towards a stateful session before investing in a full platform, generated character voices or
a dedicated vocal-expression model.
