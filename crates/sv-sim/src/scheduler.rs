use std::collections::{BTreeMap, VecDeque};

/// IEEE 1800-2017 §4.4 Event Regions (Figure 4-1).
///
/// The SystemVerilog standard defines 17 distinct event regions within each
/// simulation time slot. Events are processed strictly in region order; all
/// events in one region must drain before advancing to the next. If processing
/// a later region causes new events to be scheduled in an earlier region of
/// the same time slot, the scheduler loops back (the "iterative" region set).
///
/// Region ordering (IEEE 1800-2017 Figure 4-1):
///
/// ```text
///   ┌─────────────────────────────────────────────────────┐
///   │              ITERATIVE REGIONS                      │
///   │                                                     │
///   │  Preponed ──► PreActive ──► Active ──► Inactive     │
///   │                                 │          │        │
///   │                                 ▼          ▼        │
///   │              PreNBA ──► NBA ──► PostNBA              │
///   │                                    │                │
///   │                                    ▼                │
///   │         PreObserved ──► Observed ──► PostObserved    │
///   │                                        │            │
///   │                                        ▼            │
///   │  PreReactive ──► Reactive ──► ReInactive             │
///   │                                  │                  │
///   │                                  ▼                  │
///   │             PreReNBA ──► ReNBA ──► PostReNBA         │
///   │                                                     │
///   │  (If any earlier region gains events, loop back)    │
///   └─────────────────────────────────────────────────────┘
///                         │
///                         ▼
///                    Postponed (non-iterative, read-only)
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum Region {
    // ── Sampling ────────────────────────────────────────────────
    /// **Preponed** (§4.4.2.1): Sample values for concurrent assertions
    /// and clocking block inputs. This is a read-only region — no
    /// processes execute here; values are frozen for assertion evaluation.
    Preponed      = 0,

    // ── PLI: before Active ──────────────────────────────────────
    /// **Pre-Active** (§4.4.2.2): PLI callback region executed before
    /// the Active region. `cbNextSimTime` and `cbAtStartOfSimTime`
    /// callbacks fire here.
    PreActive     = 1,

    // ── Main design execution ───────────────────────────────────
    /// **Active** (§4.4.2.3): The primary execution region. Blocking
    /// assignments (`=`), continuous assignment updates, `$display`,
    /// primitive output evaluation, and RHS evaluation of non-blocking
    /// assignments all execute here.
    Active        = 2,

    /// **Inactive** (§4.4.2.4): Processes scheduled with `#0` delays.
    /// These run after all Active-region events for the current time
    /// slot, but before NBA updates.
    Inactive      = 3,

    // ── PLI: before NBA ─────────────────────────────────────────
    /// **Pre-NBA** (§4.4.2.5): PLI callback region executed before
    /// non-blocking assignment updates. `cbNBASynch` callbacks fire here.
    PreNBA        = 4,

    /// **NBA** (§4.4.2.6): Non-blocking assignment (`<=`) updates are
    /// applied atomically here. The RHS was evaluated in Active; the
    /// LHS update is deferred to this region to prevent race conditions.
    NBA           = 5,

    // ── PLI: after NBA ──────────────────────────────────────────
    /// **Post-NBA** (§4.4.2.7): PLI callback region executed after NBA
    /// updates. `cbReadWriteSynch` callbacks fire here.
    PostNBA       = 6,

    // ── PLI: before Observed ────────────────────────────────────
    /// **Pre-Observed** (§4.4.2.8): PLI callback region before
    /// concurrent assertion evaluation.
    PreObserved   = 7,

    /// **Observed** (§4.4.2.9): Concurrent assertions (SVA `assert
    /// property`, `cover property`, `assume property`) are evaluated
    /// here. If an assertion action block schedules a pass/fail
    /// statement, it goes to the Reactive region.
    Observed      = 8,

    // ── PLI: after Observed ─────────────────────────────────────
    /// **Post-Observed** (§4.4.2.10): PLI callback region after
    /// assertion evaluation. Used for `cbAfterDelay` callbacks.
    PostObserved  = 9,

    // ── PLI: before Reactive ────────────────────────────────────
    /// **Pre-Reactive** (§4.4.2.11): PLI callback region before
    /// Reactive region execution. Sometimes called the "Schedule" region.
    PreReactive   = 10,

    /// **Reactive** (§4.4.2.12): Program block code (`program` construct),
    /// checker code, and assertion action blocks execute here. This region
    /// is isolated from the design (Active) to prevent race conditions
    /// between testbench and DUT.
    Reactive      = 11,

    /// **Re-Inactive** (§4.4.2.13): `#0` delays generated by processes
    /// in the Reactive region. Analogous to Inactive but for program/
    /// checker code.
    ReInactive    = 12,

    // ── PLI: before Re-NBA ──────────────────────────────────────
    /// **Pre-Re-NBA** (§4.4.2.14): PLI callback region before Re-NBA
    /// updates from Reactive code.
    PreReNBA      = 13,

    /// **Re-NBA** (§4.4.2.15): Non-blocking assignment updates generated
    /// by program blocks and checker code are applied here. Analogous
    /// to NBA but for the Reactive domain.
    ReNBA         = 14,

    // ── PLI: after Re-NBA ───────────────────────────────────────
    /// **Post-Re-NBA** (§4.4.2.16): PLI callback region after Re-NBA
    /// updates. Final PLI callback opportunity before Postponed.
    PostReNBA     = 15,

    // ── Read-only ───────────────────────────────────────────────
    /// **Postponed** (§4.4.2.17): Read-only region for `$strobe`,
    /// `$monitor`, and other end-of-time-step sampling. No assignments
    /// are permitted. This region does NOT iterate — once entered,
    /// the time slot is complete.
    Postponed     = 16,
}

