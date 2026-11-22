//! Machine: flat (total), CSP / partial, hierarchical, orthogonal, partial + inter-proc.
//!
//! Live demo. Same machines the library ships. Output is computed, not canned.

use crate::automatic::DrainFailure;
use crate::connection::policy::{ConnEvent, CONNECTION_WATCHDOG_MS};
use crate::connection::Connection;
use crate::door::policy::{DoorEvent, LatchEvent, SwingEvent};
use crate::door::{DoorActuator, DoorSystem};
use crate::file_protocol::policy::FileEvent;
use crate::file_protocol::{FileOp, FileProtocol};
use crate::player::policy::{PlayerEvent, PlayerState, TRACK_DURATION_MS};
use crate::player::PlayerEngagement;
use crate::traffic::policy::{LightEvent, LightState, DWELL_GREEN_MS, LIGHT_DWELL_ID};
use crate::traffic::TrafficLight;

pub fn demo_text() -> Result<String, DrainFailure> {
    let mut out = String::new();
    let mut line = |text: String| {
        out.push_str(&text);
        out.push('\n');
    };

    line("=== fsm-patterns-rust demo ===".into());

    let mut light = TrafficLight::new();
    light.handle(LightEvent::Tick)?;
    light.clock.advance(DWELL_GREEN_MS);
    let _fired = light.fire_due_timeouts()?;
    let after_dwell = light.state;
    line(format!(
        "After the green dwell fires, the light is {}; still Green: {}.",
        after_dwell.label(),
        after_dwell == LightState::Green
    ));
    light.handle(LightEvent::Emergency)?;
    let dwell_pending = light
        .timers
        .pending()
        .iter()
        .any(|t| t.id == LIGHT_DWELL_ID);
    line(format!(
        "After Emergency, the light is {} and a dwell is pending: {}.",
        light.state.label(),
        dwell_pending
    ));

    let mut file = FileProtocol::new();
    file.offer(FileEvent::Read);
    line(format!(
        "A file Read while closed records {} file operations.",
        file.ops.len()
    ));
    file.offer(FileEvent::Open);
    file.offer(FileEvent::Read);
    file.offer(FileEvent::Close);
    let ops: Vec<&str> = file
        .ops
        .items()
        .iter()
        .map(|op: &FileOp| op.label())
        .collect();
    line(format!(
        "After Open, Read, and Close the session is {} and ops are {}.",
        file.state.label(),
        ops.join(",")
    ));

    let mut door = DoorSystem::new();
    door.handle(DoorEvent::Swing(SwingEvent::OpenDoor));
    line(format!(
        "Door Open while locked records {} actuators.",
        door.actuators.len()
    ));
    door.handle(DoorEvent::Latch(LatchEvent::Unlock));
    door.handle(DoorEvent::Swing(SwingEvent::OpenDoor));
    let actuators: Vec<&str> = door
        .actuators
        .items()
        .iter()
        .map(|a: &DoorActuator| a.label())
        .collect();
    line(format!(
        "Unlock then Open records actuators {}.",
        actuators.join(",")
    ));

    let mut conn = Connection::new();
    conn.handle(ConnEvent::Connect);
    conn.clock.advance(CONNECTION_WATCHDOG_MS);
    let _fired = conn.fire_due_timeouts();
    line(format!(
        "Connection watchdog fire ends {}.",
        conn.state.name()
    ));

    let mut fresh = PlayerEngagement::new("fresh-idle");
    let refused = fresh.engage(PlayerEvent::Pause);
    line(format!(
        "Player Pause on a fresh Idle engagement accepted={} delivered={}.",
        refused.accepted,
        refused.delivered.len()
    ));

    let mut a = PlayerEngagement::new("a");
    let mut b = PlayerEngagement::new("b");
    a.engage(PlayerEvent::Play);
    b.engage(PlayerEvent::Play);
    a.engage(PlayerEvent::Pause);
    line(format!(
        "After one of two playing sessions pauses, A is {} and B is {}.",
        a.state().unwrap_or(PlayerState::Idle).label(),
        b.state().unwrap_or(PlayerState::Idle).label()
    ));

    let mut tracked = PlayerEngagement::new("track");
    tracked.engage(PlayerEvent::Play);
    tracked.clock.advance(TRACK_DURATION_MS);
    let fired = tracked.fire_due_timeouts();
    line(format!(
        "Track-end re-entry accepted={} state={}.",
        fired.first().map(|f| f.result.accepted).unwrap_or(false),
        tracked.state().unwrap_or(PlayerState::Idle).label()
    ));

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_text_shows_the_live_sample_facts() {
        let text = demo_text().expect("broken policy: traffic light automatic drain failed");
        let again = demo_text().expect("broken policy: traffic light automatic drain failed");
        assert_eq!(text, again);
        assert!(
            text.contains("After the green dwell fires, the light is Yellow; still Green: false.")
        );
        assert!(text.contains("After Emergency, the light is Red and a dwell is pending: true."));
        assert!(text.contains("A file Read while closed records 0 file operations."));
        assert!(text.contains("After Open, Read, and Close the session is Closed"));
        assert!(text.contains("Door Open while locked records 0 actuators."));
        assert!(text.contains("Unlock then Open records actuators EnergizeStrike,SoundChime."));
        assert!(text.contains("Connection watchdog fire ends Offline."));
        assert!(
            text.contains("Player Pause on a fresh Idle engagement accepted=false delivered=0.")
        );
        assert!(text
            .contains("After one of two playing sessions pauses, A is Paused and B is Playing."));
    }
}
