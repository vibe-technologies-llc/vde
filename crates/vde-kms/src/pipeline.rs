use std::{ffi::CStr, io, num::NonZeroU32, rc::Rc};

use drm::control::{
    Device as _, RawResourceHandle, ResourceHandle, atomic::AtomicModeReq, plane, property,
};
use vde_color::{Ability, Conversion, FixedCurve, Link, Matrix, Plan, Setting};

use crate::{
    error::{Error, Result},
    node::{NOTHING, Node, Properties},
};

pub(crate) const PIPELINE: &str = "COLOR_PIPELINE";
const KIND: &str = "TYPE";
const IS_PASSED: &str = "BYPASS";
const NEXT: &str = "NEXT";
const CURVE: &str = "CURVE_1D_TYPE";
const DATA: &str = "DATA";
const POINTS: &str = "SIZE";
const TIMES: &str = "MULTIPLIER";
const MOST_STEPS: usize = 32;
const CURVES: [(&CStr, FixedCurve); 6] = [
    (c"sRGB EOTF", FixedCurve::SrgbToLight),
    (c"sRGB Inverse EOTF", FixedCurve::LightToSrgb),
    (c"Gamma 2.2", FixedCurve::Gamma22ToLight),
    (c"Gamma 2.2 Inverse", FixedCurve::LightToGamma22),
    (c"PQ 125 EOTF", FixedCurve::PqToLight),
    (c"PQ 125 Inverse EOTF", FixedCurve::LightToPq),
];

#[derive(Clone, Copy)]
struct StepHandle(RawResourceHandle);

struct Step {
    told: Properties,
    curves: Vec<(FixedCurve, u64)>,
}

pub(crate) struct Chain {
    first: u64,
    steps: Vec<Step>,
    links: Vec<Link>,
}

type Written = (RawResourceHandle, property::Handle, u64);

pub struct Pipeline {
    first: u64,
    written: Vec<Written>,
    blobs: Vec<u64>,
    node: Rc<Node>,
}

impl From<RawResourceHandle> for StepHandle {
    fn from(raw: RawResourceHandle) -> Self {
        Self(raw)
    }
}

impl From<StepHandle> for RawResourceHandle {
    fn from(StepHandle(raw): StepHandle) -> Self {
        raw
    }
}

impl From<StepHandle> for u32 {
    fn from(StepHandle(raw): StepHandle) -> Self {
        raw.into()
    }
}

impl ResourceHandle for StepHandle {
    const FFI_TYPE: u32 = 0xfafa_fafa;
}

impl Chain {
    pub fn all_of(node: &Node, plane: plane::Handle) -> Vec<Self> {
        let Ok(told) = Properties::of(node, plane) else {
            return Vec::new();
        };

        told.choices(node, PIPELINE)
            .into_iter()
            .filter(|(_, first)| *first != NOTHING)
            .filter_map(|(_, first)| Self::from(node, first).ok())
            .collect()
    }

    fn from(node: &Node, first: u64) -> io::Result<Self> {
        let mut chain = Self {
            first,
            steps: Vec::new(),
            links: Vec::new(),
        };
        let mut next = first;

        while let Some(number) = u32::try_from(next).ok().and_then(NonZeroU32::new) {
            if chain.steps.len() == MOST_STEPS {
                return Err(io::ErrorKind::InvalidData.into());
            }

            let told = Properties::of(node, StepHandle(number))?;
            let kind = told.chosen(node, KIND);
            let curves: Vec<_> = told
                .choices(node, CURVE)
                .into_iter()
                .filter_map(|(name, value)| Some((curve_named(&name)?, value)))
                .collect();

            next = told.value(NEXT);
            chain.links.push(Link {
                ability: ability_of(
                    kind.as_deref(),
                    curves.iter().map(|(curve, _)| *curve).collect(),
                    told.value(POINTS),
                ),
                may_be_passed: told.knows(IS_PASSED),
            });
            chain.steps.push(Step { told, curves });
        }

        Ok(chain)
    }

    fn set(&self, node: &Rc<Node>, plan: &Plan) -> Result<Pipeline> {
        let mut pipeline = Pipeline::empty(node, self.first);

        for (step, setting) in self.steps.iter().zip(&plan.settings) {
            let values = match setting {
                Setting::Passed => None,
                Setting::Multiplier(by) => Some((TIMES, signed_and_sized(*by))),

                Setting::Curve(wanted) => step
                    .curves
                    .iter()
                    .find(|(curve, _)| curve == wanted)
                    .map(|(_, value)| (CURVE, *value)),

                Setting::Matrix(matrix) => {
                    Some((DATA, pipeline.keeps(rows_of(matrix).as_slice())?))
                }

                Setting::Table(points) => {
                    let entries: Vec<[u32; 4]> = points
                        .iter()
                        .map(|[red, green, blue]| [*red, *green, *blue, 0])
                        .collect();

                    Some((DATA, pipeline.keeps(entries.as_slice())?))
                }
            };
            let is_passed = (IS_PASSED, u64::from(values.is_none()));

            for (name, value) in values.into_iter().chain([is_passed]) {
                pipeline.written.extend(step.told.written(name, value));
            }
        }

        Ok(pipeline)
    }
}

