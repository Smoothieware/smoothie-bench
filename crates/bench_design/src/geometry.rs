//! One evaluated parametric model for the wizard, machine preview and thumbnail.
use crate::{CatalogueEntry, CatalogueQuantity, CatalogueShape, CatalogueValue};
use bench_config::definition::{Shape, Transform, VisualDefinition};
use std::collections::BTreeMap;

impl CatalogueQuantity {
    /// Resolve a quantity in the catalogue's mm/kg/W units.
    pub fn evaluate(&self, values: &BTreeMap<String, CatalogueValue>) -> Option<f64> {
        let result = match self {
            Self::Constant(value) => *value,
            Self::Parameter { param, scale, offset } => match values.get(param) {
                Some(CatalogueValue::Number(value)) => value.mul_add(*scale, *offset),
                _ => return None,
            },
        };
        result.is_finite().then_some(result)
    }
}

/// The physical values and preview geometry evaluated from the same parameters.
#[derive(Debug, Clone, PartialEq)]
pub struct EvaluatedCataloguePart {
    /// Validated defaults combined with the user's selections.
    pub values: BTreeMap<String, CatalogueValue>,
    /// Parametric visual model in the catalogue datum's frame.
    pub visuals: Vec<VisualDefinition>,
    /// Assembly mass in kg when sourced.
    pub mass_kg: Option<f64>,
    /// Centre of mass in mm relative to the catalogue datum when provided.
    pub centre_of_mass_mm: Option<[f64; 3]>,
    /// Nameplate power in W when provided.
    pub power_w: Option<f64>,
}

fn position(
    quantities: &[CatalogueQuantity; 3],
    values: &BTreeMap<String, CatalogueValue>,
) -> Option<[f64; 3]> {
    Some([quantities[0].evaluate(values)?, quantities[1].evaluate(values)?, quantities[2].evaluate(values)?])
}

impl CatalogueEntry {
    /// Evaluate explicit values, taking defaults for any unanswered fields.
    pub fn evaluate(
        &self,
        overrides: &BTreeMap<String, CatalogueValue>,
    ) -> Result<EvaluatedCataloguePart, String> {
        let values = self.parameter_values(overrides)?;
        let visuals = self
            .visual
            .primitives
            .iter()
            .map(|part| {
                let shape = match &part.geometry {
                    CatalogueShape::Box { size } => Shape::Box { size: position(size, &values)? },
                    CatalogueShape::Cylinder { radius, height } => Shape::Cylinder {
                        radius: radius.evaluate(&values)?,
                        height: height.evaluate(&values)?,
                    },
                    CatalogueShape::Sphere { radius } => Shape::Sphere { radius: radius.evaluate(&values)? },
                };
                Some(VisualDefinition {
                    shape,
                    color: part.color,
                    offset: Transform {
                        translation: position(&part.center_mm, &values)?,
                        ..Transform::default()
                    },
                    material_name: None,
                })
            })
            .collect::<Option<Vec<_>>>()
            .ok_or("invalid catalogue geometry")?;
        let mass_kg = self.mass.as_ref().and_then(|quantity| quantity.evaluate(&values));
        let power_w = self.power_w.as_ref().and_then(|quantity| quantity.evaluate(&values));
        let centre_of_mass_mm =
            self.centre_of_mass.as_ref().and_then(|coordinates| position(coordinates, &values));
        Ok(EvaluatedCataloguePart { values, visuals, mass_kg, centre_of_mass_mm, power_w })
    }
}
