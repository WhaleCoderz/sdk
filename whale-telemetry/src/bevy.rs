//! A GPU error reaches the crash report (#628). Bevy's default answer to
//! any wgpu error is `AppExit::error()`: `android_main` returns, the
//! activity closes and the process stays, so the player sees the game open
//! and close and nothing tells Crashlytics. Closing the same way, with a
//! panic, makes the fatal report carry wgpu's text.

use bevy::app::{App, Plugin};
use bevy::ecs::world::World;
use bevy::render::error_handler::{RenderError, RenderErrorHandler, RenderErrorPolicy};

/// Puts the panic in Bevy's place. It replaces the default handler with
/// `insert_resource`, so add it after the `RenderPlugin` (`DefaultPlugins`):
/// before it, Bevy's own handler wins.
pub struct GpuErrorPlugin;

impl Plugin for GpuErrorPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(RenderErrorHandler(fall));
    }
}

/// The panic is the point: `Ignore` would keep drawing over the same error
/// and flash, and `StopRendering` leaves a frozen screen.
fn fall(error: &RenderError, _: &mut World, _: &mut World) -> RenderErrorPolicy {
    panic!("GPU error {:?}: {}", error.ty, error.description);
}

#[cfg(test)]
mod tests {
    use bevy::render::error_handler::ErrorType;

    use super::*;

    #[test]
    #[should_panic(expected = "GPU error Validation: the shader")]
    fn a_gpu_error_falls_with_its_text() {
        let error = RenderError {
            ty: ErrorType::Validation,
            description: "the shader".to_string(),
            source: None,
        };
        fall(&error, &mut World::new(), &mut World::new());
    }

    #[test]
    fn the_game_answers_gpu_errors_instead_of_bevy() {
        let mut app = App::new();
        app.init_resource::<RenderErrorHandler>();
        let default = app.world().resource::<RenderErrorHandler>().0 as usize;
        app.add_plugins(GpuErrorPlugin);
        assert_ne!(
            app.world().resource::<RenderErrorHandler>().0 as usize,
            default
        );
    }
}
