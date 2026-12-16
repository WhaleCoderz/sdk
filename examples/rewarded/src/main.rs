//! A rewarded ad after the player's consent, on a desktop: the order a game
//! follows with these libraries, with their stand-ins (feature `fake`) in
//! place of Google's SDKs, and no window.
//!
//! 1. Consent first: the game starts UMP and waits for its answer.
//! 2. Ads only once the answer lets them (`can_request_ads`).
//! 3. A place shows its ad when one is ready; the reward comes from `poll`.
//!
//! On Android the game calls `whale_android::init` first thing in its
//! `android_main`, then `whale_consent::start` and `whale_ads::start` with
//! its own keys and ad units; the rest is the same.
//!
//! Run it with `cargo run -p rewarded-example`.

use std::time::Duration;

use bevy::app::ScheduleRunnerPlugin;
use bevy::log::LogPlugin;
use bevy::prelude::*;
use whale_ads::{AdResult, Fake, FakeOutcome, RewardedAds};

/// The game's only place for a rewarded ad: its index in the places the
/// game starts the ads with.
const EXTRA_LIFE: usize = 0;

/// The ad network the game talks to: the stand-in here, AdMob on Android.
#[derive(Resource)]
struct Ads(Box<dyn RewardedAds>);

/// Where this example stands.
#[derive(Resource, Default, Debug, PartialEq, Eq)]
enum Step {
    /// Waiting for UMP's answer.
    #[default]
    Consent,
    /// Consent lets ads load: waiting for one to be ready.
    AdLoading,
    /// The ad covers the screen.
    AdPlaying,
}

fn main() -> AppExit {
    App::new()
        .add_plugins((
            MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(Duration::from_millis(50))),
            LogPlugin::default(),
        ))
        .init_resource::<Step>()
        .add_systems(Startup, start_consent)
        .add_systems(Update, (read_consent, show_ad, read_ad).chain())
        .run()
}

/// The stand-in answers at once, as UMP does for a player outside the EEA
/// (`true` plays one in the EEA who agreed and gets a privacy button).
fn start_consent() {
    whale_consent::fake::start(false);
}

/// Starts the ads once the answer lets them. A game also passes the
/// answer's signals on to each SDK it uses (analytics, attribution).
fn read_consent(mut commands: Commands, mut step: ResMut<Step>) {
    if *step != Step::Consent {
        return;
    }
    let Some(signals) = whale_consent::take_answer() else {
        return;
    };
    info!("consent: {:?}", signals.status);
    if signals.can_request_ads {
        commands.insert_resource(Ads(Box::new(Fake::new(FakeOutcome::Rewarded))));
        *step = Step::AdLoading;
    }
}

/// Shows the place's ad as soon as one is ready. A game shows it when the
/// player taps the place's button instead.
fn show_ad(ads: Option<ResMut<Ads>>, mut step: ResMut<Step>) {
    let Some(mut ads) = ads else {
        return;
    };
    if *step == Step::AdLoading && ads.0.is_ready(EXTRA_LIFE) {
        ads.0.show(EXTRA_LIFE);
        *step = Step::AdPlaying;
    }
}

/// Grants the reward when the ad ends watched, then quits.
fn read_ad(ads: Option<ResMut<Ads>>, mut exit: MessageWriter<AppExit>) {
    let Some(mut ads) = ads else {
        return;
    };
    match ads.0.poll() {
        Some(AdResult::Rewarded) => {
            info!("reward granted: one extra life");
            exit.write(AppExit::Success);
        }
        Some(AdResult::NoReward) => {
            info!("ad closed early: no reward");
            exit.write(AppExit::Success);
        }
        None => {}
    }
}