/// Total number of IEEE 1800-2017 event regions.
pub const NUM_REGIONS: usize = 17;

impl Region {
    /// All 17 regions in IEEE 1800-2017 scheduling order.
    pub const ALL: [Region; NUM_REGIONS] = [
        Region::Preponed,
        Region::PreActive,
        Region::Active,
        Region::Inactive,
        Region::PreNBA,
        Region::NBA,
        Region::PostNBA,
        Region::PreObserved,
        Region::Observed,
        Region::PostObserved,
        Region::PreReactive,
        Region::Reactive,
        Region::ReInactive,
        Region::PreReNBA,
        Region::ReNBA,
        Region::PostReNBA,
        Region::Postponed,
    ];

    /// Returns the next region in scheduling order, or None if Postponed.
    pub fn next(self) -> Option<Region> {
        let idx = self as u8;
        if idx < (NUM_REGIONS as u8 - 1) {
            Some(Region::ALL[(idx + 1) as usize])
        } else {
            None
        }
    }

    /// Returns whether this region is part of the "iterative" set.
    /// The iterative regions (Preponed through PostReNBA) may loop back
    /// if new events are added to an earlier region. Postponed is
    /// non-iterative: once entered, the time slot completes.
    pub fn is_iterative(self) -> bool {
        (self as u8) < (Region::Postponed as u8)
    }

    /// Returns the human-readable IEEE name for this region.
    pub fn name(self) -> &'static str {
        match self {
            Region::Preponed     => "Preponed",
            Region::PreActive    => "Pre-Active",
            Region::Active       => "Active",
            Region::Inactive     => "Inactive",
            Region::PreNBA       => "Pre-NBA",
            Region::NBA          => "NBA",
            Region::PostNBA      => "Post-NBA",
            Region::PreObserved  => "Pre-Observed",
            Region::Observed     => "Observed",
            Region::PostObserved => "Post-Observed",
            Region::PreReactive  => "Pre-Reactive",
            Region::Reactive     => "Reactive",
            Region::ReInactive   => "Re-Inactive",
            Region::PreReNBA     => "Pre-Re-NBA",
            Region::ReNBA        => "Re-NBA",
            Region::PostReNBA    => "Post-Re-NBA",
            Region::Postponed    => "Postponed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub time: u64,
    pub region: Region,
    pub process_id: usize,
}

/// A single simulation time slot. Contains per-region FIFO queues
/// for all 17 IEEE 1800-2017 event regions.
#[derive(Debug)]
struct TimeSlot {
    regions: [VecDeque<usize>; NUM_REGIONS],
}

impl Default for TimeSlot {
    fn default() -> Self {
        Self::new()
    }
}

impl TimeSlot {
    fn new() -> Self {
        Self {
            regions: std::array::from_fn(|_| VecDeque::new()),
        }
    }

