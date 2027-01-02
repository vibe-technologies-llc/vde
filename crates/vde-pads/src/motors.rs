use std::{sync::Arc, time::Duration};

use parking_lot::{Condvar, Mutex};

use crate::{
    device::{MotorCapabilities, MotorCommand, PadDevice},
    error::Result,
};

pub const MAX_MOTOR_TEST_DURATION: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MotorTest {
    pub strong: f32,
    pub weak: f32,
    pub left_trigger: f32,
    pub right_trigger: f32,
    pub duration: Duration,
}

impl MotorTest {
    pub const fn rumble(strong: f32, weak: f32, duration: Duration) -> Self {
        Self {
            strong,
            weak,
            left_trigger: 0.0,
            right_trigger: 0.0,
            duration,
        }
    }

    pub const fn triggers(left_trigger: f32, right_trigger: f32, duration: Duration) -> Self {
        Self {
            strong: 0.0,
            weak: 0.0,
            left_trigger,
            right_trigger,
            duration,
        }
    }

    pub fn bounded_command(self) -> MotorCommand {
        let clamped_ms = self
            .duration
            .min(MAX_MOTOR_TEST_DURATION)
            .as_millis()
            .min(u128::from(u16::MAX)) as u16;

        MotorCommand {
            strong: scale_strength(self.strong),
            weak: scale_strength(self.weak),
            left_trigger: scale_strength(self.left_trigger),
            right_trigger: scale_strength(self.right_trigger),
            duration_ms: clamped_ms,
        }
    }
}

pub struct MotorGuard {
    stopper: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl MotorGuard {
    pub(crate) fn new(stopper: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self {
            stopper: Some(stopper),
        }
    }

    pub fn stop(mut self) {
        if let Some(stopper) = self.stopper.take() {
            stopper();
        }
    }
}

impl Drop for MotorGuard {
    fn drop(&mut self) {
        if let Some(stopper) = self.stopper.take() {
            stopper();
        }
    }
}

pub(crate) struct WorkerGate {
    paused: Mutex<usize>,
    resumed: Condvar,
}

impl WorkerGate {
    pub(crate) const fn new() -> Self {
        Self {
            paused: Mutex::new(0),
            resumed: Condvar::new(),
        }
    }

    pub(crate) fn wait_while_paused(&self) {
        let mut count = self.paused.lock();

        while *count > 0 {
            self.resumed.wait(&mut count);
        }
    }

    pub(crate) fn hold(&self) -> GateHold<'_> {
        *self.paused.lock() += 1;
        GateHold(self)
    }
}

pub(crate) struct GateHold<'a>(&'a WorkerGate);

impl Drop for GateHold<'_> {
    fn drop(&mut self) {
        let mut count = self.0.paused.lock();

        *count = count.saturating_sub(1);

        if *count == 0 {
            self.0.resumed.notify_all();
        }
    }
}

pub(crate) fn run_motor_test(
    device: &Arc<Mutex<Box<dyn PadDevice>>>,
    waker: Arc<dyn Fn() + Send + Sync>,
    gate: Arc<WorkerGate>,
    test: MotorTest,
) -> Result<MotorGuard> {
    let command = test.bounded_command();

    {
        let _hold = gate.hold();

        waker();
        device.lock().start_motors(command)?;
    }

    let weak_device = Arc::downgrade(device);
    let stopper: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        let _hold = gate.hold();

        waker();

        if let Some(device) = weak_device.upgrade() {
            let _ = device.lock().stop_motors();
        }
    });

    Ok(MotorGuard::new(stopper))
}

pub fn capabilities_of(device: &dyn PadDevice) -> MotorCapabilities {
    device.motor_capabilities()
}

fn scale_strength(value: f32) -> u16 {
    if !value.is_finite() || value <= 0.0 {
        return 0;
    }

    (value.clamp(0.0, 1.0) * f32::from(u16::MAX)).round() as u16
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use parking_lot::Mutex;

    use super::{MAX_MOTOR_TEST_DURATION, MotorTest, run_motor_test};
    use crate::{
        device::{MotorCapabilities, PadDevice, RawSnapshot, StandInDevice},
        error::Error,
    };

    #[test]
    fn motor_test_duration_is_bounded_and_stopped_when_its_guard_drops() {
        let (device, control) = StandInDevice::pair(
            RawSnapshot::default(),
            MotorCapabilities {
                strong_weak: true,
                triggers: true,
            },
        );
        let waker = device.waker();
        let gate = Arc::new(super::WorkerGate::new());
        let shared: Arc<Mutex<Box<dyn PadDevice>>> = Arc::new(Mutex::new(Box::new(device)));

        let guard = run_motor_test(
            &shared,
            waker,
            gate,
            MotorTest {
                strong: 0.75,
                weak: 0.5,
                left_trigger: 0.25,
                right_trigger: 1.0,
                duration: Duration::from_secs(60),
            },
        )
        .unwrap();

        {
            let log = control.log();

            assert_eq!(log.motor_starts.len(), 1);
            assert_eq!(
                log.motor_starts[0].duration_ms,
                MAX_MOTOR_TEST_DURATION.as_millis() as u16
            );
            assert!(log.motor_starts[0].strong > 48000);
            assert!(log.motor_starts[0].weak > 32000);
            assert!(log.motor_starts[0].left_trigger > 16000);
            assert_eq!(log.motor_starts[0].right_trigger, u16::MAX);
            assert_eq!(log.motor_stops, 0);
        }

        drop(guard);

        assert_eq!(control.log().motor_stops, 1);
    }

    #[test]
    fn requesting_trigger_motors_where_the_kernel_offers_none_returns_unsupported() {
        let (device, _) = StandInDevice::pair(
            RawSnapshot::default(),
            MotorCapabilities {
                strong_weak: true,
                triggers: false,
            },
        );
        let waker = device.waker();
        let gate = Arc::new(super::WorkerGate::new());
        let shared: Arc<Mutex<Box<dyn PadDevice>>> = Arc::new(Mutex::new(Box::new(device)));

        let err = run_motor_test(
            &shared,
            waker,
            gate,
            MotorTest::triggers(0.5, 0.5, Duration::from_millis(200)),
        )
        .err()
        .unwrap();

        assert!(matches!(err, Error::UnsupportedMotor));
    }
}
