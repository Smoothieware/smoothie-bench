//! Solver helpers: a small fixed-capacity matrix with Gaussian elimination, steps to units, input checks.
use super::SolverError;

/// Largest matrix the linear solvers handle (eight actuators).
pub const MAX_DIM: usize = 8;

/// Condition number (infinity norm) above which a matrix is rejected as singular.
pub const SINGULAR_CONDITION: f64 = 1e9;

/// Condition number above which a matrix is accepted but reported as near-singular.
pub const NEAR_SINGULAR_CONDITION: f64 = 1e6;

/// A square matrix of size `dim <= MAX_DIM`, stored inline (no heap allocation).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix {
    dim: usize,
    data: [[f64; MAX_DIM]; MAX_DIM],
}

impl Matrix {
    /// The `dim x dim` identity.
    ///
    /// # Errors
    /// `TooLarge` above [`MAX_DIM`].
    pub fn identity(dim: usize) -> Result<Self, SolverError> {
        if dim > MAX_DIM {
            return Err(SolverError::TooLarge { dim, max: MAX_DIM });
        }
        let mut data = [[0.0; MAX_DIM]; MAX_DIM];
        for (i, row) in data.iter_mut().enumerate().take(dim) {
            row[i] = 1.0;
        }
        Ok(Self { dim, data })
    }

    /// Builds a matrix from rows.
    ///
    /// # Errors
    /// `TooLarge`, `NotSquare` or `NonFinite`.
    pub fn from_rows(rows: &[Vec<f64>]) -> Result<Self, SolverError> {
        let mut matrix = Self::identity(rows.len())?;
        for (r, row) in rows.iter().enumerate() {
            if row.len() != rows.len() {
                return Err(SolverError::NotSquare { rows: rows.len(), columns: row.len() });
            }
            if row.iter().any(|v| !v.is_finite()) {
                return Err(SolverError::NonFinite);
            }
            matrix.data[r][..row.len()].copy_from_slice(row);
        }
        Ok(matrix)
    }

    /// Size.
    #[must_use]
    pub fn dim(&self) -> usize {
        self.dim
    }

    /// Entry at `row`, `column`.
    #[must_use]
    pub fn get(&self, row: usize, column: usize) -> f64 {
        self.data[row][column]
    }

    /// Sets the entry at `row`, `column`.
    pub fn set(&mut self, row: usize, column: usize, value: f64) {
        self.data[row][column] = value;
    }

    /// `out = self × input`; both slices must have length `dim` (checked by the caller).
    pub fn mul_vec(&self, input: &[f64], out: &mut [f64]) {
        for (row, slot) in self.data.iter().zip(out.iter_mut()).take(self.dim) {
            *slot = row.iter().zip(input).map(|(a, b)| a * b).sum();
        }
    }

    /// Infinity norm (largest absolute row sum).
    #[must_use]
    pub fn norm_inf(&self) -> f64 {
        self.data
            .iter()
            .take(self.dim)
            .map(|row| row.iter().take(self.dim).map(|v| f64::abs(*v)).sum::<f64>())
            .fold(0.0, f64::max)
    }

    /// The inverse by Gauss-Jordan elimination with partial pivoting.
    ///
    /// # Errors
    /// `Singular` when a pivot vanishes or the condition number exceeds [`SINGULAR_CONDITION`].
    pub fn inverse(&self) -> Result<Self, SolverError> {
        let n = self.dim;
        let mut work = self.data;
        let mut inv = Self::identity(n)?;
        let scale = self.norm_inf();
        if scale <= 0.0 {
            return Err(SolverError::Singular { condition: f64::INFINITY });
        }
        for column in 0..n {
            let pivot_row = (column..n)
                .max_by(|a, b| work[*a][column].abs().total_cmp(&work[*b][column].abs()))
                .unwrap_or(column);
            if work[pivot_row][column].abs() <= f64::EPSILON * scale {
                return Err(SolverError::Singular { condition: f64::INFINITY });
            }
            work.swap(column, pivot_row);
            inv.data.swap(column, pivot_row);
            let pivot = work[column][column];
            for (w, v) in work[column].iter_mut().zip(inv.data[column].iter_mut()).take(n) {
                *w /= pivot;
                *v /= pivot;
            }
            let pivot_work = work[column];
            let pivot_inv = inv.data[column];
            for (row, (work_row, inv_row)) in work.iter_mut().zip(inv.data.iter_mut()).enumerate().take(n) {
                if row == column {
                    continue;
                }
                let factor = work_row[column];
                for (w, p) in work_row.iter_mut().zip(pivot_work).take(n) {
                    *w -= factor * p;
                }
                for (v, p) in inv_row.iter_mut().zip(pivot_inv).take(n) {
                    *v -= factor * p;
                }
            }
        }
        let condition = scale * inv.norm_inf();
        if !condition.is_finite() || condition > SINGULAR_CONDITION {
            return Err(SolverError::Singular { condition });
        }
        Ok(inv)
    }

    /// Condition number in the infinity norm, given the inverse.
    #[must_use]
    pub fn condition_with(&self, inverse: &Self) -> f64 {
        self.norm_inf() * inverse.norm_inf()
    }
}

/// Checks that a slice has the expected length and only finite values.
///
/// # Errors
/// `DimensionMismatch` or `NonFinite`.
pub fn check_input(values: &[f64], expected: usize) -> Result<(), SolverError> {
    if values.len() != expected {
        return Err(SolverError::DimensionMismatch { expected, got: values.len() });
    }
    if values.iter().any(|v| !v.is_finite()) {
        return Err(SolverError::NonFinite);
    }
    Ok(())
}

/// Checks that an output slice has the expected length.
///
/// # Errors
/// `DimensionMismatch`.
pub fn check_output(values: &[f64], expected: usize) -> Result<(), SolverError> {
    if values.len() == expected {
        Ok(())
    } else {
        Err(SolverError::DimensionMismatch { expected, got: values.len() })
    }
}

/// Actuator coordinate change in mm or degrees for `steps` net steps: `direction_sign · steps / (steps_per_unit ·
/// gear_ratio)`. Returns 0 when the scale is unknown (`steps_per_unit <= 0`).
#[must_use]
pub fn steps_to_units(steps: i64, steps_per_unit: f64, direction_sign: f64, gear_ratio: f64) -> f64 {
    let scale = steps_per_unit * gear_ratio;
    if scale > 0.0 && scale.is_finite() {
        direction_sign * steps as f64 / scale
    } else {
        0.0
    }
}

/// Whether `value` lies inside `[min, max]` with a tolerance of `slack`.
#[must_use]
pub fn within_limits(value: f64, min: f64, max: f64, slack: f64) -> bool {
    value >= min - slack && value <= max + slack
}
