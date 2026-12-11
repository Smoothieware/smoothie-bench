//! Path-specific catalogue validation shared by built-ins, overrides and the command-line checker.
use crate::{
    CatalogueCategory, CatalogueDrive, CatalogueEntry, CatalogueHeight, CatalogueMapping, CatalogueParameter,
    CataloguePlane, CataloguePrimitive, CatalogueQuantity, CatalogueShape, CatalogueSupport, CatalogueValue,
};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 96
        && id.as_bytes()[0].is_ascii_lowercase()
        && id.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

impl CatalogueParameter {
    fn accepts(&self, value: &CatalogueValue) -> bool {
        let in_domain = match (&self.default, value) {
            (CatalogueValue::Number(_), CatalogueValue::Number(number)) => {
                number.is_finite()
                    && (!self.integral || number.fract().abs() <= f64::EPSILON)
                    && self.min.is_none_or(|min| *number >= min)
                    && self.max.is_none_or(|max| *number <= max)
            }
            (CatalogueValue::Text(_), CatalogueValue::Text(text)) => !text.trim().is_empty(),
            (CatalogueValue::Boolean(_), CatalogueValue::Boolean(_)) => true,
            _ => false,
        };
        in_domain && (self.choices.is_empty() || self.choices.contains(value))
    }
}

impl CatalogueEntry {
    /// Return path-specific validation failures for this entry independent of the installed catalogue.
    pub fn validate(&self) -> Vec<String> {
        let mut errors = Vec::new();
        for (path, text) in [
            ("name", &self.name),
            ("summary", &self.summary),
            ("choose_when", &self.choose_when),
            ("support_note", &self.support_note),
        ] {
            if text.trim().is_empty() {
                errors.push(format!("{path}: requires text"));
            }
        }
        if !valid_id(&self.id) || !valid_id(&self.family) {
            errors.push("id/family: expected lower-case ASCII identifiers".to_owned());
        }
        if self.sources.is_empty()
            || self.sources.iter().any(|source| {
                source.reference.trim().is_empty()
                    || source.fields.is_empty()
                    || source.fields.iter().any(|field| field.trim().is_empty())
            })
        {
            errors.push("sources: each entry needs provenance with its covered fields".to_owned());
        }
        if self.visual.primitives.is_empty() || self.visual.primitives.len() > 64 {
            errors.push("visual.primitives: expected 1 to 64 shapes".to_owned());
        }
        if self.visual.mesh_asset.is_some() {
            errors.push("visual.mesh_asset: no imported mesh assets are registered".to_owned());
        }
        let parameters = parameter_ranges(&self.params, &mut errors);
        if let Err(message) = self.parameter_values(&BTreeMap::new()) {
            errors.push(message);
        }
        for (index, preset) in self.presets.iter().enumerate() {
            if preset.name.trim().is_empty() || preset.values.is_empty() {
                errors.push(format!("presets[{index}]: expected a name and parameter values"));
            }
            if let Err(message) = self.parameter_values(&preset.values) {
                errors.push(format!("presets[{index}].{message}"));
            }
        }
        let mut roles = BTreeSet::new();
        for pin in &self.pins {
            if !valid_id(&pin.role) || !roles.insert(&pin.role) {
                errors.push(format!("pins.{}: invalid or repeated pin role", pin.role));
            }
        }
        for (key, related) in [
            ("requires", &self.requires),
            ("requires_any_of", &self.requires_any_of),
            ("suggests", &self.suggests),
            ("conflicts", &self.conflicts),
        ] {
            let mut ids = BTreeSet::new();
            for id in related {
                if !valid_id(id) || id == &self.id || !ids.insert(id) {
                    errors.push(format!("{key}.{id}: invalid, self-referential or repeated catalogue id"));
                }
            }
        }
        for id in self.requires.iter().chain(&self.requires_any_of) {
            if self.conflicts.contains(id) {
                errors.push(format!("requires.{id}: an entry cannot both require and conflict with it"));
            }
        }
        let mut checker = Quantities { parameters, errors: &mut errors };
        for (index, shape) in self.visual.primitives.iter().enumerate() {
            checker.primitive(&format!("visual.primitives[{index}]"), shape);
        }
        if let Some(mass) = &self.mass {
            checker.quantity("mass", mass, f64::MIN_POSITIVE);
        }
        if let Some(power) = &self.power_w {
            checker.quantity("power_w", power, 0.0);
        }
        if let Some(coordinates) = &self.centre_of_mass {
            checker.position("centre_of_mass", coordinates);
        }
        validate_head(self, &mut checker);
        validate_component(self, &mut errors);
        errors
    }

