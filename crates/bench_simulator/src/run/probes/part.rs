//! Part of `probes`, split out to keep each file readable.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;

impl Simulation {
    pub(in super::super) fn set_probe_pacing(&mut self, mode: ProbePacing) -> Result<(), CommandError> {
        if self.is_replay {
            return Err(CommandError::new(
                "command.unsupported",
                "probe pacing only applies to live sessions",
            ));
        }
        if self.probe_pacing_mode != mode && self.boards.iter().any(|board| board.probe_cycle.is_some()) {
            return Err(CommandError::new(
                "command.state_conflict",
                "disarm the probe before changing pacing",
            ));
        }
        self.probe_pacing_mode = mode;
        Ok(())
    }

    /// The contact oracle reads the edit log. Tile refinement can change the published version without
    /// changing contact, and an edit can affect oracle rays without changing a stored tile.
    pub(super) fn probe_geometry_revision(&self) -> (u32, usize) {
        (self.host.epoch(), self.host.workpiece().map_or(0, |stock| stock.op_log().len()))
    }

    /// The next conditioned probe edge can limit a grant when the model and pin share one board clock.
    pub(in super::super) fn pending_probe_deadline(&self) -> Option<u64> {
        let [board] = self.boards.as_slice() else { return None };
        let machine = self.machine.as_ref()?;
        let stock_revision = self.probe_geometry_revision();
        machine
            .definition()
            .probes
            .iter()
            .filter_map(|probe| {
                let track = self.probes.get(&probe.probe_id)?;
                let deadline = track.switch.deadline()?;
                if track.sample.as_ref().is_none_or(|sample| sample.revision != stock_revision) {
                    return None;
                }
                let input = machine.state().inputs.iter().find(|input| input.input_id == probe.input)?;
                (input.board == board.board
                    && input.pin.is_some()
                    && input.authority == InputAuthority::Model)
                    .then_some(deadline)
            })
            .min()
    }

    /// Exact pacing is currently limited to moves and inputs on the same, single board clock.
    pub(in super::super) fn probe_pacing(&self) -> (bool, bool, Option<u64>) {
        if self.probe_pacing_mode == ProbePacing::Lookahead {
            return (false, false, None);
        }
        let [board] = self.boards.as_slice() else { return (false, false, None) };
        let Some(machine) = self.machine.as_ref().filter(|_| !self.is_replay) else {
            return (false, false, None);
        };
        // A shared input can close at either sensor. Never grant past a
        // near contact just because a different sensor was declared first.
        let mut armed = false;
        let mut pending = false;
        let mut forecast = None;
        for probe in machine.definition().probes.iter().filter(|probe| {
            SensorGeometry::new(probe).is_some()
                && deployed(probe, &self.boards)
                && armed_cycle(board, machine, probe).is_some()
        }) {
            armed = true;
            let Some(track) = self.probes.get(&probe.probe_id) else { return (true, true, None) };
            if !track.approach.engaged {
                continue;
            }
            pending = true;
            let Some(time) = track.approach.forecast_us.filter(|&time| time > board.granted_us) else {
                return (true, true, None);
            };
            forecast = Some(forecast.map_or(time, |old: u64| old.min(time)));
        }
        (armed, pending, forecast)
    }

    /// Samples every deployed workpiece probe with an active tool or an armed board cycle.
    pub(in super::super) fn precision_probe_samples(&self) -> Vec<ProbeWindowSample> {
        let Some(machine) = self.machine.as_ref() else { return Vec::new() };
        let state = machine.state();
        let active_probe = state
            .active_tool
            .as_ref()
            .and_then(|id| self.host.libraries().tools.get(id))
            .filter(|tool| tool.kind == ToolKind::ProbeTip);
        let active_mount = active_probe.and_then(|_| machine.definition().tools.first());
        let probes = &machine.definition().probes;
        let mut samples = Vec::new();
        for probe in probes {
            let cycle = self.boards.iter().find_map(|board| armed_cycle(board, machine, probe));
            let active = active_mount.is_some_and(|mount| uses_tool_mount(machine, probe, &mount.mount_id));
            if !(active || cycle.is_some()) || !deployed(probe, &self.boards) {
                continue;
            }
            let Some(sensor) = SensorGeometry::new(probe).filter(|sensor| !sensor.setter) else { continue };
            let Some(placement) = machine.probe_in_part(&probe.probe_id) else { continue };
            samples.push(ProbeWindowSample {
                id: Some(probe.probe_id.clone()),
                centre: placement.pose.translation - self.host.workpiece_origin(),
                direction: placement.direction,
                radius: sensor.extent(),
                feed_mm_s: cycle.map_or(0.0, |cycle| f64::from(cycle.feed_um_s) / 1000.0),
                time: state.time,
            });
        }
        // A selected probe tool can have a display pose even when the machine has no electrical probe.
        if let Some(tool) = active_probe.filter(|_| probes.is_empty()) {
            samples.push(ProbeWindowSample {
                id: None,
                centre: state.tool_in_part.translation - self.host.workpiece_origin(),
                direction: state.tool_axis_part,
                radius: tool.diameter_mm / 2.0,
                feed_mm_s: 0.0,
                time: state.time,
            });
        }
        samples
    }