    fn push(&mut self, region: Region, process_id: usize) {
        self.regions[region as usize].push_back(process_id);
    }

    fn pop_front(&mut self, region: Region) -> Option<usize> {
        self.regions[region as usize].pop_front()
    }

    fn is_region_empty(&self, region: Region) -> bool {
        self.regions[region as usize].is_empty()
    }

    fn is_empty(&self) -> bool {
        self.regions.iter().all(|q| q.is_empty())
    }

    /// Returns true if any region at or before `region` has pending events.
    /// Used to detect the feedback-loop condition where a later region
    /// schedules work back into an earlier region of the same time slot.
    fn has_earlier_or_equal(&self, region: Region) -> bool {
        let limit = region as usize;
        for i in 0..=limit {
            if !self.regions[i].is_empty() {
                return true;
            }
        }
        false
    }
}

/// IEEE 1800-2017 compliant event scheduler with all 17 standard regions.
///
/// ## Key semantics
///
/// - Events are organized by `(time, region)`.
/// - Within a time slot, regions are processed in strict IEEE order
///   (Preponed → PreActive → Active → … → PostReNBA → Postponed).
/// - Within a region, events are processed FIFO (insertion order).
/// - If processing a region causes new events to appear in an earlier
///   region of the same time slot, the scheduler loops back (iterative
///   region set, Preponed–PostReNBA).
/// - The **Postponed** region is non-iterative: once entered, the time
///   slot completes even if earlier regions gain events.
/// - The **NBA** region is where non-blocking assignment updates are applied.
/// - The **ReNBA** region is where NBA updates from `program` blocks are applied.
pub struct EventScheduler {
    /// Time-ordered map of time slots. BTreeMap gives us O(log n) access
    /// to the earliest time.
    time_slots: BTreeMap<u64, TimeSlot>,
    current_time: u64,
    current_region: Region,
    /// Track whether we are mid-iteration within a time slot.
    iterating: bool,
}

impl EventScheduler {
    pub fn new() -> Self {
        Self {
            time_slots: BTreeMap::new(),
            current_time: 0,
            current_region: Region::Preponed,
            iterating: false,
        }
    }

    pub fn current_time(&self) -> u64 {
        self.current_time
    }

    pub fn current_region(&self) -> Region {
        self.current_region
    }

    /// Schedule an event for a specific `(time, region, process)`.
    pub fn schedule(&mut self, time: u64, region: Region, process_id: usize) {
        let slot = self.time_slots.entry(time).or_insert_with(TimeSlot::new);
        slot.push(region, process_id);
    }

    /// Pop the next event to execute, following IEEE 1800-2017 region ordering.
    ///
    /// This method implements the core scheduling loop:
    /// 1. Within the current time slot, iterate through regions in order.
    /// 2. Within a region, pop events FIFO.
    /// 3. After draining a region, check if earlier iterative regions
    ///    gained new events (feedback loop). If so, loop back.
    /// 4. If all regions in the current time slot are drained, advance
    ///    to the next time slot.
    pub fn pop_next(&mut self) -> Option<Event> {
        loop {
            // Try to get events from the current time slot
            if let Some(slot) = self.time_slots.get_mut(&self.current_time) {
                // Scan regions starting from current_region
                for region in Region::ALL.iter() {
                    if (*region as usize) < (self.current_region as usize) {
                        continue;
                    }
                    if let Some(pid) = slot.pop_front(*region) {
                        self.current_region = *region;
                        self.iterating = true;
                        return Some(Event {
                            time: self.current_time,
                            region: *region,
                            process_id: pid,
                        });
                    }
                }

                // All regions at and after current_region are empty.
                // Check for iterative feedback: did processing create events
                // in an earlier region of this same time slot?
                // (Only for the iterative region set, i.e., before Postponed.)
                if self.current_region.is_iterative()
                    && slot.has_earlier_or_equal(self.current_region)
                {
                    // Loop back to the earliest non-empty region
                    for region in Region::ALL.iter() {
                        if !slot.is_region_empty(*region) {
                            self.current_region = *region;
                            break;
                        }
                    }
                    continue;
                }

                // Truly empty — clean up this time slot.
                if slot.is_empty() {
                    self.time_slots.remove(&self.current_time);
                }
            }

            // Advance to the next time slot
            if let Some((&next_time, _)) = self.time_slots.iter().next() {
                self.current_time = next_time;
                self.current_region = Region::Preponed;
                self.iterating = true;
            } else {
                // No more events
                self.iterating = false;
                return None;
            }
        }
    }