    /// Check preset or user values without assuming any optional fields are answered.
    pub(crate) fn parameter_values(
        &self,
        overrides: &BTreeMap<String, CatalogueValue>,
    ) -> Result<BTreeMap<String, CatalogueValue>, String> {
        for (key, value) in overrides {
            let parameter = self.params.iter().find(|parameter| &parameter.key == key);
            if !parameter.is_some_and(|parameter| parameter.accepts(value)) {
                return Err(format!("params.{key}: unknown parameter or value outside its domain"));
            }
        }
        let result: BTreeMap<_, _> = self
            .params
            .iter()
            .map(|parameter| {
                let value = overrides.get(&parameter.key).unwrap_or(&parameter.default);
                (parameter.key.clone(), value.clone())
            })
            .collect();
        if let (Some(CatalogueValue::Number(minimum)), Some(CatalogueValue::Number(maximum))) =
            (result.get("min_rpm"), result.get("max_rpm"))
        {
            if minimum > maximum {
                return Err("params.min_rpm: minimum spindle speed exceeds maximum".to_owned());
            }
        }
        Ok(result)
    }
}

fn parameter_ranges<'a>(
    params: &'a [CatalogueParameter],
    errors: &mut Vec<String>,
) -> BTreeMap<&'a str, [f64; 2]> {
    let mut keys = BTreeSet::new();
    let mut ranges = BTreeMap::new();
    for (index, param) in params.iter().enumerate() {
        let key = param.key.as_str();
        let bad_bounds = match (&param.default, param.min, param.max) {
            (CatalogueValue::Number(_), Some(min), Some(max)) => {
                !min.is_finite() || !max.is_finite() || min > max
            }
            (CatalogueValue::Number(_), None, None) => false,
            (_, None, None) => param.integral,
            _ => true,
        };
        if !valid_id(key)
            || !keys.insert(key)
            || param.label.trim().is_empty()
            || bad_bounds
            || !param.accepts(&param.default)
            || param.choices.iter().any(|choice| !param.accepts(choice))
        {
            errors.push(format!("params[{index}].{key}: invalid key, bounds, default or choices"));
        }
        // Unbounded parameters may carry UI metadata, but cannot drive geometry or engineering formulas.
        if let (false, Some(min), Some(max)) = (bad_bounds, param.min, param.max) {
            ranges.insert(key, [min, max]);
        }
    }
    ranges
}

struct Quantities<'a> {
    parameters: BTreeMap<&'a str, [f64; 2]>,
    errors: &'a mut Vec<String>,
}

impl Quantities<'_> {
    fn quantity(&mut self, path: &str, quantity: &CatalogueQuantity, minimum: f64) {
        let extrema = match quantity {
            CatalogueQuantity::Constant(value) => Some([*value; 2]),
            CatalogueQuantity::Parameter { param, scale, offset } => self
                .parameters
                .get(param.as_str())
                .map(|ends| ends.map(|value| value.mul_add(*scale, *offset))),
        };
        if extrema.is_none_or(|ends| ends.iter().any(|value| !value.is_finite() || *value < minimum)) {
            self.errors.push(format!("{path}: invalid value over the parameter domain"));
        }
    }

    fn position(&mut self, path: &str, position: &[CatalogueQuantity; 3]) {
        for (axis, coordinate) in position.iter().enumerate() {
            self.quantity(&format!("{path}[{axis}]"), coordinate, f64::MIN);
        }
    }

    fn primitive(&mut self, path: &str, primitive: &CataloguePrimitive) {
        self.position(&format!("{path}.center_mm"), &primitive.center_mm);
        let length = |field: &str| format!("{path}.{field}");
        match &primitive.geometry {
            CatalogueShape::Box { size } => {
                for (axis, dimension) in size.iter().enumerate() {
                    self.quantity(&length(&format!("size[{axis}]")), dimension, f64::MIN_POSITIVE);
                }
            }
            CatalogueShape::Cylinder { radius, height } => {
                self.quantity(&length("radius"), radius, f64::MIN_POSITIVE);
                self.quantity(&length("height"), height, f64::MIN_POSITIVE);
            }
            CatalogueShape::Sphere { radius } => self.quantity(&length("radius"), radius, f64::MIN_POSITIVE),
        }
        if primitive.color.iter().any(|channel| !(0.0..=1.0).contains(channel)) {
            self.errors.push(format!("{path}.color: expected linear colour in 0..1"));
        }
    }
}