    pub(in super::super) fn update_probes(&mut self, now: SimTime) {
        let Some(machine) = self.machine.as_ref() else { return };
        let stock_revision = self.probe_geometry_revision();
        if machine.definition().probes.is_empty() {
            return;
        }
        let occupied_mount = occupied_spindle_mount(machine, &self.host.libraries().tools);
        let single_board = match self.boards.as_slice() {
            [board] if !self.is_replay || self.replay_probe_pacing.is_some() => Some(board),
            _ => None,
        };
        let obstacles = scene::obstacles(machine, &self.collision_meshes);
        self.stock_probe_mesh.refresh(stock_revision, self.host.workpiece());
        let scene = Scene {
            stock: self.host.workpiece(),
            stock_origin: self.host.workpiece_origin(),
            stock_id: self.host.workpiece_id(),
            stock_mesh: self.stock_probe_mesh.target(self.host.workpiece_origin()),
            obstacles: &obstacles,
            materials: &self.host.libraries().materials,
        };
        let obstacle_poses: Vec<_> = obstacles.iter().map(|obstacle| obstacle.shape.pose).collect();
        let mut changes = Vec::new();
        let mut all_warnings = Vec::new();
        // A setter and a wireless probe can drive the same board input. Capture
        // completed contacts before set_cycle clears any individual track.
        let mut contacts = Vec::new();
        for probe in &machine.definition().probes {
            let Some(track) = self.probes.get(&probe.probe_id) else { continue };
            if track.approach.contacted && track.approach.cycle.is_some() {
                let next = single_board.and_then(|board| {
                    armed_cycle(board, machine, probe).map(|cycle| (board.generation, cycle.token))
                });
                if track.approach.cycle != next {
                    contacts.push((&probe.input, track.approach.cycle));
                }
            }
        }
        for (probe, state) in machine.definition().probes.iter().zip(&machine.state().probes) {
            let mut warnings = Vec::new();
            let Some(sensor) = SensorGeometry::new(probe) else { continue };
            let cycle = single_board.and_then(|board| armed_cycle(board, machine, probe));
            // A cutter and a touch probe cannot both occupy the same spindle mount. Explicit firmware
            // cycles retain the established implicit probe installation for boards without tool telemetry.
            let absent_from_mount = !sensor.setter
                && occupied_mount.is_some_and(|mount| {
                    uses_tool_mount(machine, probe, mount)
                        && !self.boards.iter().any(|board| armed_cycle(board, machine, probe).is_some())
                });
            let is_deployed = !absent_from_mount && deployed(probe, &self.boards);
            let track = self.probes.entry(probe.probe_id.clone()).or_insert_with(|| ProbeTrack {
                switch: Switch::new(state.triggered),
                ..ProbeTrack::default()
            });
            let old_cycle = track.approach.cycle;
            let missed = track.approach.cycle.is_some() && !track.approach.contacted;
            track
                .approach
                .set_cycle(cycle.map(|cycle| (single_board.and_then(|b| b.generation), cycle.token)));
            let turning = || {
                machine.state().peripherals.iter().any(|peripheral| {
                    matches!(&peripheral.data, PeripheralData::Spindle { on, rpm_target, rpm_actual, .. }
                        if (*on && *rpm_target > 0.0) || *rpm_actual > 1.0)
                })
            };
            if !sensor.setter
                && is_deployed
                && old_cycle != track.approach.cycle
                && cycle.is_some()
                && turning()
            {
                warnings.push(Warning {
                    code: PROBE_ARMED_WHILE_CUTTING.into(),
                    severity: WarningSeverity::Caution,
                    subject: Some(probe.probe_id.clone()),
                    message: "A probing move started while the spindle was turning.".into(),
                });
            }
            // A generation change ends a cycle without the firmware having finished its probing move.
            if missed
                && is_deployed
                && old_cycle != track.approach.cycle
                && !contacts.contains(&(&probe.input, old_cycle))
                && old_cycle.map(|(generation, _)| generation)
                    == Some(single_board.and_then(|b| b.generation))
            {
                warnings.push(Warning {
                    code: PROBE_NO_CONTACT.into(),
                    severity: WarningSeverity::Caution,
                    subject: Some(probe.probe_id.clone()),
                    message: "The probing move ended without the probe touching anything.".into(),
                });
            }
            let Some(placement) = machine.probe_in_part(&probe.probe_id) else {
                track.approach.engaged = cycle.is_some() && is_deployed;
                track.approach.forecast_us = None;
                track.sample = None;
                continue;
            };
            let carrier = placement.link;
            let state_machine = machine.state();
            let gauge_offset = probe.tool_length_gauge_offset_mm.filter(|_| sensor.setter);
            let measured_tool = gauge_offset.filter(|offset| offset.is_finite()).and_then(|_| {
                state_machine.active_tool.as_ref().and_then(|id| self.host.libraries().tools.get(id))
            });
            let is_deployed = is_deployed && (gauge_offset.is_none() || measured_tool.is_some());
            let tool_id = measured_tool.map(|tool| tool.id.as_str());
            let extension = measured_tool.map_or(0.0, |tool| gauge_offset.unwrap_or(0.0) + tool.length_mm);
            let pose = SamplePose {
                centre: if sensor.setter {
                    state_machine.tool_in_part.translation + state_machine.tool_axis_part * extension
                } else {
                    placement.pose.translation
                },
                direction: if measured_tool.is_some() {
                    state_machine.tool_axis_part
                } else {
                    placement.direction
                },
                setter: sensor.setter.then_some(placement.pose),
            };
            let latency = machine
                .definition()
                .inputs
                .iter()
                .find(|input| input.input_id == probe.input)
                .map_or(0, bench_config::definition::InputDefinition::latency_us);
            let timing = Timing { debounce: u64::from(probe.debounce_us), latency: u64::from(latency) };
            let delay = timing.debounce + timing.latency;
            let previous = track.sample.take();
            let previous = previous.as_ref().filter(|sample| {
                sample.time <= now
                    && sample.revision == stock_revision
                    && sample.measured_tool.as_deref() == tool_id
            });
            let moved = previous.is_none_or(|sample| {
                sample.pose != pose || sample.obstacles != obstacle_poses || sample.deployed != is_deployed
            });
            let from = previous.map_or(pose, |sample| sample.pose);
            let motion = pose.centre - from.centre;
            let use_lockstep =
                self.replay_probe_pacing.unwrap_or(self.probe_pacing_mode) == ProbePacing::Lockstep;
            if let Some(cycle) = cycle.filter(|_| !self.is_replay && use_lockstep && is_deployed) {
                let trigger =
                    track.approach.update_distance(scene.clearance(sensor, pose, carrier), cycle.feed_um_s);
                if previous.is_none() {
                    track.approach.forecast_us = None;
                } else if moved && old_cycle == track.approach.cycle {
                    track.approach.forecast_us = None;
                    if track.approach.engaged && !track.contact.touching() && cycle.feed_um_s > 0 {
                        if let Some(direction) = motion.try_normalize() {
                            let span = 2.0 * trigger;
                            let horizon =
                                |mm: f64| (mm * 1_000_000_000.0 / f64::from(cycle.feed_um_s)).ceil() as u64;
                            let future = SamplePose { centre: pose.centre + direction * span, ..pose };
                            let forecast =
                                sweep::Motion { start: pose, end: future, obstacles: &obstacle_poses };
                            // Prediction may miss an unsupported shape. The held window remains bounded
                            // and only actual motion may confirm an edge.
                            track.approach.forecast_us = forecast
                                .analytic_hit(&scene, sensor, carrier, false)
                                .ok()
                                .flatten()
                                .map(|(fraction, _)| {
                                    now.0
                                        .saturating_add(horizon(span * fraction + probe.trigger_travel_mm))
                                        .saturating_add(delay)
                                });
                        }
                    }
                }
            }
            let mut geometry_known = true;
            if moved {
                let previous_obstacles = previous.map_or(&[][..], |sample| sample.obstacles.as_slice());
                let prior = previous.filter(|sample| sample.deployed);
                let stroke = Stroke {
                    motion: sweep::Motion { start: from, end: pose, obstacles: previous_obstacles },
                    scene: &scene,
                    sensor,
                    carrier,
                    start: prior.map_or(now, |sample| sample.time),
                    end: now,
                    continuous: prior.is_some(),
                };
                let describe = |fraction, hit: scene::SurfaceHit<'_>| {
                    let contact_pose = from.interpolate(pose, fraction);
                    let toward_air = (contact_pose.centre - hit.point)
                        .try_normalize()
                        .or_else(|| (-motion).try_normalize())
                        .unwrap_or(-contact_pose.direction);
                    let (normal, material) = scene.describe(sensor, hit, toward_air);
                    let tool_length = measured_tool.and_then(|tool| {
                        let axis = contact_pose.direction;
                        let length = tool.length_mm + (hit.point - contact_pose.centre).dot(axis);
                        (motion.dot(axis) > 0.0 && length >= 0.0).then(|| ToolSetterResult {
                            tool_id: tool.id.as_str().to_owned(),
                            length_mm: length,
                        })
                    });
                    ContactDetail {
                        point: hit.point,
                        sensor: contact_pose.centre,
                        body_id: hit.body_id.map(str::to_owned),
                        normal,
                        material,
                        tool_length,
                    }
                };
                if !is_deployed {
                    track.contact.retract(&mut track.switch, now, pose.centre, timing);
                } else if let Err(error) =
                    track.contact.update(&mut track.switch, &stroke, probe, timing, describe, &mut warnings)
                {
                    geometry_known = false;
                    track.contact.forget_uncertain_contact(&mut track.switch);
                    warnings.push(Warning {
                        code: error.code().into(),
                        severity: WarningSeverity::Caution,
                        subject: Some(probe.probe_id.clone()),
                        message: error.to_string(),
                    });
                }
            }
            track.approach.contacted |= track.approach.cycle.is_some() && track.contact.touching();
            if geometry_known {
                track.sample = Some(ProbeSample {
                    pose,
                    time: now,
                    revision: stock_revision,
                    obstacles: obstacle_poses.clone(),
                    deployed: is_deployed,
                    measured_tool: tool_id.map(str::to_owned),
                });
                track.switch.confirm(now);
            }
            while let Some(edge) = track.switch.ready.front() {
                let due = edge.due;
                let can_write = !use_lockstep
                    || !is_deployed
                    || cycle.is_none()
                    || single_board.is_some_and(|board| {
                        board.held_limit_us.is_some_and(|held| {
                            held >= due
                                && if self.is_replay { now.0 == held } else { held >= board.granted_us }
                        })
                    });
                if now.0 >= due && can_write {
                    let timing = single_board.filter(|_| !self.is_replay).and_then(|board| {
                        let input =
                            machine.state().inputs.iter().find(|input| input.input_id == probe.input)?;
                        if input.board != board.board
                            || input.pin.is_none()
                            || input.authority != InputAuthority::Model
                        {
                            return None;
                        }
                        edge_timing(
                            board,
                            self.probe_pacing_mode,
                            cycle.map(|cycle| cycle.feed_um_s),
                            due,
                            now.0,
                        )
                    });
                    if let Some((timing, error)) = timing.as_ref().and_then(|timing| {
                        timing
                            .error_mm
                            .filter(|&error| error > OVERSHOOT_TOLERANCE_MM)
                            .map(|error| (timing, error))
                    }) {
                        warnings.push(Warning {
                            code: PROBE_LATE_EDGE.into(),
                            severity: WarningSeverity::Caution,
                            subject: Some(probe.probe_id.clone()),
                            message: format!(
                                "The probe edge could arrive {} µs late, allowing up to {error:.3} mm of travel.",
                                timing.lateness_us,
                            ),
                        });
                    }
                    let edge = track.switch.ready.pop_front().expect("ready edge");
                    let contact = edge.detail.point;
                    let display_normal = edge.detail.normal.and_then(|normal| {
                        scene
                            .stock
                            .filter(|_| edge.is_contact && edge.detail.body_id.as_deref() == scene.stock_id)?
                            .precision_surface_normal(contact - scene.stock_origin, normal)
                    });
                    let effective_resolution_um = edge
                        .is_contact
                        .then(|| {
                            let step =
                                machine.probe_step_mm(probe, sensor.setter.then_some(extension), contact)?;
                            let travel =
                                timing.as_ref().and_then(|timing| timing.error_budget_mm).unwrap_or(0.0);
                            Some(1000.0 * step.max(scene::CONTACT_TOLERANCE_MM).max(travel))
                        })
                        .flatten();
                    changes.push(ProbeResult {
                        index: 0,
                        sim_time_us: due,
                        position_mm: contact.to_array(),
                        sensor_position_mm: Some(edge.detail.sensor.to_array()),
                        is_contact: edge.is_contact,
                        source: if sensor.setter { ProbeSource::ToolSetter } else { ProbeSource::Probe },
                        probe_id: probe.probe_id.clone(),
                        expected_surface_mm: None,
                        deviation_mm: None,
                        body_id: edge.detail.body_id,
                        normal: edge.detail.normal.map(|normal| normal.to_array()),
                        display_normal: display_normal.map(|normal| normal.to_array()),
                        material: edge.detail.material,
                        effective_resolution_um,
                        contact_tolerance_um: edge.is_contact.then_some(1000.0 * scene::CONTACT_TOLERANCE_MM),
                        tool_length: edge.detail.tool_length,
                        timing,
                    });
                } else {
                    break;
                }
            }
            if !warnings.is_empty() {
                let part_in_machine = state_machine.tool_pose.compose(&state_machine.tool_in_part.inverse());
                let context = WarningContext {
                    board_id: state_machine
                        .inputs
                        .iter()
                        .find(|input| input.input_id == probe.input)
                        .map(|input| input.board.as_str().to_owned()),
                    tool_id: tool_id.map(str::to_owned),
                    position_mm: state_machine
                        .pose_valid
                        .then(|| part_in_machine.transform_point(pose.centre).to_array()),
                    ..WarningContext::default()
                };
                all_warnings.extend(warnings.into_iter().map(|warning| (warning, context.clone())));
            }
        }
        for (warning, context) in all_warnings {
            let is_new = matches!(
                warning.code.as_str(),
                PROBE_CRASH | PROBE_LATE_EDGE | PROBE_NO_CONTACT | PROBE_ARMED_WHILE_CUTTING
            );
            push_contextual_warning(
                &mut self.warnings,
                &mut self.counters,
                self.logger.as_ref(),
                warning,
                context,
                is_new,
            );
        }
        if let Some(machine) = self.machine.as_mut() {
            for result in changes {
                let mut delivery = None;
                for out in machine.set_probe_contact(
                    &result.probe_id,
                    result.is_contact,
                    SimTime(result.sim_time_us),
                ) {
                    if let MachineOutput::InputOverride(board, edge) = out {
                        let slot = board.index();
                        if result.timing.is_some() && edge.at.0 == result.sim_time_us {
                            delivery =
                                self.boards.iter().find(|track| track.slot == slot).and_then(|track| {
                                    Some(ProbeDelivery {
                                        slot,
                                        generation: track.generation?,
                                        pin: edge.pin,
                                        level: edge.level,
                                        command_id: None,
                                    })
                                });
                        }
                    }
                    dispatch(
                        out,
                        &mut self.pending,
                        &mut self.warnings,
                        &mut self.counters,
                        &mut self.segments,
                        self.logger.as_ref(),
                        self.source_event,
                    );
                }
                if result.is_contact {
                    let reference = format!("{} #{}", result.probe_id, self.probe_results.cursor());
                    self.timeline.mark(MarkerKind::Probe, result.sim_time_us, reference);
                }
                self.probe_results.push(result, delivery);
                self.publish.mark_dirty();
            }
        }
    }
}
