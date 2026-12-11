//! What one board's firmware declared in its current generation (`Declare` records, spec 02 2.7.1), collected
//! from the ingest layer's declaration events.
use bench_ingest::event::{
    ActuatorDeclaration, BenchEventKind, PinDeclaration, PwmChannel, ThermalChannelDeclaration,
    ThermalChannelIndex,
};
use bench_types::ActuatorId;

/// Declarations of one board generation.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Declarations {
    /// Stepper actuators (`A` lines).
    pub actuators: Vec<ActuatorDeclaration>,
    /// Pins (`N` lines).
    pub pins: Vec<PinDeclaration>,
    /// Thermal channels (`C` lines).
    pub thermal: Vec<ThermalChannelDeclaration>,
    /// PWM channels with their names (`W` lines).
    pub pwm: Vec<(PwmChannel, String)>,
}

/// Which part of the declarations an event changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeclarationChange {
    /// Everything was cleared (`R`).
    Reset,
    /// An actuator was declared.
    Actuator(ActuatorId),
    /// A pin, thermal channel or PWM channel was declared.
    Binding,
}

impl Declarations {
    /// Folds a declaration event in; returns what changed, or `None` for any other event.
    pub fn absorb(&mut self, kind: &BenchEventKind) -> Option<DeclarationChange> {
        match kind {
            BenchEventKind::DeclarationsReset => {
                *self = Self::default();
                Some(DeclarationChange::Reset)
            }
            BenchEventKind::ActuatorDeclared(a) => {
                self.actuators.retain(|x| x.actuator != a.actuator);
                self.actuators.push((**a).clone());
                Some(DeclarationChange::Actuator(a.actuator))
            }
            BenchEventKind::PinDeclared(p) => {
                self.pins.retain(|x| x.pin != p.pin);
                self.pins.push((**p).clone());
                Some(DeclarationChange::Binding)
            }
            BenchEventKind::ThermalChannelDeclared(c) => {
                self.thermal.retain(|x| x.channel != c.channel);
                self.thermal.push((**c).clone());
                Some(DeclarationChange::Binding)
            }
            BenchEventKind::PwmDeclared { channel, name } => {
                self.pwm.retain(|(c, _)| c != channel);
                self.pwm.push((*channel, name.clone()));
                Some(DeclarationChange::Binding)
            }
            _ => None,
        }
    }

    /// The declaration of an actuator.
    #[must_use]
    pub fn actuator(&self, actuator: ActuatorId) -> Option<&ActuatorDeclaration> {
        self.actuators.iter().find(|a| a.actuator == actuator)
    }

    /// The PWM channel declared under `name` (case-insensitive).
    #[must_use]
    pub fn pwm_channel(&self, name: &str) -> Option<PwmChannel> {
        self.pwm.iter().find(|(_, n)| n.eq_ignore_ascii_case(name)).map(|(c, _)| *c)
    }

    /// The declaration of a thermal channel.
    #[must_use]
    pub fn thermal_channel(&self, channel: ThermalChannelIndex) -> Option<&ThermalChannelDeclaration> {
        self.thermal.iter().find(|c| c.channel == channel)
    }
}
