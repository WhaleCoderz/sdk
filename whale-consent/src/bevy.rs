//! The Bevy layer (feature `bevy`): each answer of UMP as a message, each
//! fact of its failure trail as another, the game's calm as a resource, and
//! the stop while a form is on screen (`hold`).

use std::sync::atomic::Ordering;

use ::bevy::prelude::*;

use crate::shared::CALM;
use crate::{Failure, Signals, hold, take_answer, take_failure};

/// Reads Java's answers (`ConsentAnswered`) and failures (`ConsentFailed`)
/// every frame, passes the game's `Calm` on to Java and holds the loop
/// while a form is on screen.
pub struct ConsentPlugin;

/// A new answer of UMP, once per answer (the newest, when two came between
/// frames). The game passes it on to each SDK.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConsentAnswered(pub Signals);

/// A fact of UMP's failure trail (a failed call, or a step that got through
/// after failing), each one once and in order; the game writes them in its
/// crash reports.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConsentFailed(pub Failure);

/// The game stopped for a form (`true`, triggered in the frame of the
/// stop, before the loop waits) or goes on after it (`false`). Each stop
/// once; an observer answers it (#987: the game keeps it as the stage its
/// process reached).
#[derive(Event, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConsentHeld(pub bool);

/// The game is calm: a consent form may open on its own (the menu, a
/// loading screen, the end of a run), never over a fight. The game writes
/// it; it starts `false`, so a form waits until the game says so. A form
/// that waited opens as soon as it turns `true`. The player's tap on the
/// privacy button opens one anywhere. Write it with `set_if_neq` (or only
/// on a change): every write, equal or not, calls Java.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Calm(pub bool);

impl Plugin for ConsentPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<ConsentAnswered>()
            .add_message::<ConsentFailed>()
            .init_resource::<Calm>()
            .add_systems(PreUpdate, (read_answer, read_failures))
            .add_systems(PostUpdate, follow_calm);
        hold::plugin(app);
    }
}

fn read_answer(mut answered: MessageWriter<ConsentAnswered>) {
    if let Some(signals) = take_answer() {
        answered.write(ConsentAnswered(signals));
    }
}

/// Every failure since the last frame, oldest first.
fn read_failures(mut failed: MessageWriter<ConsentFailed>) {
    while let Some(failure) = take_failure() {
        failed.write(ConsentFailed(failure));
    }
}

/// Keeps Java's view of the calm on the resource and, when the game turns
/// calm, tells Java: a form that waited opens now.
fn follow_calm(calm: Res<Calm>) {
    if !calm.is_changed() {
        return;
    }
    CALM.store(calm.0, Ordering::Release);
    if calm.0 {
        #[cfg(target_os = "android")]
        crate::android::calm();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::form_now_here;
    use crate::{Status, Step, answer, record_failure, serial};

    #[derive(Resource, Default)]
    struct Seen(Vec<Signals>);

    #[derive(Resource, Default)]
    struct Failures(Vec<Failure>);

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(ConsentPlugin)
            .init_resource::<Seen>()
            .init_resource::<Failures>()
            .add_systems(
                Update,
                |mut answered: MessageReader<ConsentAnswered>, mut seen: ResMut<Seen>| {
                    seen.0.extend(answered.read().map(|ConsentAnswered(s)| *s));
                },
            )
            .add_systems(
                Update,
                |mut failed: MessageReader<ConsentFailed>, mut seen: ResMut<Failures>| {
                    seen.0.extend(failed.read().map(|ConsentFailed(f)| *f));
                },
            );
        app
    }

    fn signals(status: Status) -> Signals {
        Signals {
            status,
            analytics_storage: false,
            ad_storage: false,
            ad_user_data: false,
            ad_personalization: false,
            can_request_ads: false,
            privacy_button: false,
        }
    }

    #[test]
    fn each_answer_reaches_the_game_once() {
        let _serial = serial();
        let mut app = app();
        answer(signals(Status::Required));
        answer(signals(Status::Obtained));
        app.update();
        app.update();
        // Two answers between frames: only the newest counts.
        assert_eq!(
            app.world().resource::<Seen>().0,
            [signals(Status::Obtained)]
        );
    }

    #[test]
    fn every_failure_reaches_the_game_once_in_order() {
        let _serial = serial();
        let mut app = app();
        let trail = [
            Failure::Error {
                step: Step::FormLoad,
                code: 4,
            },
            Failure::Recovered {
                step: Step::FormShow,
                attempt: 2,
            },
        ];
        // Both between two frames: unlike answers, none is dropped.
        for failure in trail {
            record_failure(failure);
        }
        app.update();
        app.update();
        assert_eq!(app.world().resource::<Failures>().0, trail);
    }

    #[test]
    fn a_form_opens_on_its_own_only_while_the_game_is_calm() {
        let _serial = serial();
        let mut app = app();
        app.update();
        assert!(!form_now_here(false), "not calm until the game says so");
        app.insert_resource(Calm(true));
        app.update();
        assert!(form_now_here(false));
        app.insert_resource(Calm(false));
        app.update();
        assert!(!form_now_here(false));
        assert!(form_now_here(true), "the player's tap opens it anywhere");
    }
}