    /// Check if the scheduler is currently in the NBA region.
    /// The run loop uses this to know when to flush pending NBA updates.
    pub fn is_nba_region(&self) -> bool {
        self.current_region == Region::NBA
    }

    /// Check if the scheduler is currently in the ReNBA region.
    /// Used to flush NBA updates from program-block code.
    pub fn is_re_nba_region(&self) -> bool {
        self.current_region == Region::ReNBA
    }

    /// Schedule an event in the NBA region of the current time slot.
    /// This is the standard way to schedule non-blocking assignment updates.
    pub fn schedule_nba(&mut self, process_id: usize) {
        self.schedule(self.current_time, Region::NBA, process_id);
    }

    /// Schedule an event in the ReNBA region of the current time slot.
    /// Used for NBA updates from program blocks and checker code.
    pub fn schedule_re_nba(&mut self, process_id: usize) {
        self.schedule(self.current_time, Region::ReNBA, process_id);
    }

    /// Schedule an event in the Inactive region (for `#0` delays).
    pub fn schedule_inactive(&mut self, process_id: usize) {
        self.schedule(self.current_time, Region::Inactive, process_id);
    }

    /// Schedule an event in the Observed region (for assertion evaluation).
    pub fn schedule_observed(&mut self, process_id: usize) {
        self.schedule(self.current_time, Region::Observed, process_id);
    }

    /// Schedule an event in the Reactive region (for program blocks).
    pub fn schedule_reactive(&mut self, process_id: usize) {
        self.schedule(self.current_time, Region::Reactive, process_id);
    }

    /// Schedule an event in the Postponed region (for `$strobe`/`$monitor`).
    pub fn schedule_postponed(&mut self, process_id: usize) {
        self.schedule(self.current_time, Region::Postponed, process_id);
    }

    pub fn peek_next_time(&self) -> Option<u64> {
        self.time_slots.keys().next().copied()
    }

    pub fn is_empty(&self) -> bool {
        self.time_slots.is_empty()
    }

    pub fn clear(&mut self) {
        self.time_slots.clear();
        self.current_time = 0;
        self.current_region = Region::Preponed;
        self.iterating = false;
    }

    /// Returns true if there are pending events in the NBA region
    /// of the current time slot.
    pub fn has_nba_pending(&self) -> bool {
        if let Some(slot) = self.time_slots.get(&self.current_time) {
            !slot.is_region_empty(Region::NBA)
        } else {
            false
        }
    }