impl Pipeline {
    pub(crate) fn empty(node: &Rc<Node>, first: u64) -> Self {
        Self {
            first,
            written: Vec::new(),
            blobs: Vec::new(),
            node: Rc::clone(node),
        }
    }

    pub(crate) fn on(
        node: &Rc<Node>,
        chains: &[Chain],
        conversion: &Conversion,
        within: f64,
    ) -> Result<Self> {
        let mut refused = Error::NoPipeline;

        for chain in chains {
            match conversion.planned_on(&chain.links, within) {
                Ok(plan) => return chain.set(node, &plan),
                Err(why) => refused = Error::Plan(why),
            }
        }

        Err(refused)
    }

    fn keeps<T: ?Sized>(&mut self, told: &T) -> Result<u64> {
        let blob = self
            .node
            .create_property_blob(told)
            .map_err(|source| Error::Pipeline {
                path: self.node.path.clone(),
                source,
            })?
            .into();

        self.blobs.push(blob);
        Ok(blob)
    }

    pub(crate) fn laid_on(&self, plane: &Properties, request: &mut AtomicModeReq) {
        plane.set_if_known(request, &[(PIPELINE, self.first)]);

        for (step, property, value) in &self.written {
            request.add_raw_property(*step, *property, *value);
        }
    }
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        for blob in &self.blobs {
            let _ = self.node.destroy_property_blob(*blob);
        }
    }
}

fn curve_named(name: &CStr) -> Option<FixedCurve> {
    CURVES
        .into_iter()
        .find(|(known, _)| *known == name)
        .map(|(_, curve)| curve)
}

fn ability_of(kind: Option<&CStr>, curves: Vec<FixedCurve>, points: u64) -> Ability {
    match kind.map(CStr::to_bytes) {
        Some(b"1D Curve") => Ability::Curve(curves),
        Some(b"3x4 Matrix") => Ability::Matrix,
        Some(b"Multiplier") => Ability::Multiplier,

        Some(b"1D LUT") => usize::try_from(points)
            .ok()
            .filter(|points| *points > 1)
            .map_or(Ability::Other, |points| Ability::Table { points }),

        _ => Ability::Other,
    }
}

fn rows_of(Matrix(rows): &Matrix) -> [u64; 12] {
    let [[a, b, c], [d, e, f], [g, h, i]] = rows.map(|row| row.map(signed_and_sized));

    [a, b, c, 0, d, e, f, 0, g, h, i, 0]
}

fn signed_and_sized(value: f64) -> u64 {
    const SIGN: u64 = 1 << 63;
    const ONE: f64 = (1_u64 << 32) as f64;

    let size = (value.abs() * ONE).round() as u64;

    if value < 0.0 && size != 0 {
        size | SIGN
    } else {
        size
    }
}

#[cfg(test)]
mod tests {
    use vde_color::{Ability, FixedCurve, Matrix};

    use super::{CURVES, ability_of, curve_named, rows_of, signed_and_sized};

    #[test]
    fn a_number_is_told_by_its_sign_and_its_size() {
        assert_eq!(signed_and_sized(1.0), 1 << 32);
        assert_eq!(signed_and_sized(-0.5), 1 << 63 | 1 << 31);
        assert_eq!(signed_and_sized(-0.0), 0);
        assert_eq!(signed_and_sized(-1e-12), 0);
    }

    #[test]
    fn a_matrix_is_told_row_by_row_with_nothing_added() {
        let told = rows_of(&Matrix([[1.0, 2.0, 3.0], [4.0, 5.0, 6.0], [7.0, 8.0, 9.0]]));

        assert_eq!(
            told.map(|value| value >> 32),
            [1, 2, 3, 0, 4, 5, 6, 0, 7, 8, 9, 0]
        );
    }

    #[test]
    fn a_step_is_known_by_what_the_kernel_calls_it_and_any_other_can_only_be_passed_by() {
        let curves = vec![FixedCurve::SrgbToLight];
        let ability = |kind, points| ability_of(kind, curves.clone(), points);

        assert_eq!(
            ability(Some(c"1D Curve"), 0),
            Ability::Curve(curves.clone())
        );
        assert_eq!(
            ability(Some(c"1D LUT"), 4096),
            Ability::Table { points: 4096 }
        );
        assert_eq!(ability(Some(c"3x4 Matrix"), 0), Ability::Matrix);
        assert_eq!(ability(Some(c"Multiplier"), 0), Ability::Multiplier);

        for (kind, points) in [
            (None, 0),
            (Some(c"1D LUT"), 0),
            (Some(c"3D LUT"), 17),
            (Some(c"Fixed Matrix"), 0),
        ] {
            assert_eq!(ability(kind, points), Ability::Other, "{kind:?}");
        }
    }

    #[test]
    fn a_curve_that_is_not_known_by_name_is_not_used() {
        for (name, curve) in CURVES {
            assert_eq!(curve_named(name), Some(curve));
        }

        assert_eq!(curve_named(c"BT.2020 OETF"), None);
    }
}