fn validate_head(entry: &CatalogueEntry, checker: &mut Quantities<'_>) {
    let Some(head) = &entry.head else {
        if matches!(entry.category, CatalogueCategory::Tool | CatalogueCategory::Attachment) {
            checker.errors.push("head: tools and head attachments need mount geometry".to_owned());
        }
        return;
    };
    for (key, shape_indices) in [("footprint", &head.footprint), ("body_profile", &head.body_profile)] {
        if shape_indices.is_empty()
            || shape_indices.iter().any(|index| usize::from(*index) >= entry.visual.primitives.len())
        {
            checker.errors.push(format!("head.{key}: expected indices into visual primitives"));
        }
    }
    if head.adjustment_mm.is_some_and(|[min, max]| !min.is_finite() || !max.is_finite() || min >= max)
        || (head.height == CatalogueHeight::Slide && head.adjustment_mm.is_none())
    {
        checker
            .errors
            .push("head.adjustment_mm: an adjustable slide needs finite, ordered limits".to_owned());
    }
    if head.mount_holes_mm.iter().flatten().any(|x| !x.is_finite()) {
        checker.errors.push("head.mount_holes_mm: expected finite point coordinates".to_owned());
    }
    for (index, shape) in head.keep_out.iter().enumerate() {
        checker.primitive(&format!("head.keep_out[{index}]"), shape);
    }
    for (index, plane) in head.planes.iter().enumerate() {
        let path = format!("head.planes[{index}]");
        let offset = match plane {
            CataloguePlane::Contact { offset_mm } | CataloguePlane::Focus { offset_mm } => offset_mm,
            CataloguePlane::Sense { offset_mm, range_mm } => {
                checker.quantity(&format!("{path}.range_mm"), range_mm, f64::MIN_POSITIVE);
                offset_mm
            }
            CataloguePlane::Stroke { offset_mm, travel_mm } => {
                checker.quantity(&format!("{path}.travel_mm"), travel_mm, f64::MIN_POSITIVE);
                offset_mm
            }
        };
        checker.quantity(&format!("{path}.offset_mm"), offset, f64::MIN);
    }
    for (key, quantity) in
        [("working_standoff_mm", &head.working_standoff_mm), ("retract_travel_mm", &head.retract_travel_mm)]
    {
        if let Some(quantity) = quantity {
            checker.quantity(&format!("head.{key}"), quantity, 0.0);
        }
    }
    for (key, value) in [("contact_force_n", head.contact_force_n), ("torque_nm", head.torque_nm)] {
        if value.is_some_and(|value| !value.is_finite() || value < 0.0) {
            checker.errors.push(format!("head.{key}: expected a finite, non-negative value"));
        }
    }
}

fn validate_component(entry: &CatalogueEntry, errors: &mut Vec<String>) {
    if (entry.category == CatalogueCategory::Architecture) != entry.architecture.is_some() {
        errors.push("architecture: required only for architecture entries".to_owned());
    }
    if (entry.category == CatalogueCategory::Drive) != entry.drive.is_some() {
        errors.push("drive: required only for drive entries".to_owned());
    }
    if entry.support == CatalogueSupport::Simulated && entry.maps_to == CatalogueMapping::Unmodelled {
        errors.push("maps_to: simulated entries need a supported model".to_owned());
    }
    for (key, property) in &entry.properties {
        if !valid_id(key) || !property.value.is_finite() || property.unit.trim().is_empty() {
            errors.push(format!("properties.{key}: expected a finite value with units"));
        }
    }
    if let Some(architecture) = &entry.architecture {
        let firmware = architecture.firmware_solution.as_deref();
        if architecture.firmware_finding.as_deref() != firmware.is_none().then_some("CFG_E016")
            || firmware.is_some_and(|arm| {
                !["cartesian", "corexy", "hbot", "corexz", "linear_delta", "rotary_delta", "morgan"]
                    .contains(&arm)
            })
        {
            errors.push("architecture.firmware_solution: missing firmware requires CFG_E016".to_owned());
        }
        if !valid_id(&architecture.tree_generator)
            || architecture.moving_axes.is_empty()
            || architecture.valid_mounts.is_empty()
            || architecture.stiffness_paths.is_empty()
        {
            errors.push(
                "architecture: requires a generator, moving axes, mounts and stiffness paths".to_owned(),
            );
        }
        let classes: BTreeSet<_> =
            architecture.frame_classes.iter().map(|frame| frame.class.as_str()).collect();
        if classes != BTreeSet::from(["light", "medium", "heavy"]) || architecture.frame_classes.len() != 3 {
            errors.push("architecture.frame_classes: expected light, medium and heavy once each".to_owned());
        }
        for frame in &architecture.frame_classes {
            let quantities = frame
                .section_mm
                .into_iter()
                .chain([frame.plate_thickness_mm])
                .chain(frame.reference_span_mm)
                .chain(frame.stiffness_n_per_mm.into_iter().flatten())
                .chain(frame.moving_mass_kg_per_m)
                .chain(frame.travel_limit_mm);
            if quantities.into_iter().any(|number| !number.is_finite() || number <= 0.0)
                || !valid_id(&frame.guide_id)
                || (frame.stiffness_n_per_mm.is_some() && frame.reference_span_mm.is_none())
            {
                errors.push(format!(
                    "architecture.frame_classes.{}: invalid dimensions, stiffness or guide",
                    frame.class
                ));
            }
        }
    }
    let required_parameters: &[&str] = match entry.drive {
        Some(CatalogueDrive::Belt) => &["belt_pitch_mm", "pulley_teeth", "reduction"],
        Some(CatalogueDrive::Screw) => &["lead_mm", "reduction"],
        Some(CatalogueDrive::Rack) => &["module_mm", "pinion_teeth", "reduction"],
        Some(CatalogueDrive::Rotary) => &["reduction"],
        Some(CatalogueDrive::Capstan | CatalogueDrive::Friction) => &["radius_mm", "reduction"],
        Some(CatalogueDrive::Linear) => &["pulses_per_mm"],
        None => &[],
    };
    for key in required_parameters {
        if !entry.params.iter().any(|param| param.key == *key && param.min.is_some_and(|min| min > 0.0)) {
            errors.push(format!("params.{key}: drive requires a strictly positive numeric parameter"));
        }
    }
}