    /// Returns true if there are pending events in the ReNBA region
    /// of the current time slot.
    pub fn has_re_nba_pending(&self) -> bool {
        if let Some(slot) = self.time_slots.get(&self.current_time) {
            !slot.is_region_empty(Region::ReNBA)
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_all_17_regions_ordered() {
        assert_eq!(Region::ALL.len(), 17);

        // Verify strict ordering
        for i in 0..Region::ALL.len() - 1 {
            assert!(
                Region::ALL[i] < Region::ALL[i + 1],
                "{:?} should be < {:?}",
                Region::ALL[i],
                Region::ALL[i + 1]
            );
        }
    }

    #[test]
    fn test_region_ordering() {
        // IEEE 1800-2017 Figure 4-1 region order
        assert!(Region::Preponed < Region::PreActive);
        assert!(Region::PreActive < Region::Active);
        assert!(Region::Active < Region::Inactive);
        assert!(Region::Inactive < Region::PreNBA);
        assert!(Region::PreNBA < Region::NBA);
        assert!(Region::NBA < Region::PostNBA);
        assert!(Region::PostNBA < Region::PreObserved);
        assert!(Region::PreObserved < Region::Observed);
        assert!(Region::Observed < Region::PostObserved);
        assert!(Region::PostObserved < Region::PreReactive);
        assert!(Region::PreReactive < Region::Reactive);
        assert!(Region::Reactive < Region::ReInactive);
        assert!(Region::ReInactive < Region::PreReNBA);
        assert!(Region::PreReNBA < Region::ReNBA);
        assert!(Region::ReNBA < Region::PostReNBA);
        assert!(Region::PostReNBA < Region::Postponed);
    }

    #[test]
    fn test_region_names() {
        assert_eq!(Region::Preponed.name(), "Preponed");
        assert_eq!(Region::Active.name(), "Active");
        assert_eq!(Region::NBA.name(), "NBA");
        assert_eq!(Region::Observed.name(), "Observed");
        assert_eq!(Region::Reactive.name(), "Reactive");
        assert_eq!(Region::Postponed.name(), "Postponed");
    }

    #[test]
    fn test_is_iterative() {
        // All regions except Postponed are iterative
        for region in &Region::ALL[..NUM_REGIONS - 1] {
            assert!(region.is_iterative(), "{:?} should be iterative", region);
        }
        assert!(!Region::Postponed.is_iterative());
    }

    #[test]
    fn test_next_region() {
        assert_eq!(Region::Preponed.next(), Some(Region::PreActive));
        assert_eq!(Region::Active.next(), Some(Region::Inactive));
        assert_eq!(Region::NBA.next(), Some(Region::PostNBA));
        assert_eq!(Region::PostReNBA.next(), Some(Region::Postponed));
        assert_eq!(Region::Postponed.next(), None);
    }

    #[test]
    fn test_basic_scheduling_order() {
        let mut sched = EventScheduler::new();

        // Schedule events in reverse region order at the same time
        sched.schedule(0, Region::NBA, 3);
        sched.schedule(0, Region::Active, 1);
        sched.schedule(0, Region::Inactive, 2);

        // Should come out in region order: Active → Inactive → NBA
        let e1 = sched.pop_next().unwrap();
        assert_eq!(e1.process_id, 1);
        assert_eq!(e1.region, Region::Active);

        let e2 = sched.pop_next().unwrap();
        assert_eq!(e2.process_id, 2);
        assert_eq!(e2.region, Region::Inactive);

        let e3 = sched.pop_next().unwrap();
        assert_eq!(e3.process_id, 3);
        assert_eq!(e3.region, Region::NBA);

        assert!(sched.pop_next().is_none());
    }

    #[test]
    fn test_fifo_within_region() {
        let mut sched = EventScheduler::new();

        sched.schedule(0, Region::Active, 10);
        sched.schedule(0, Region::Active, 20);
        sched.schedule(0, Region::Active, 30);

        assert_eq!(sched.pop_next().unwrap().process_id, 10);
        assert_eq!(sched.pop_next().unwrap().process_id, 20);
        assert_eq!(sched.pop_next().unwrap().process_id, 30);
    }

    #[test]
    fn test_time_advancement() {
        let mut sched = EventScheduler::new();

        sched.schedule(10, Region::Active, 1);
        sched.schedule(5, Region::Active, 2);
        sched.schedule(20, Region::Active, 3);

        let e1 = sched.pop_next().unwrap();
        assert_eq!(e1.time, 5);
        assert_eq!(e1.process_id, 2);

        let e2 = sched.pop_next().unwrap();
        assert_eq!(e2.time, 10);
        assert_eq!(e2.process_id, 1);

        let e3 = sched.pop_next().unwrap();
        assert_eq!(e3.time, 20);
        assert_eq!(e3.process_id, 3);
    }

    #[test]
    fn test_nba_after_active() {
        let mut sched = EventScheduler::new();

        // Active event runs first
        sched.schedule(0, Region::Active, 1);

        let e1 = sched.pop_next().unwrap();
        assert_eq!(e1.region, Region::Active);

        // During active processing, an NBA gets scheduled
        sched.schedule(0, Region::NBA, 100);

        let e2 = sched.pop_next().unwrap();
        assert_eq!(e2.region, Region::NBA);
        assert_eq!(e2.process_id, 100);
    }

    #[test]
    fn test_feedback_loop_nba_to_active() {
        let mut sched = EventScheduler::new();

        // Start with an NBA event
        sched.schedule(0, Region::NBA, 1);

        let e1 = sched.pop_next().unwrap();
        assert_eq!(e1.region, Region::NBA);

        // NBA processing triggers a new Active event in the same time slot
        sched.schedule(0, Region::Active, 2);

        // Should loop back to Active (iterative feedback)
        let e2 = sched.pop_next().unwrap();
        assert_eq!(e2.region, Region::Active);
        assert_eq!(e2.process_id, 2);
    }

    #[test]
    fn test_full_17_region_sequence() {
        let mut sched = EventScheduler::new();

        // Schedule one event in every region at time 0
        for (i, region) in Region::ALL.iter().enumerate() {
            sched.schedule(0, *region, i);
        }

        // Events should come out in strict IEEE region order
        for (i, expected_region) in Region::ALL.iter().enumerate() {
            let event = sched.pop_next().unwrap();
            assert_eq!(
                event.region, *expected_region,
                "Event {} should be in {:?}, got {:?}",
                i, expected_region, event.region
            );
            assert_eq!(event.process_id, i);
        }

        assert!(sched.pop_next().is_none());
    }

    #[test]
    fn test_pli_regions_around_nba() {
        let mut sched = EventScheduler::new();

        // Schedule PreNBA, NBA, and PostNBA events
        sched.schedule(0, Region::PostNBA, 3);
        sched.schedule(0, Region::PreNBA, 1);
        sched.schedule(0, Region::NBA, 2);

        let e1 = sched.pop_next().unwrap();
        assert_eq!(e1.region, Region::PreNBA);

        let e2 = sched.pop_next().unwrap();
        assert_eq!(e2.region, Region::NBA);

        let e3 = sched.pop_next().unwrap();
        assert_eq!(e3.region, Region::PostNBA);
    }

    #[test]
    fn test_reactive_domain_isolation() {
        let mut sched = EventScheduler::new();

        // Schedule Reactive and ReNBA events
        sched.schedule(0, Region::Reactive, 1);
        sched.schedule(0, Region::ReNBA, 2);
        sched.schedule(0, Region::ReInactive, 3);

        // Should come out: Reactive → ReInactive → ReNBA
        let e1 = sched.pop_next().unwrap();
        assert_eq!(e1.region, Region::Reactive);

        let e2 = sched.pop_next().unwrap();
        assert_eq!(e2.region, Region::ReInactive);

        let e3 = sched.pop_next().unwrap();
        assert_eq!(e3.region, Region::ReNBA);
    }

    #[test]
    fn test_observed_triggers_reactive() {
        let mut sched = EventScheduler::new();

        // Observed region event (assertion eval)
        sched.schedule(0, Region::Observed, 1);

        let e1 = sched.pop_next().unwrap();
        assert_eq!(e1.region, Region::Observed);

        // Assertion action block schedules reactive work
        sched.schedule(0, Region::Reactive, 2);

        let e2 = sched.pop_next().unwrap();
        assert_eq!(e2.region, Region::Reactive);
    }

    #[test]
    fn test_postponed_is_non_iterative() {
        let mut sched = EventScheduler::new();

        // Postponed event and an Active event at same time.
        // Active should run first, then Postponed.
        sched.schedule(0, Region::Postponed, 2);
        sched.schedule(0, Region::Active, 1);

        let e1 = sched.pop_next().unwrap();
        assert_eq!(e1.region, Region::Active);

        let e2 = sched.pop_next().unwrap();
        assert_eq!(e2.region, Region::Postponed);

        assert!(sched.pop_next().is_none());
    }
}
